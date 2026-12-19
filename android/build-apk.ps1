param(
    [string] $KeystorePath = $env:VIKINGO_KEYSTORE_PATH,
    [string] $KeystorePass = $env:VIKINGO_KEYSTORE_PASS,
    [string] $KeyAlias = $env:VIKINGO_KEY_ALIAS
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$jdk = 'Z:\Android Studio\jbr\bin'
if ($env:JAVA_HOME -and (Test-Path (Join-Path $env:JAVA_HOME 'bin\javac.exe'))) {
    $jdk = Join-Path $env:JAVA_HOME 'bin'
}
$sdk = Join-Path $env:LOCALAPPDATA 'Android\Sdk'
if ($env:ANDROID_HOME) { $sdk = $env:ANDROID_HOME }
elseif ($env:ANDROID_SDK_ROOT) { $sdk = $env:ANDROID_SDK_ROOT }
$required = @('aapt2.exe','d8.bat','zipalign.exe','apksigner.bat')
$toolsets = @(Get-ChildItem (Join-Path $sdk 'build-tools') -Directory | Where-Object {
    $_.Name -match '^\d+\.\d+\.\d+$' -and [version]$_.Name -ge [version]'34.0.0'
} | Sort-Object { [version]$_.Name } -Descending)
$toolsets = @($toolsets | Where-Object Name -eq '36.0.0') + @($toolsets | Where-Object Name -ne '36.0.0')
$tools = $null
foreach ($candidate in $toolsets) {
    if (@($required | Where-Object { !(Test-Path (Join-Path $candidate.FullName $_)) }).Count -eq 0) {
        $tools = $candidate.FullName
        break
    }
}
if (!$tools) { throw 'Android Build Tools >= 34 incomplete' }
$platforms = @(Get-ChildItem (Join-Path $sdk 'platforms') -Directory | Where-Object {
    $_.Name -match '^android-(\d+)$' -and [int]$Matches[1] -ge 34 -and (Test-Path (Join-Path $_.FullName 'android.jar'))
} | Sort-Object { [int]($_.Name -replace 'android-','') } -Descending)
$platformDir = @($platforms | Where-Object Name -eq 'android-36') + @($platforms | Where-Object Name -ne 'android-36')
if (!$platformDir.Count) { throw 'Android platform >= 34 missing' }
$platform = Join-Path $platformDir[0].FullName 'android.jar'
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
$keystore = $KeystorePath
if (!$keystore) { $keystore = Join-Path $PSScriptRoot 'vikingo-debug.keystore' }
if (!$KeystorePass) { $KeystorePass = 'android' }
if (!$KeyAlias) { $KeyAlias = 'vikingo-debug' }
$env:VIKINGO_SIGNING_PASS = $KeystorePass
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
    Invoke-Checked (Join-Path $jdk 'keytool.exe') @('-genkeypair','-keystore',$keystore,'-storepass:env','VIKINGO_SIGNING_PASS','-keypass:env','VIKINGO_SIGNING_PASS','-alias',$KeyAlias,'-keyalg','RSA','-keysize','2048','-validity','10000','-dname','CN=VikingoStream Local Build')
}
Invoke-Checked (Join-Path $tools 'apksigner.bat') @('sign','--ks',$keystore,'--ks-pass','env:VIKINGO_SIGNING_PASS','--key-pass','env:VIKINGO_SIGNING_PASS','--ks-key-alias',$KeyAlias,'--out',$output,$aligned)
Invoke-Checked (Join-Path $tools 'apksigner.bat') @('verify','--verbose',$output)
Get-Item $output | Select-Object FullName,Length

