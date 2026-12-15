param([ValidateSet('android','harmony')][string]$Platform='harmony')
$ErrorActionPreference='Stop'
$mobile=Split-Path $PSScriptRoot -Parent
$doctor=& (Join-Path $PSScriptRoot 'doctor.ps1') -Json|ConvertFrom-Json
$target=if($Platform -eq 'harmony'){'aarch64-unknown-linux-ohos'}else{'aarch64-linux-android'}
if($doctor.rustTargets -notcontains $target){throw "Missing Rust standard library: rustup target add $target"}
$key='CARGO_TARGET_'+$target.ToUpper().Replace('-','_')+'_LINKER'
$previousLinker=[Environment]::GetEnvironmentVariable($key,'Process');$previousFlags=$env:CARGO_ENCODED_RUSTFLAGS
try {
 if($Platform -eq 'harmony'){
  $sdk=$doctor.harmony.sdk;if(!$sdk -or !(Test-Path "$sdk/native/llvm/bin/clang.exe")){throw 'Set HARMONY_SDK_HOME to the SDK containing native/llvm and native/sysroot'}
  [Environment]::SetEnvironmentVariable($key,"$sdk/native/llvm/bin/clang.exe",'Process')
  $env:CARGO_ENCODED_RUSTFLAGS=@('-C','link-arg=--target=aarch64-linux-ohos','-C',"link-arg=--sysroot=$sdk/native/sysroot",'-C','link-arg=-Wl,-soname,libreimu_mobile_bridge.so') -join [char]31
  $destination=Join-Path $mobile 'artifacts/ohos/arm64-v8a'
 }else{
  $ndk=$doctor.android.ndk;if(!$ndk){throw 'Android NDK missing; install through Android SDK Manager or set ANDROID_NDK_HOME'}
  $linker=Join-Path $ndk 'toolchains/llvm/prebuilt/windows-x86_64/bin/aarch64-linux-android26-clang.cmd'
  if(!(Test-Path $linker)){throw "NDK linker missing: $linker"}
  [Environment]::SetEnvironmentVariable($key,$linker,'Process');$destination=Join-Path $mobile 'artifacts/android/arm64-v8a'
 }
 cargo build --manifest-path (Join-Path $mobile 'Cargo.toml') -p reimu-mobile-bridge --release --target $target
 if($LASTEXITCODE -ne 0){throw 'Native bridge build failed'}
 New-Item -ItemType Directory -Path $destination -Force|Out-Null
 Copy-Item (Join-Path $mobile "target/$target/release/libreimu_mobile_bridge.so") $destination -Force
} finally {[Environment]::SetEnvironmentVariable($key,$previousLinker,'Process');$env:CARGO_ENCODED_RUSTFLAGS=$previousFlags}
