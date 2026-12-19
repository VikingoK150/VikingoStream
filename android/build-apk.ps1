$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$jdk = 'Z:\Android Studio\jbr\bin'
$sdk = Join-Path $env:LOCALAPPDATA 'Android\Sdk'
$tools = Join-Path $sdk 'build-tools\36.0.0'
$platform = Join-Path $sdk 'platforms\android-36\android.jar'
$build = Join-Path $PSScriptRoot 'build'
$classes = Join-Path $build 'classes'
$dex = Join-Path $build 'dex'
$env:JAVA_HOME = Split-Path -Parent $jdk
$env:Path = "$jdk;$env:Path"
function Invoke-Checked([string] $exe, [string[]] $arguments) {
    & $exe @arguments
    if ($LASTEXITCODE -ne 0) { throw "$exe failed ($LASTEXITCODE)" }
}
New-Item -ItemType Directory -Force $build,$classes,$dex,(Join-Path $root 'dist') | Out-Null
$resources = Join-Path $build 'resources.zip'
$base = Join-Path $build 'base.apk'
$aligned = Join-Path $build 'aligned.apk'
$keystore = Join-Path $PSScriptRoot 'vikingo-debug.keystore'
$output = Join-Path $root 'dist\VikingoStream-Android.apk'
Invoke-Checked (Join-Path $tools 'aapt2.exe') @('compile','--dir',(Join-Path $PSScriptRoot 'res'),'-o',$resources)
Invoke-Checked (Join-Path $tools 'aapt2.exe') @('link','-I',$platform,'--manifest',(Join-Path $PSScriptRoot 'AndroidManifest.xml'),'-o',$base,$resources)
$source = @(Get-ChildItem -Recurse -File (Join-Path $PSScriptRoot 'src') -Filter '*.java' | ForEach-Object FullName)
Invoke-Checked (Join-Path $jdk 'javac.exe') (@('--release','17','-encoding','UTF-8','-classpath',$platform,'-d',$classes) + $source)
$classFiles = @(Get-ChildItem -Recurse -File $classes -Filter '*.class' | ForEach-Object FullName)
Invoke-Checked (Join-Path $tools 'd8.bat') (@('--release','--min-api','28','--lib',$platform,'--output',$dex) + $classFiles)
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [IO.Compression.ZipFile]::Open($base,[IO.Compression.ZipArchiveMode]::Update)
try { Get-ChildItem $dex -Filter '*.dex' | ForEach-Object { [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,$_.FullName,$_.Name) | Out-Null } } finally { $zip.Dispose() }
Invoke-Checked (Join-Path $tools 'zipalign.exe') @('-f','4',$base,$aligned)
if (!(Test-Path -LiteralPath $keystore)) {
    Invoke-Checked (Join-Path $jdk 'keytool.exe') @('-genkeypair','-keystore',$keystore,'-storepass','android','-keypass','android','-alias','vikingo-debug','-keyalg','RSA','-keysize','2048','-validity','10000','-dname','CN=VikingoStream Local Build')
}
Invoke-Checked (Join-Path $tools 'apksigner.bat') @('sign','--ks',$keystore,'--ks-pass','pass:android','--key-pass','pass:android','--out',$output,$aligned)
Invoke-Checked (Join-Path $tools 'apksigner.bat') @('verify','--verbose',$output)
Get-Item $output | Select-Object FullName,Length

