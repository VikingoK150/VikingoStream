$ErrorActionPreference='Stop'
$root=Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$android=Split-Path -Parent $PSScriptRoot
$jdk='Z:\Android Studio\jbr\bin'
$build=Join-Path $android 'build\tests'
New-Item -ItemType Directory -Force $build | Out-Null
$sources=@(Get-ChildItem -File (Join-Path $android 'src\com\vikingonet\vikingostream\proto') -Filter '*.java' | ForEach-Object FullName)
& "$jdk\javac.exe" --release 17 -encoding UTF-8 -d $build @sources (Join-Path $PSScriptRoot 'Interop.java') (Join-Path $PSScriptRoot 'ReverseInterop.java')
if($LASTEXITCODE -ne 0){throw 'javac failed'}
$dist=Join-Path $root 'dist\VikingoStream'
$testDir=Join-Path $build ([Guid]::NewGuid().ToString())
New-Item -ItemType Directory $testDir | Out-Null
$procs=@()
try {
    $procs+=Start-Process (Join-Path $dist 'vikingo-cloud.exe') -ArgumentList @('--bind','127.0.0.1:39820','--db','test.db') -WorkingDirectory $testDir -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $testDir 'cloud.log') -RedirectStandardError (Join-Path $testDir 'cloud-err.log')
    $procs+=Start-Process (Join-Path $dist 'vikingo-rendezvous.exe') -ArgumentList @('--bind','127.0.0.1:39810','--secret','android-test-secret') -WorkingDirectory $testDir -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $testDir 'rendezvous.log') -RedirectStandardError (Join-Path $testDir 'rendezvous-err.log')
    $procs+=Start-Process (Join-Path $dist 'VikingoStream.exe') -ArgumentList @('--role','host','--bind','127.0.0.1:39800','--token','android-test-token','--vps','127.0.0.1:39810','--host-id','android-test','--vps-secret','android-test-secret') -WorkingDirectory $testDir -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $testDir 'host.log') -RedirectStandardError (Join-Path $testDir 'host-err.log')
    Start-Sleep -Seconds 3
    & "$jdk\java.exe" -cp $build Interop
    $result=$LASTEXITCODE
    Start-Sleep -Seconds 2
    Get-Content (Join-Path $testDir 'host.log'),(Join-Path $testDir 'host-err.log')
    if($result -ne 0){throw "Interop failed ($result)"}
    $video=Join-Path $testDir 'reverse.h264'
    & ffmpeg -hide_banner -loglevel error -y -f lavfi -i 'testsrc2=size=640x360:rate=60' -t 3 -c:v libx264 -preset ultrafast -tune zerolatency -x264-params 'aud=1:repeat-headers=1:keyint=60' -f h264 $video
    if($LASTEXITCODE -ne 0){throw 'H264 fixture failed'}
    $procs+=Start-Process "$jdk\java.exe" -ArgumentList @('-cp',('"' + $build + '"'),'ReverseInterop',('"' + $video + '"')) -WorkingDirectory $testDir -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $testDir 'reverse-host.log') -RedirectStandardError (Join-Path $testDir 'reverse-host-err.log')
    Start-Sleep -Seconds 2
    Push-Location $root
    try {
        cargo test -p vikingo-proto android_host_java_interop -- --ignored
        if($LASTEXITCODE -ne 0){throw 'Rust Android action interoperability failed'}
    } finally { Pop-Location }
    Start-Sleep -Milliseconds 500
    foreach($action in 1..7){
        $hits=@(Get-Content (Join-Path $testDir 'reverse-host.log') | Where-Object {$_ -eq "AndroidAction $action"}).Count
        if($hits -ne 2){throw "AndroidAction $action expected Java and Rust callbacks, got $hits"}
    }
    $client=Start-Process (Join-Path $dist 'VikingoStream.exe') -ArgumentList @('--role','client','--host','127.0.0.1:39801','--token','android-test-token','--mode','video','--fps','60','--no-audio','--bench-secs','4') -WorkingDirectory $testDir -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $testDir 'reverse-client.log') -RedirectStandardError (Join-Path $testDir 'reverse-client-err.log')
    $procs+=$client
    if(!$client.WaitForExit(20000)){throw 'Reverse benchmark timeout'}
    Get-Content (Join-Path $testDir 'reverse-client.log'),(Join-Path $testDir 'reverse-client-err.log'),(Join-Path $testDir 'reverse-host.log')
    $summary=Get-Content (Join-Path $testDir 'reverse-client.log') | Where-Object {$_ -match 'summary decoder_mode=HW_D3D11'} | Select-Object -Last 1
    if(!$summary -or $summary -notmatch 'drop=0 loss_pct=0\.00%' -or $summary -notmatch 'fps=([0-9.]+)' -or [double]$Matches[1] -le 30){throw 'Reverse benchmark failed'}
    $relayClient=Start-Process (Join-Path $dist 'VikingoStream.exe') -ArgumentList @('--role','client','--vps','127.0.0.1:39810','--host-id','android-reverse','--vps-secret','android-test-secret','--transport','relay','--token','android-test-token','--mode','video','--fps','60','--no-audio','--bench-secs','4') -WorkingDirectory $testDir -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $testDir 'reverse-relay.log') -RedirectStandardError (Join-Path $testDir 'reverse-relay-err.log')
    $procs+=$relayClient
    if(!$relayClient.WaitForExit(20000)){throw 'Reverse RELAY benchmark timeout'}
    Get-Content (Join-Path $testDir 'reverse-relay.log'),(Join-Path $testDir 'reverse-relay-err.log')
    $summary=Get-Content (Join-Path $testDir 'reverse-relay.log') | Where-Object {$_ -match 'summary decoder_mode=HW_D3D11'} | Select-Object -Last 1
    if(!$summary -or $summary -notmatch 'drop=0 loss_pct=0\.00%' -or $summary -notmatch 'fps=([0-9.]+)' -or [double]$Matches[1] -le 30){throw 'Reverse RELAY benchmark failed'}
}finally{
    foreach($proc in $procs){if(!$proc.HasExited){Stop-Process -Id $proc.Id -ErrorAction SilentlyContinue}}
    $remaining=@($procs | Where-Object {Get-Process -Id $_.Id -ErrorAction SilentlyContinue}).Count
    $ffmpeg=@(Get-Process ffmpeg -ErrorAction SilentlyContinue).Count
    Write-Output "ffmpeg_remaining=$ffmpeg residual_test_processes=$remaining"
}




