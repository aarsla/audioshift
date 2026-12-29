# AudioShift

Local voice-to-text transcription for your desktop. Press a shortcut, speak, and your words appear as text — all processed on your device.

No accounts. No subscriptions. No cloud.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/audioshift-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="assets/audioshift-light.png">
  <img src="assets/audioshift-light.png" alt="AudioShift" width="100%">
</picture>

**[Download](https://github.com/aarsla/audioshift/releases)** | **[Website](https://audioshift.io)**

## Features

- **Global hotkey** — trigger recording from any app with `Option+Space` on Mac / `Ctrl+Space` on Windows (customizable)
- **Multiple speech models** — choose the best model for your needs:

  | Model | Engine | Languages | Size |
  |-------|--------|-----------|------|
  | Parakeet TDT 0.6B v3 | Parakeet | 25 European languages | ~660 MB |
  | Parakeet Ultra 0.6B | Parakeet | 25 European languages | ~670 MB |
  | Croatian/Bosnian Compact | FastConformer | Croatian, also usable for Bosnian | ~135 MB |
  | Whisper Large v3 Turbo (Q5) | Whisper | 100+ languages | ~574 MB |
  | Whisper Large v3 Turbo (Q8) | Whisper | 100+ languages | ~874 MB |
  | Whisper Medium (Q5) | Whisper | 100+ languages | ~539 MB |
  | Whisper Small (Q5) | Whisper | 100+ languages | ~190 MB |

- **Continuous dictation** (experimental): text appears at the cursor each time you pause, with spoken "new line" / "novi red" commands and a correction list. Nothing is saved to history unless you turn that on. Turn dictation on under Settings > Recording. For Croatian and Bosnian, use the Croatian/Bosnian Compact model, because Whisper makes more mistakes on short phrases
- **Auto-paste** — transcribed text is inserted directly into the active application
- **Multilingual support** — Whisper models support 100+ languages with optional translate-to-English
- **Transcription history** — searchable history with app context, audio recordings, and transcripts saved to `~/Documents/AudioShift`
- **Recording overlay** — four visual themes with real-time waveform visualization
- **Customizable** — themes (light/dark/system), accent colors, overlay position, start sounds
- **Auto-updates** — built-in updater

## Privacy

AudioShift processes everything locally. Zero network calls during transcription, no API keys, no audio leaves your device. The speech model is downloaded once on first launch and runs offline from that point.

## Platforms

| Platform | Version | Architecture | Distribution |
|----------|---------|-------------|--------------|
| macOS | 12+ | Apple Silicon | DMG |
| Windows | 10+ | x86_64 | NSIS installer |

## Installation

### macOS (Direct Download)

Download the `.dmg` from the [releases page](https://github.com/aarsla/audioshift/releases). The app is signed and notarized.

Three permissions are required:
- **Microphone** — to capture audio for transcription
- **Accessibility** — to paste transcribed text into the active application
- **Documents Folder** — to save transcription history and audio recordings to `~/Documents/AudioShift`

You'll be prompted on first use. Manage in **System Settings > Privacy & Security**.

### Windows

Download the `.exe` installer from the [releases page](https://github.com/aarsla/audioshift/releases).

**Important:** The Windows build is not code-signed. Windows will show a SmartScreen warning on first launch:

1. Click **"More info"** on the SmartScreen dialog
2. Click **"Run anyway"**

If the installer is blocked entirely, you may need to temporarily adjust: **Settings > Privacy & Security > Windows Security > App & browser control > Smart App Control** — set to **Off** or **Warn**.

#### If AudioShift does not install or start

The installer includes the runtime DLLs AudioShift needs and sets up WebView2 if it is missing. Versions 1.1.6 and earlier do not include the DLLs.

| Problem | Install |
|---------|---------|
| `MSVCP140.dll`, `MSVCP140_1.dll` or `VCRUNTIME140.dll` was not found (1.1.6 and earlier) | [Visual C++ Redistributable x64](https://aka.ms/vs/17/release/vc_redist.x64.exe) |
| WebView2 is missing or fails to install | [WebView2 Runtime](https://go.microsoft.com/fwlink/p/?LinkId=2124703) (needs internet) or the [offline installer, x64](https://go.microsoft.com/fwlink/?linkid=2124701) (~295 MB) |
| `DirectML.dll` was not found (1.1.6 and earlier) | A newer AudioShift version, or the `.msi` from the [releases page](https://github.com/aarsla/audioshift/releases) |

### Offline installation

To set up a computer without internet access, download these on another machine and copy them over:

1. The AudioShift installer from the [releases page](https://github.com/aarsla/audioshift/releases).
2. Windows only: the [WebView2 offline installer, x64](https://go.microsoft.com/fwlink/?linkid=2124701). Run it before the AudioShift installer. For AudioShift 1.1.6 and earlier, also install the [Visual C++ Redistributable x64](https://aka.ms/vs/17/release/vc_redist.x64.exe).
3. The files for at least one speech model from the table below.

Before opening AudioShift, create a folder named after the model ID inside the models folder:

- **Windows:** `%APPDATA%\io.audioshift.desktop\models\<model ID>\`
- **macOS:** `~/Library/Application Support/io.audioshift.desktop/models/<model ID>/`

Put the model files in that folder and rename them as shown. AudioShift only recognizes these exact names.

| Model ID | Download | Save as |
|----------|----------|---------|
| `parakeet-tdt-0.6b-v3` (all 5 files) | [encoder-model.int8.onnx](https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/14bad591109f9512ad41f964d38c55b3c5d4a67e/encoder-model.int8.onnx) (636 MB) | `encoder-model.onnx` |
| | [decoder_joint-model.int8.onnx](https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/14bad591109f9512ad41f964d38c55b3c5d4a67e/decoder_joint-model.int8.onnx) (24 MB) | `decoder_joint-model.onnx` |
| | [vocab.txt](https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/14bad591109f9512ad41f964d38c55b3c5d4a67e/vocab.txt) | `vocab.txt` |
| | [config.json](https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/14bad591109f9512ad41f964d38c55b3c5d4a67e/config.json) | `config.json` |
| | [nemo128.onnx](https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/14bad591109f9512ad41f964d38c55b3c5d4a67e/nemo128.onnx) | `nemo128.onnx` |
| `parakeet-ultra-0.6b` (all 3 files) | [encoder-model.int8.onnx](https://huggingface.co/Masterx/parakeet-tdt-0.6b-ultra-onnx/resolve/99b09f030a5a6efeaa13cf2cf54592100ce2c3f1/encoder-model.int8.onnx) (652 MB) | `encoder-model.onnx` |
| | [decoder_joint-model.int8.onnx](https://huggingface.co/Masterx/parakeet-tdt-0.6b-ultra-onnx/resolve/99b09f030a5a6efeaa13cf2cf54592100ce2c3f1/decoder_joint-model.int8.onnx) (18 MB) | `decoder_joint-model.onnx` |
| | [vocab.txt](https://huggingface.co/Masterx/parakeet-tdt-0.6b-ultra-onnx/resolve/99b09f030a5a6efeaa13cf2cf54592100ce2c3f1/vocab.txt) | `vocab.txt` |
| `fastconformer-hr` (all 4 files) | [encoder.int8.onnx](https://huggingface.co/Sporer/sherpa-onnx-stt-hr-fastconformer-hybrid-large-pc-int8/resolve/0cb38e63da3c8c16adc38a877a01f3bf7e524c89/encoder.int8.onnx) (131 MB) | `encoder.int8.onnx` |
| | [decoder.int8.onnx](https://huggingface.co/Sporer/sherpa-onnx-stt-hr-fastconformer-hybrid-large-pc-int8/resolve/0cb38e63da3c8c16adc38a877a01f3bf7e524c89/decoder.int8.onnx) (3 MB) | `decoder.int8.onnx` |
| | [joiner.int8.onnx](https://huggingface.co/Sporer/sherpa-onnx-stt-hr-fastconformer-hybrid-large-pc-int8/resolve/0cb38e63da3c8c16adc38a877a01f3bf7e524c89/joiner.int8.onnx) (1 MB) | `joiner.int8.onnx` |
| | [tokens.txt](https://huggingface.co/Sporer/sherpa-onnx-stt-hr-fastconformer-hybrid-large-pc-int8/resolve/0cb38e63da3c8c16adc38a877a01f3bf7e524c89/tokens.txt) | `tokens.txt` |
| `whisper-large-v3-turbo-q5_0` | [ggml-large-v3-turbo-q5_0.bin](https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin) (574 MB) | `model.bin` |
| `whisper-large-v3-turbo-q8_0` | [ggml-large-v3-turbo-q8_0.bin](https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q8_0.bin) (874 MB) | `model.bin` |
| `whisper-medium-q5_0` | [ggml-medium-q5_0.bin](https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-medium-q5_0.bin) (539 MB) | `model.bin` |
| `whisper-small-q5_1` | [ggml-small-q5_1.bin](https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small-q5_1.bin) (190 MB) | `model.bin` |

Open AudioShift and select that model during setup.

## Development

### Prerequisites

- [Rust](https://rustup.rs/) (rustup installs the version pinned in `rust-toolchain.toml`)
- [Node.js](https://nodejs.org/) 18+
- [pnpm](https://pnpm.io/)

### Make Targets

```bash
make dev          # Dev mode with hot reload
make build        # Production build
make check        # Rust type check
make check-ts     # TypeScript type check
make check-all    # All checks
make clean-dev    # Reset permissions, settings, history and restart dev
make run          # Build, reset, and open production .app
```

> **Note:** `cargo check` alone won't work — use `make check` which sets the required Tauri env vars.

### Stack

- **Frontend:** React 19, TypeScript, Vite 7, Tailwind CSS 4, shadcn/ui
- **Backend:** Tauri 2, cpal (audio capture), parakeet-rs + whisper-rs (transcription), tokio
- **Plugins:** global-shortcut, store, autostart, updater, process, opener

## License

MIT

The Parakeet and FastConformer models are downloaded separately and licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/): [Parakeet TDT 0.6B v3](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3) by NVIDIA and [Parakeet Ultra](https://huggingface.co/moondream/parakeet-ultra) by Moondream, converted to ONNX by [istupakov](https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx) and [Masterx](https://huggingface.co/Masterx/parakeet-tdt-0.6b-ultra-onnx). Croatian/Bosnian Compact is [stt_hr_fastconformer_hybrid_large_pc](https://huggingface.co/nvidia/stt_hr_fastconformer_hybrid_large_pc) by NVIDIA, converted by [Sporer](https://huggingface.co/Sporer/sherpa-onnx-stt-hr-fastconformer-hybrid-large-pc-int8).
