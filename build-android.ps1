# PowerShell 7, Android SDK 35, NDK r27d, JDK 17+, Rust stable.
param([string]$Build="$PSScriptRoot\android\build",[switch]$SkipRust)
$ErrorActionPreference='Stop'
Set-Location $PSScriptRoot
if (!$env:ANDROID_HOME){$env:ANDROID_HOME="$env:LOCALAPPDATA\Android\Sdk"}
if (!$env:ANDROID_NDK_HOME){$env:ANDROID_NDK_HOME="$env:ANDROID_HOME\ndk\27.3.13750724"}
$bt="$env:ANDROID_HOME\build-tools\35.0.1"
$sdk="$env:ANDROID_HOME\platforms\android-35\android.jar"
$tools="$env:ANDROID_NDK_HOME\toolchains\llvm\prebuilt\windows-x86_64\bin"
$java="$env:JAVA_HOME\bin"
$target=if ($env:CARGO_TARGET_DIR){$env:CARGO_TARGET_DIR}else{"$PSScriptRoot\target"}
$abis=[ordered]@{'aarch64-linux-android'='arm64-v8a';'armv7-linux-androideabi'='armeabi-v7a';'x86_64-linux-android'='x86_64'}
function Invoke-BuildTool { $exe,$params=$args; & $exe @params; if ($LASTEXITCODE) {throw "$exe failed ($LASTEXITCODE)"} }
if (!$SkipRust){
    $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$tools\aarch64-linux-android26-clang.cmd"
    $env:CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER="$tools\armv7a-linux-androideabi26-clang.cmd"
    $env:CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER="$tools\x86_64-linux-android26-clang.cmd"
    $previous=$env:RUSTFLAGS
    $env:RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"
    try { Invoke-BuildTool cargo build --locked --release --lib --target aarch64-linux-android --target x86_64-linux-android --target armv7-linux-androideabi }
    finally {$env:RUSTFLAGS=$previous}
}
$run=Join-Path $Build ("job-"+[Guid]::NewGuid().ToString('N').Substring(0,8))
foreach($sub in 'gen','classes','payload','tests') { [void][IO.Directory]::CreateDirectory("$run\$sub") }
Invoke-BuildTool "$java\javac.exe" -encoding UTF-8 -d "$run\tests" android\src\app\pinmic\PairResult.java android\src\app\pinmic\SessionLoop.java android\test\app\pinmic\PairResultTest.java android\test\app\pinmic\SessionLoopTest.java
Invoke-BuildTool "$java\java.exe" -cp "$run\tests" app.pinmic.PairResultTest
Invoke-BuildTool "$java\java.exe" -cp "$run\tests" app.pinmic.SessionLoopTest
Invoke-BuildTool "$bt\aapt2.exe" compile --dir android\res -o "$run\res.zip"
Invoke-BuildTool "$bt\aapt2.exe" link -I $sdk --manifest android\AndroidManifest.xml --java "$run\gen" -o "$run\base.apk" "$run\res.zip"
$sources=Get-ChildItem -Path android\src,"$run\gen" -Recurse -Filter '*.java' | ForEach-Object FullName
Invoke-BuildTool "$java\javac.exe" -encoding UTF-8 -source 8 -target 8 -bootclasspath "$sdk;$bt\core-lambda-stubs.jar" -d "$run\classes" @sources
Invoke-BuildTool "$java\jar.exe" cf "$run\classes.jar" -C "$run\classes" .
Invoke-BuildTool "$java\java.exe" -cp "$bt\lib\d8.jar" com.android.tools.r8.D8 --release --min-api 26 --lib $sdk --output "$run\payload" "$run\classes.jar"
foreach($a in $abis.GetEnumerator()){
    $lib="$run\payload\lib\$($a.Value)"
    [void][IO.Directory]::CreateDirectory($lib)
    Copy-Item -LiteralPath "$target\$($a.Key)\release\libpinmic.so" -Destination $lib
}
Invoke-BuildTool "$java\jar.exe" uf "$run\base.apk" -C "$run\payload" .
Invoke-BuildTool "$bt\zipalign.exe" -P 16 -f 4 "$run\base.apk" "$run\aligned.apk"
# One local signing identity per build directory. Do not distribute this key or password.
$key="$Build\pinmic.p12"
$secret="$Build\signing-password"
if (!(Test-Path -LiteralPath $key)) {
    $password=[Convert]::ToBase64String([Security.Cryptography.RandomNumberGenerator]::GetBytes(32))
    [IO.File]::WriteAllText($secret,$password)
    Invoke-BuildTool "$java\keytool.exe" -genkeypair -keystore $key -storetype PKCS12 '-storepass:file' $secret -alias pinmic -keyalg RSA -keysize 3072 -validity 10000 -dname "CN=PinMic Local Build"
}
Invoke-BuildTool "$java\java.exe" -jar "$bt\lib\apksigner.jar" sign --ks $key --ks-pass "file:$secret" --v4-signing-enabled false --out "$Build\PinMic.apk" "$run\aligned.apk"
Invoke-BuildTool "$java\java.exe" -jar "$bt\lib\apksigner.jar" verify --verbose "$Build\PinMic.apk"
Get-Item "$Build\PinMic.apk" | Select-Object FullName,Length
