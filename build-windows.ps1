# PowerShell 7, Rust x64 MSVC and the Windows SDK.
param([switch]$AI, [switch]$Test)
$ErrorActionPreference='Stop'
Set-Location $PSScriptRoot
$target=if ($env:CARGO_TARGET_DIR){$env:CARGO_TARGET_DIR}else{"$PSScriptRoot\target"}
$app=if ($AI){'PinMicAI'}else{'PinMic'}
$features=if ($AI){@('--features','ai')}else{@()}
$target=[IO.Path]::GetFullPath($target,$PSScriptRoot)
if ($AI){
    $local=if ($env:PINMIC_AI_DIR){$env:PINMIC_AI_DIR}else{"$PSScriptRoot\ai\local"}
    $local=[IO.Path]::GetFullPath($local,$PSScriptRoot)
    if (!(Test-Path -LiteralPath "$local\beatrice.lib" -PathType Leaf)){
        throw "Missing beatrice.lib. See ai/README.md for the optional local dependencies."
    }
    $models='phone_extractor.bin','pitch_estimator.bin','waveform_generator.bin','embedding_setter.bin','speaker_embeddings.bin'
    foreach ($file in $models){
        if (!(Test-Path -LiteralPath "$local\model\$file" -PathType Leaf)){
            throw "Missing $file. Check the model folder described in ai/README.md."
        }
    }
}
$kits=[Environment]::GetFolderPath("ProgramFilesX86")
$rc=Get-ChildItem "$kits\Windows Kits\10\bin\*\x64\rc.exe" | Sort-Object FullName -Descending | Select-Object -First 1
if (!$rc){throw 'Windows SDK resource compiler not found.'}
[void][IO.Directory]::CreateDirectory($target)
Add-Type -AssemblyName System.Drawing
# Render the same five-stroke mark as the Android launcher icon.
$img=[Drawing.Bitmap]::new(128,128)
$g=[Drawing.Graphics]::FromImage($img)
$g.SmoothingMode='AntiAlias'
$g.ScaleTransform(128/48,128/48)
$fill=if ($AI){[Drawing.Color]::FromArgb(185,152,255)}else{[Drawing.Color]::FromArgb(109,239,202)}
$ink=if ($AI){[Drawing.Color]::FromArgb(27,21,45)}else{[Drawing.Color]::FromArgb(16,23,28)}
$mint=[Drawing.SolidBrush]::new($fill)
$pen=[Drawing.Pen]::new($ink,4)
$pen.StartCap='Round'
$pen.EndCap='Round'
$round=[Drawing.Drawing2D.GraphicsPath]::new()
$round.AddArc(0,0,24,24,180,90)
$round.AddArc(24,0,24,24,270,90)
$round.AddArc(24,24,24,24,0,90)
$round.AddArc(0,24,24,24,90,90)
$round.CloseFigure()
$g.FillPath($mint,$round)
for($i=0;$i -lt 5;$i++){
    $h=@(3,8,14,7,3)[$i]
    $x=10+7*$i
    $g.DrawLine($pen,$x,(24-$h),$x,(24+$h))
}
$stream=[IO.MemoryStream]::new()
$img.Save($stream,[Drawing.Imaging.ImageFormat]::Png)
$writer=[IO.BinaryWriter]::new([IO.File]::Create("$target\PinMic.ico"))
$writer.Write([byte[]](0,0,1,0,1,0,128,128,0,0,1,0,32,0))
$writer.Write([int]$stream.Length)
$writer.Write([int]22)
$writer.Write($stream.ToArray())
$writer.Dispose()
$stream.Dispose()
$g.Dispose()
$img.Dispose()
$round.Dispose()
$pen.Dispose()
$mint.Dispose()
'1 ICON "PinMic.ico"' | Set-Content -Encoding ascii -LiteralPath "$target\PinMic.rc"
Push-Location $target
try {
    & $rc.FullName /nologo /fo PinMic.res PinMic.rc
    if ($LASTEXITCODE){throw "Resource compiler failed"}
} finally {Pop-Location}
$oldFlags=$env:CARGO_ENCODED_RUSTFLAGS
$oldDemo=$env:PINMIC_DEMO
$oldDir=$env:PINMIC_AI_DIR
try {
    if ($AI) {
        $env:PINMIC_AI_DIR=$local
        $env:PINMIC_DEMO="$target\pinmic-preview.raw"
        & "$PSScriptRoot\ai\make-preview.ps1" -OutputFile $env:PINMIC_DEMO
        $env:CARGO_ENCODED_RUSTFLAGS=("-Ctarget-feature=+crt-static","-Lnative=$local" -join [char]31)
    }
    if ($Test) {
        cargo test --release --locked @features --bin $app
        if ($LASTEXITCODE){throw "Receiver tests failed"}
    }
    cargo rustc --release --locked @features --bin $app -- -C "link-arg=$target\PinMic.res"
    if ($LASTEXITCODE){throw "Cargo build failed"}
    if ($AI){
        [void][IO.Directory]::CreateDirectory("$target\release\model")
        foreach ($file in $models){
            Copy-Item -LiteralPath "$local\model\$file" -Destination "$target\release\model\$file" -Force
        }
    }
    Get-Item "$target\release\$app.exe" | Select-Object FullName,Length
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS=$oldFlags
    $env:PINMIC_DEMO=$oldDemo
    $env:PINMIC_AI_DIR=$oldDir
}
