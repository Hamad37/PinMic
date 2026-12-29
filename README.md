# PinMic

Use an Android phone as a Windows microphone over your local network. The phone captures 48 kHz mono audio. A Rust receiver on the PC handles playback, noise suppression, mic gain and voice clarity. Choose the virtual microphone in a game, a voice chat app or a recorder.

| Windows receiver | What it does | How to build |
| --- | --- | --- |
| **PinMic** | Regular microphone with pairing, automatic reconnection and adjustable cleanup | [Standard build](#build-pinmic) |
| **PinMic AI** | Live voice conversion with 100 voice choices, eight presets and keyboard shortcuts | [AI build and controls](ai/README.md) |

Both receivers use the same [Android app](android/) and saved pairing. This repository contains source code. Build the apps locally. The virtual microphone driver, AI library, model weights and signing keys are separate.

## Requirements

- **Android 8 or later** with 48 kHz microphone support on ARM64, ARMv7 or x86-64.
- **Windows x64** with AudioRelay 0.27.5 and its Virtual Mic driver installed in the default location. PinMic checks the installed bridge against a known SHA-256 digest. Other versions may fail that check. See [the adapter](src/driver.rs).
- **One private LAN** with the phone on Wi-Fi. The PC can use Ethernet or Wi-Fi. Allow the receiver on trusted private networks if Windows asks. The phone needs to reach the PC on UDP port 47381. No router port forwarding is needed.

## Build PinMic

Run these commands in PowerShell 7 from the repository root. Install stable Rust for x64 MSVC, the Visual Studio C++ build tools and a Windows SDK.

```powershell
.\build-windows.ps1
```

The output is `target\release\PinMic.exe`. The default build has no AI dependency.

For Android, install JDK 17, Android SDK platform 35, build-tools 35.0.1 and NDK r27d. Set `JAVA_HOME`, `ANDROID_HOME` and `ANDROID_NDK_HOME` to the respective installation directories.

```powershell
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
.\build-android.ps1
```

The script runs the Java tests and creates `android\build\PinMic.apk`. It also creates a local signing key and password in the build folder. Keep both private and back them up separately. Use the same signing identity for upgrades. A build signed with a different key requires uninstalling the existing app, which removes its saved pairing.

## Pair and go live

1. Quit AudioRelay from the Windows tray, leaving its driver installed. Start **PinMic.exe**.
2. Copy the APK to the phone's Downloads folder and open it in Files. If Android requests permission to install from this source, you can turn it off again after installation.
3. Enter the PC address and the eight-digit code shown in the Windows window, including leading zeros. Tap **Start microphone** and grant microphone permission. Allow notifications for a Stop button outside the app.
4. When both apps show **Live**, select **Virtual Mic (Virtual Mic for AudioRelay)** as the input in your game or chat app. Try the app's microphone test with headphones.

**Start mic on opening** is on by default. After pairing, opening the phone app can start recording as soon as the saved PC responds. Locking the screen or switching apps can leave the mic live. Tap **Stop microphone** or use **Stop** in the notification to end recording. Turn off automatic start if you prefer to start manually.

To change receivers, stop the phone mic and close the active Windows receiver first. Follow the [AI instructions](ai/README.md) to use voice conversion. Only one receiver can listen on the port at a time.

## Tune the microphone

| Control | Default | Adjustment |
| --- | --- | --- |
| Gain | Medium, +3 dB | Low gives −6 dB and High gives +10 dB. Set a custom gain between −12 and +18 dB. |
| Noise suppression | 65% | Increase it for steady fan noise. Reduce it if syllables sound muffled. Turning it off releases the denoiser. |
| Voice clarity | On | Reduces low rumble, boosts speech presence and smooths loud phrases. |

Settings sync between the regular receiver and phone when connected. To hear the unprocessed input in regular PinMic, set gain to 0 dB and switch off suppression and clarity.

## Troubleshooting

- **Waiting for PC** — Check that both devices can communicate on the LAN. Guest Wi-Fi isolation or a VPN can interfere. If the PC's address changed, stop retries and enter the new address. The phone releases the recorder during a network outage and retries for up to two minutes.
- **Pairing failed** — Use the current code in regular PinMic. The PC remembers one phone. Use **Forget phone** and **Forget PC** to clear both sides before pairing again.
- **Meter moves but the call is silent** — Check the selected input, Windows microphone permissions, the chat app's mute switch and any additional noise gate. Quit the AudioRelay tray app if it restarted.
- **Setup needed** — Check for `C:\Program Files (x86)\AudioRelay\runtime\bin\native-driver.dll` from the supported installation. The driver bridge is version-specific.

## Development and testing

The [shared Rust library](src/lib.rs) handles 10 ms packets and authenticated sessions. [Receiver code](src/receiver.rs) handles reconnection and [playout](src/playout.rs) handles reordering and short losses. The [Android service](android/src/app/pinmic/MicService.java) handles microphone access and foreground recording. Audio processing runs locally. The app does not store recordings.

Pairing uses SPAKE2 with key confirmation. Android Keystore and Windows DPAPI protect the remembered credential. Audio and controls use ChaCha20-Poly1305. Keep pairing codes private and use a trusted network. The implementation has not had an independent security audit.

```powershell
cargo test --release --locked
cargo test --release --locked --lib -- --ignored --nocapture
```

The second command simulates six hours of packets with losses, reordering and duplicates. It exercises packet handling separately from actual phone battery life, Wi-Fi conditions and driver latency.

See [Rust dependency notices](THIRD-PARTY-NOTICES.txt) and the [AI dependency notes](ai/README.md#local-dependencies). PinMic is an independent project.
