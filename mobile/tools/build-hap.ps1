param([string]$OutputDirectory, [switch]$ReuseRustBridge)
$ErrorActionPreference = 'Stop'
$mobile = Split-Path $PSScriptRoot -Parent
$root = Split-Path $mobile -Parent
if (!$OutputDirectory) { $OutputDirectory = Join-Path $root 'outputs/hap' }
$doctor = & (Join-Path $PSScriptRoot 'doctor.ps1') -Json | ConvertFrom-Json
$studio = $doctor.harmony.studio
if (!$studio) { throw 'DevEco Studio not found. Set DEVECO_STUDIO_HOME.' }
$node = Join-Path $studio 'tools/node/node.exe'
$hvigor = Join-Path $studio 'tools/hvigor/bin/hvigorw.js'
$ohpm = Join-Path $studio 'tools/ohpm/bin/ohpm.bat'
$jbr = Join-Path $studio 'jbr'
foreach ($path in @($node, $hvigor, $ohpm, "$jbr/bin/java.exe")) {
    if (!(Test-Path -LiteralPath $path)) { throw "Required build tool missing: $path" }
}
$previousJava = $env:JAVA_HOME
$previousSdk = $env:DEVECO_SDK_HOME
$previousPath = $env:PATH
try {
    $env:JAVA_HOME = $jbr
    $env:DEVECO_SDK_HOME = Join-Path $studio 'sdk'
    $env:PATH = "$jbr/bin;" + $env:PATH
    if ($ReuseRustBridge) {
        $bridge = Join-Path $mobile 'artifacts/ohos/arm64-v8a/libreimu_mobile_bridge.so'
        if (!(Test-Path -LiteralPath $bridge -PathType Leaf)) { throw "Missing Rust bridge: $bridge" }
        Write-Warning "Reusing existing Rust bridge: $bridge"
    } else {
        & (Join-Path $PSScriptRoot 'build-native.ps1') -Platform harmony
    }
    Push-Location (Join-Path $mobile 'harmony')
    try {
        & $ohpm install --all
        if ($LASTEXITCODE -ne 0) { throw 'Harmony dependency installation failed' }
        & $node $hvigor --mode module -p product=default -p module=entry@default assembleHap --no-daemon
        if ($LASTEXITCODE -ne 0) { throw 'HAP build failed' }
    } finally { Pop-Location }
    $source = Join-Path $mobile 'harmony/entry/build/default/outputs/default/entry-default-unsigned.hap'
    if (!(Test-Path -LiteralPath $source)) { throw 'Unsigned HAP was not produced' }
    New-Item -ItemType Directory -Path $OutputDirectory -Force | Out-Null
    $destination = Join-Path $OutputDirectory 'ReimuWP-HarmonyOS-arm64-0.1.0-unsigned.hap'
    Copy-Item -LiteralPath $source -Destination $destination -Force
    & (Join-Path $PSScriptRoot 'check-hap.ps1') -Path $destination | Set-Content -LiteralPath (Join-Path $OutputDirectory 'package-check.json') -Encoding UTF8
    [ordered]@{
        file = (Split-Path $destination -Leaf)
        sha256 = (Get-FileHash -LiteralPath $destination -Algorithm SHA256).Hash
        bytes = (Get-Item -LiteralPath $destination).Length
        builtAtUtc = [DateTime]::UtcNow.ToString('o')
        architecture = 'arm64-v8a'
        reusedRustBridge = [bool]$ReuseRustBridge
        signed = $false
        deviceTested = $false
        note = 'Development build. Configure your own DevEco signing before device installation; import and playback require device verification.'
    } | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $OutputDirectory 'build-info.json') -Encoding UTF8
    Write-Output "Unsigned development HAP: $destination"
} finally {
    $env:JAVA_HOME = $previousJava
    $env:DEVECO_SDK_HOME = $previousSdk
    $env:PATH = $previousPath
}
