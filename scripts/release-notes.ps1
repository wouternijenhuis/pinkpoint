# Prints the part of CHANGELOG.md about one version. Fails if there is none.
#   .\scripts\release-notes.ps1 0.3.0
param([Parameter(Mandatory)][string]$Version)
$ErrorActionPreference = 'Stop'

$text = (Get-Content (Join-Path (Split-Path $PSScriptRoot) 'CHANGELOG.md') -Raw) -replace "`r", ''
$part = [regex]::Match($text, "(?ms)^## $([regex]::Escape($Version))\n(.*?)(?=^## |\z)").Groups[1].Value.Trim()
if (-not $part) { throw "CHANGELOG.md has no notes for $Version." }
$part
