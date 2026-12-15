param([switch]$Json)
$ErrorActionPreference='Stop'
$studio=$env:DEVECO_STUDIO_HOME
if(!$studio){$homes=Get-ChildItem (Join-Path $env:LOCALAPPDATA 'Huawei') -Directory -Filter 'DevEcoStudio*' -ErrorAction SilentlyContinue;foreach($homeDir in $homes){$marker=Join-Path $homeDir.FullName '.home';if(Test-Path $marker){$studio=(Get-Content $marker -Raw).Trim()}}}
$harmony=$env:HARMONY_SDK_HOME;if(!$harmony -and $studio){$harmony=Join-Path $studio 'sdk/default/openharmony'}
$android=$env:ANDROID_HOME;if(!$android){$android=$env:ANDROID_SDK_ROOT};if(!$android){$android=Join-Path $env:LOCALAPPDATA 'Android/Sdk'}
$targets=@()
if(Get-Command rustup -ErrorAction SilentlyContinue){$targets=@(rustup target list --installed)}
$ndk=$env:ANDROID_NDK_HOME;if(!$ndk -and (Test-Path (Join-Path $android 'ndk'))){$ndk=(Get-ChildItem (Join-Path $android 'ndk') -Directory|Sort-Object Name -Descending|Select-Object -First 1).FullName}
$dx=Get-Command dx -ErrorAction SilentlyContinue
$result=[ordered]@{rustTargets=$targets;android=@{sdk=$android;sdkPresent=(Test-Path $android);ndk=$ndk;dioxusCliPresent=($null -ne $dx);rustTargetPresent=($targets -contains 'aarch64-linux-android')};harmony=@{studio=$studio;sdk=$harmony;sdkPresent=([bool]$harmony -and (Test-Path $harmony));rustTargetPresent=($targets -contains 'aarch64-unknown-linux-ohos')}}
$result|ConvertTo-Json -Depth 5
