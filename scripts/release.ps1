# Publishes the version in Cargo.toml: pushes its tag, after which GitHub builds, tests and releases it.
# Every running Pinkpoint then offers it as an update.
#   .\scripts\release.ps1
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)

function Stop-Release($why) {
    Write-Host $why -ForegroundColor Red
    exit 1
}

git fetch --quiet --tags origin main
if ($LASTEXITCODE -ne 0) { Stop-Release 'GitHub could not be reached.' }
if (git status --porcelain) { Stop-Release 'There are changes that are not committed.' }
if ((git rev-parse HEAD) -ne (git rev-parse origin/main)) {
    Stop-Release 'This is not the newest main. Run: git switch main; git pull'
}

$version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "(\d+\.\d+\.\d+)"').Groups[1].Value
if (-not $version) { Stop-Release 'Cargo.toml has no version such as 0.4.0.' }
$tag = "v$version"
if (git tag --list $tag) { Stop-Release "$tag exists already. Raise the version in Cargo.toml first." }
$newest = git tag --list 'v*' | ForEach-Object { [version]$_.Substring(1) } | Sort-Object | Select-Object -Last 1
if ($newest -and [version]$version -lt $newest) { Stop-Release "$version is older than $newest." }

$notes = & "$PSScriptRoot\release-notes.ps1" $version
Write-Host "Pinkpoint $version`n`n$notes`n"
if ((Read-Host "Publish $version for everybody? Type yes") -ne 'yes') { Stop-Release 'Nothing was published.' }

git tag $tag
git push origin "refs/tags/$tag"
if ($LASTEXITCODE -ne 0) {
    git tag --delete $tag
    Stop-Release 'The tag could not be pushed.'
}
Write-Host 'GitHub is building it now: https://github.com/wouternijenhuis/pinkpoint/actions' -ForegroundColor Green
