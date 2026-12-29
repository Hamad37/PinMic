# PinMic AI

This optional Windows receiver changes your voice live on the CPU. It reads the pairing created by [regular PinMic](../README.md), keeps its settings separate and uses the same Android app. The model has a fixed speaker bank. It does not train on recordings.

## Local dependencies

In addition to the [Windows build tools](../README.md#build-pinmic), use an x64 CPU with AVX2 and FMA, an installed Windows speech voice and local copies of the following dependencies that you have permission to use.

- The compatible Windows x64 MSVC static inference library with the `Beatrice20rc0_*` API from [Project Beatrice](https://prj-beatrice.com/). See the project's [third-party and inference library notices](https://github.com/prj-beatrice/beatrice-vst/blob/main/LICENSES_BUNDLED.txt).
- The exact [Beatrice RC0 JVS model files](https://huggingface.co/fierce-cats/beatrice-2.0.0-alpha/tree/9f9562128f6f1f6fb775988edc34060d25063d57/rc.0) checked in [neural.rs](neural.rs). Consult the model provider and the [JVS](https://sites.google.com/site/shinnosuketakamichi/research-topics/jvs_corpus) and [JVS-MuSiC](https://sites.google.com/site/shinnosuketakamichi/research-topics/jvs_music) terms for your use.

The library and weights are external to this repository. Do not commit them or assume that permission to use a dependency includes permission to redistribute it in a build.

## Build

Use this layout under the ignored `ai/local/` directory. Alternatively, set `PINMIC_AI_DIR` to another folder with the same contents.

```text
ai/local/
  beatrice.lib
  model/
    embedding_setter.bin
    phone_extractor.bin
    pitch_estimator.bin
    speaker_embeddings.bin
    waveform_generator.bin
```

From the repository root in PowerShell 7, run

```powershell
.\build-windows.ps1 -AI -Test
```

The script generates a synthetic preview using local Windows speech synthesis, runs the receiver tests and builds `target\release\PinMicAI.exe` with a sibling `model` folder. Leave the folder next to the executable. Omit `-Test` to skip tests. The loopback test uses a simulated phone and an in-memory sink. It switches between Peach and Smoky and checks mute without sending sound into a call.

## Use

1. Pair your Android phone in regular PinMic once. Stop the microphone on the phone and close regular PinMic on Windows.
2. Start **PinMicAI.exe**. Choose a preset. **Preview voice** plays the synthetic phrase through the default Windows audio output. Use headphones.
3. Click **Start AI mic**. When the receiver shows **Ready**, open PinMic on Android or tap **Start microphone**. Select **Virtual Mic (Virtual Mic for AudioRelay)** in your chat app.
4. To go back to your regular voice, stop the microphone on Android, close PinMic AI, open regular PinMic and reconnect the phone.

If the model fails to load, check the dependency versions and files. The AI receiver does not switch to sending unprocessed speech.

## Presets and shortcuts

| Key | Preset | Voice | Pitch (semitones) | Formant |
| --- | --- | --- | --- | --- |
| 1 | Titan | 006 | −5 | −1.5 |
| 2 | Rogue | 022 | −2 | 0.0 |
| 3 | Atlas | 041 | +1 | +0.5 |
| 4 | Velvet | 092 | +5 | −0.5 |
| 5 | Nova | 060 | +8 | +0.5 |
| 6 | Sprite | 026 | +11 | +1.5 |
| 7 | Peach | 004 | +11 | +1.0 |
| 8 | Smoky | 064 | +4 | −0.5 |

Use **1–8** in the app or enable **Game shortcuts** to use **Ctrl + Alt + 1–8** while playing. **M** or **Ctrl + Alt + M** mutes the Windows output. Muting leaves the phone recording and transmitting. Stop the phone microphone to end capture.

You can change voice, pitch and formant while live. Select the preset again to restore its defaults. The phone controls gain, suppression and clarity. The model processes 16 kHz input and produces 24 kHz output. The receiver converts between those rates and the 48 kHz stream.
