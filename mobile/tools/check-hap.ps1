param([Parameter(Mandatory=$true)][string]$Path)
$ErrorActionPreference = 'Stop'
$doctor = & (Join-Path $PSScriptRoot 'doctor.ps1') -Json | ConvertFrom-Json
$readelf = Join-Path $doctor.harmony.sdk 'native/llvm/bin/llvm-readelf.exe'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [System.IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $Path).Path)
try {
    foreach ($name in @('module.json', 'ets/modules.abc', 'libs/arm64-v8a/libreimu_native.so', 'libs/arm64-v8a/libreimu_mobile_bridge.so')) {
        if (!$zip.GetEntry($name)) { throw "Missing HAP entry: $name" }
    }
    foreach ($name in @('libreimu_native.so', 'libreimu_mobile_bridge.so')) {
        $temporary = [IO.Path]::GetTempFileName()
        try {
            [System.IO.Compression.ZipFileExtensions]::ExtractToFile($zip.GetEntry("libs/arm64-v8a/$name"), $temporary, $true)
            $header = & $readelf -h $temporary
            if ($LASTEXITCODE -ne 0 -or ($header -join "`n") -notmatch 'Machine:\s+AArch64') { throw "Wrong native architecture: $name" }
            $dynamic = & $readelf -d $temporary
            if ($LASTEXITCODE -ne 0) { throw "Cannot inspect native dependencies: $name" }
            foreach ($line in $dynamic) {
                if ($line -match '\((?:NEEDED|RUNPATH|RPATH)\).*\[([^\]]+)\]' -and $Matches[1] -match '[/\\:]') { throw "Non-portable native dependency in ${name}: $line" }
            }
            if ($name -eq 'libreimu_native.so' -and ($dynamic -join "`n") -notmatch '\(NEEDED\).*\[libreimu_mobile_bridge\.so\]') { throw 'Rust bridge dependency missing' }
        } finally { Remove-Item -LiteralPath $temporary -Force }
    }
    [ordered]@{ valid = $true; architecture = 'AArch64'; nativeDependenciesPortable = $true; deviceTested = $false; entries = @($zip.Entries | ForEach-Object { [ordered]@{ name = $_.FullName; bytes = $_.Length } }) } | ConvertTo-Json -Depth 5
} finally { $zip.Dispose() }
