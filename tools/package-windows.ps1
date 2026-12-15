param([switch]$SkipBuild, [string]$OutputDirectory)
$ErrorActionPreference='Stop'
$project=Split-Path $PSScriptRoot -Parent
. (Join-Path $PSScriptRoot 'windows-env.ps1')
Push-Location $project
try {
 if(!$SkipBuild){cargo build --locked --release;if($LASTEXITCODE -ne 0){throw 'Release build failed'}}
 $out=if($OutputDirectory){$OutputDirectory}else{Join-Path $project 'outputs'}
 New-Item -ItemType Directory -Path $out -Force|Out-Null
 cargo metadata --locked --format-version 1 | Set-Content -Encoding utf8 (Join-Path $out 'distribution-cargo-metadata.json')
 if($LASTEXITCODE -ne 0){throw 'Dependency inventory failed'}
 node tools/third-party-notices.mjs (Join-Path $out 'distribution-cargo-metadata.json') (Join-Path $out 'THIRD_PARTY_NOTICES.txt')
 if($LASTEXITCODE -ne 0){throw 'License inventory failed'}
 $folder='ReimuWP-0.1.0-windows-x64'
 $bundle=Join-Path $out ('package-stage/'+[guid]::NewGuid().ToString('N')+'/'+$folder)
 New-Item -ItemType Directory -Path $bundle -Force|Out-Null
 Copy-Item target/release/reimu-wp.exe (Join-Path $bundle 'ReimuWP.exe')
 Copy-Item (Join-Path $out 'THIRD_PARTY_NOTICES.txt') $bundle
 Copy-Item docs/DISTRIBUTION_README.txt (Join-Path $bundle '使用说明.txt')
 Copy-Item (Join-Path $project 'LICENSE') (Join-Path $bundle 'LICENSE')
 Copy-Item (Join-Path $project 'THIRD_PARTY_NOTICES.md') (Join-Path $bundle 'THIRD_PARTY_NOTICES.md')
 Copy-Item (Join-Path $project 'licenses') (Join-Path $bundle 'licenses') -Recurse
 New-Item -ItemType Directory (Join-Path $bundle 'vendor/reimu-core') -Force | Out-Null
 Copy-Item (Join-Path $project 'vendor/reimu-core/LICENSE') (Join-Path $bundle 'vendor/reimu-core/LICENSE')
 Set-Content (Join-Path $bundle 'portable.flag') 'Portable mode: keep this file beside ReimuWP.exe.' -Encoding ascii
 @('[InternetShortcut]','URL=https://developer.microsoft.com/en-us/microsoft-edge/webview2/')|Set-Content (Join-Path $bundle '安装WebView2运行库.url') -Encoding ascii
 @('[InternetShortcut]','URL=https://aka.ms/vc14/vc_redist.x64.exe')|Set-Content (Join-Path $bundle '安装VC++运行库-x64.url') -Encoding ascii
 [pscustomobject]@{product='Reimu WP';version='0.1.0';target='x86_64-pc-windows-msvc';profile='release';dataMode='portable';console=$false;testFixtures=$false;buildUtc=(Get-Date).ToUniversalTime().ToString('o')}|ConvertTo-Json|Set-Content (Join-Path $bundle 'build-info.json') -Encoding utf8
 $hashes=Get-ChildItem -LiteralPath $bundle -File |ForEach-Object {((Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLower())+'  '+$_.Name}
 $hashes|Set-Content (Join-Path $bundle 'SHA256SUMS.txt') -Encoding utf8
 $zip=Join-Path $out ($folder+'-test.zip')
 Compress-Archive -LiteralPath $bundle -DestinationPath $zip -Force
 $hash=(Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash
 ($hash.ToLower()+'  '+(Split-Path $zip -Leaf))|Set-Content ($zip+'.sha256') -Encoding ascii
 [pscustomobject]@{zip=$zip;bytes=(Get-Item $zip).Length;sha256=$hash;bundle=$bundle}|ConvertTo-Json|Tee-Object -FilePath (Join-Path $out 'distribution-package.json')
} finally {Pop-Location}
