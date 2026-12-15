# Use the user-local MSVC/SDK installation when present.
$buildRoot = Join-Path $env:LOCALAPPDATA 'ReimuBuild'
$vcRoot = Join-Path $buildRoot 'vs/Contents/VC/Tools/MSVC/14.44.35207'
$kitsRoot = Join-Path $buildRoot 'sdk/Windows Kits/10'
$kitVersion = '10.0.26100.0'
if (Test-Path "$HOME/.cargo/bin/cargo.exe") { $env:PATH = "$HOME\.cargo\bin;$env:PATH" }
if ((Test-Path "$vcRoot/bin/Hostx64/x64/cl.exe") -and (Test-Path "$kitsRoot/Lib/$kitVersion/um/x64/kernel32.lib")) {
    $env:PATH = "$vcRoot\bin\Hostx64\x64;$env:PATH"
    $env:INCLUDE = "$vcRoot\include;$kitsRoot\Include\$kitVersion\ucrt;$kitsRoot\Include\$kitVersion\shared;$kitsRoot\Include\$kitVersion\um;$kitsRoot\Include\$kitVersion\winrt"
    $env:LIB = "$vcRoot\lib\x64;$kitsRoot\Lib\$kitVersion\ucrt\x64;$kitsRoot\Lib\$kitVersion\um\x64"
}
