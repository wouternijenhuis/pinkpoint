# Builds Pinkpoint, replaces the running copy and starts it. Then does the same after every change.
#   .\scripts\dev.ps1         keep watching until Ctrl+C
#   .\scripts\dev.ps1 -Once   build and start once
param([switch]$Once)

$root = Split-Path $PSScriptRoot
$installed = Join-Path $env:LOCALAPPDATA 'Pinkpoint\Pinkpoint.exe'

Add-Type -Namespace Pinkpoint -Name Native -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)]
public static extern IntPtr FindWindowW(string className, string title);
[DllImport("user32.dll")]
public static extern bool PostMessageW(IntPtr window, uint message, UIntPtr wParam, IntPtr lParam);
'@

function Stop-Pinkpoint {
    # Same as choosing Exit in the menu, so the normal cursors come back.
    $window = [Pinkpoint.Native]::FindWindowW('Pinkpoint', 'Pinkpoint')
    if ($window -ne [IntPtr]::Zero) {
        $wmCommand = 0x111
        $idExit = [UIntPtr][uint32]4
        [void][Pinkpoint.Native]::PostMessageW($window, $wmCommand, $idExit, [IntPtr]::Zero)
    }
    $running = Get-Process pinkpoint -ErrorAction SilentlyContinue
    if ($running -and -not $running.WaitForExit(5000)) {
        throw 'Pinkpoint did not close. Choose Exit in its tray menu and try again.'
    }
}

function Update-Pinkpoint {
    Push-Location $root
    try { cargo build --release --locked } finally { Pop-Location }
    if ($LASTEXITCODE -ne 0) {
        Write-Host 'Build failed. The old version keeps running.' -ForegroundColor Red
        return
    }
    try {
        Stop-Pinkpoint
        New-Item (Split-Path $installed) -ItemType Directory -Force | Out-Null
        Copy-Item (Join-Path $root 'target\release\pinkpoint.exe') $installed -Force -ErrorAction Stop
        Start-Process $installed
        Write-Host "$(Get-Date -Format T) Running the new version." -ForegroundColor Green
    } catch {
        Write-Host $_ -ForegroundColor Red
    }
}

function Get-SourceState {
    $paths = 'src', 'assets', 'build.rs', 'app.manifest', 'Cargo.toml', 'Cargo.lock' |
        ForEach-Object { Join-Path $root $_ }
    (Get-ChildItem $paths -Recurse -File |
        ForEach-Object { "$($_.FullName) $($_.LastWriteTimeUtc.Ticks)" }) -join "`n"
}

$state = Get-SourceState
Update-Pinkpoint
if ($Once) { return }

Write-Host 'Watching for changes. Press Ctrl+C to stop.'
while ($true) {
    Start-Sleep -Seconds 1
    $new = Get-SourceState
    if ($new -ne $state) {
        $state = $new
        Update-Pinkpoint
    }
}
