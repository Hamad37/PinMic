# Generate the demo on this machine. No microphone or cloud service is used.
param([Parameter(Mandatory)][string]$OutputFile)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Speech
$synth=[System.Speech.Synthesis.SpeechSynthesizer]::new()
$stream=[IO.MemoryStream]::new()
try {
    $pcm=[System.Speech.AudioFormat.SpeechAudioFormatInfo]::new(
        48000, [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen,
        [System.Speech.AudioFormat.AudioChannel]::Mono)
    $synth.SetOutputToAudioStream($stream,$pcm)
    $synth.Speak('Hey team, can you hear me? This is my voice in PinMic. Ready for one more game?')
    $synth.SetOutputToNull()
    if ($stream.Length -lt 96000) {throw 'Install a Windows speech voice to generate the preview.'}
    # Keep complete 10 ms blocks and allow time for switching and muting in the loopback test.
    $length=[Math]::Max(620,[int][Math]::Ceiling($stream.Length / 960))
    $stream.SetLength($length * 960)
    [IO.File]::WriteAllBytes($OutputFile,$stream.ToArray())
} finally {
    $synth.Dispose()
    $stream.Dispose()
}
