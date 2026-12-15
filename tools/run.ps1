param([switch]$Compact)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'windows-env.ps1')
Push-Location (Split-Path $PSScriptRoot -Parent)
try {
    if ($Compact) { cargo run -p reimu-wp -- --compact }
    else { cargo run -p reimu-wp }
} finally { Pop-Location }
