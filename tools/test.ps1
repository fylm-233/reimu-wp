$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path $PSScriptRoot -Parent
$testTemp = Join-Path $projectRoot 'data\test-temp'
New-Item -ItemType Directory -Path $testTemp -Force | Out-Null
$previousTemp = $env:TEMP
$previousTmp = $env:TMP
. (Join-Path $PSScriptRoot 'windows-env.ps1')
Push-Location $projectRoot
try {
    $env:TEMP = $testTemp
    $env:TMP = $testTemp
    cargo test --workspace
    if ($LASTEXITCODE -ne 0) { throw 'Tests failed' }
    cargo clippy -p reimu-wp --no-deps -- -D warnings
    if ($LASTEXITCODE -ne 0) { throw 'Application lint failed' }
} finally {
    $env:TEMP = $previousTemp
    $env:TMP = $previousTmp
    Pop-Location
}
