# Whisperdict

<p align="center">
  <strong>Private, offline voice dictation for desktop.</strong><br/>
  Press a shortcut. Speak. Get text where your cursor is.<br/>
  No cloud. No tracking. No nonsense.
</p>

<p align="center">
  <a href="https://github.com/nabby27/whisperdict/releases"><img alt="Latest release" src="https://img.shields.io/github/v/release/nabby27/whisperdict?sort=semver"></a>
  <a href="./LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/License-MIT-green.svg"></a>
  <img alt="Linux and Windows" src="https://img.shields.io/badge/Platform-Linux%20%7C%20Windows-blue">
  <img alt="Runs locally" src="https://img.shields.io/badge/Processing-100%25%20Local-black">
</p>

![Whisperdict demo](./public/assets/demo.gif)

## Why Whisperdict?

Most dictation tools:

- Send your voice to the cloud.
- Require subscriptions.
- Barely support Linux.
- Lock you into proprietary ecosystems.

**Whisperdict does the opposite.**

- Built for Linux and Windows users.
- 100% offline processing.
- Runs local Whisper models on your machine.
- No audio ever leaves your device.
- Instant global shortcut workflow.

If you care about privacy and want a good tool, this is for you.

## What it does

1. Press your global shortcut (`Ctrl+Alt+Space` by default).
2. Speak naturally.
3. Text appears where your cursor is.

No browser tabs.  
No context switching.  
No cloud latency.

## Privacy by design

Whisperdict uses local Whisper models via `whisper-rs`.

That means:

- Audio is processed entirely on your machine.
- No API calls.
- No telemetry.
- No external servers.
- Works fully offline.

Airplane mode compatible.

## Features

- Global system-wide shortcut
- Multiple local Whisper models (`tiny` → `large`)
- In-app model download & management
- Language selection
- Automatic clipboard + paste injection
- Lightweight desktop UI
- Usage counter
- Open source

## Installation

### Download

Grab the latest release:

👉 https://github.com/nabby27/whisperdict/releases


### Build from source on Windows

Prerequisites:

- Node.js 20+ and npm
- Rust stable (`x86_64-pc-windows-msvc`)
- Visual Studio C++ Build Tools (Desktop development with C++)
- Windows 10/11 SDK
- CMake
- Microsoft Edge WebView2 Runtime

Commands:

1. `npm install`
2. `npm run tauri -- dev`
3. `npm run tauri -- build`

Notes:

- The wrapper script auto-detects Visual Studio tools and Windows SDK paths.
- `libclang.dll` is required. Install LLVM or the Clang component from Visual Studio.
- Select the bundle format explicitly if needed, for example `--bundles nsis`.

## Defaults

- Shortcut: `Ctrl+Alt+Space`
- Model: `base`
- Language: `en`
- Free usage counter: `50` transcriptions

## Built With

- Tauri 2
- Rust (audio capture, hotkeys, whisper-rs, paste automation)
- React + TypeScript (Vite)

## Who is this for?

- Developers on Linux or Windows
- Privacy-conscious users
- Writers who prefer speaking over typing
- People tired of cloud dictation tools

If you want desktop dictation without giving your voice to Big Tech, this is it.

## Contributing

Issues and PRs are welcome. If you find a bug or want a feature, open an issue with:

- OS/Linux distro
- Desktop environment
- Steps to reproduce
- Expected vs actual behavior

## License

This project is licensed under the MIT License. See `LICENSE`.
