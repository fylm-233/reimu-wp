param([string]$SdkHome=$env:HARMONY_SDK_HOME)
$ErrorActionPreference='Stop'
$mobile=Split-Path $PSScriptRoot -Parent
if(!$SdkHome){$SdkHome=((& (Join-Path $PSScriptRoot 'doctor.ps1') -Json|ConvertFrom-Json).harmony.sdk)}
if(!$SdkHome){throw 'Harmony SDK not found'}
$out=Join-Path $mobile 'artifacts/ohos';New-Item -ItemType Directory -Force $out|Out-Null
& "$SdkHome/native/llvm/bin/clang++.exe" --target=aarch64-linux-ohos "--sysroot=$SdkHome/native/sysroot" -std=c++17 -fPIC -c (Join-Path $mobile 'harmony/entry/src/main/cpp/reimu_napi.cpp') -I (Join-Path $mobile 'bridge') -o (Join-Path $out 'reimu_napi.o')
if($LASTEXITCODE -ne 0){throw 'Harmony N-API compilation failed'}
& "$SdkHome/native/llvm/bin/llvm-readelf.exe" -h (Join-Path $out 'reimu_napi.o')
