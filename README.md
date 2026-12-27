# Stemal

A minimal, privacy-focused local AI spelling correction tool for Windows, based on Stet.

Select text anywhere, press **Ctrl+Alt+A**, and Stemal fixes only the spelling
(Spanish, es-ES) with a local GGUF model. Nothing leaves your machine: no
accounts, no telemetry, no cloud.

## How it works

- A tiny native Win32 resident (Rust) lives in the system tray using about
  13 MB of RAM. It captures the selection through the clipboard, restores
  your previous clipboard afterwards, and pastes the correction in place.
- Inference runs in a separate `llama-server` sidecar (llama.cpp, Vulkan)
  that starts on the first correction and shuts down after 10 minutes idle,
  so the model costs no memory while you are not using it.
- Corrections are conservative by design: a validator rejects any change
  that is not a safe spelling fix, and URLs, emails, paths and code fragments
  are protected. Formatting, line breaks and lists are preserved.

## Install

```powershell
.\scripts\install-stemal-rust.ps1
```

This builds the resident in release mode, downloads the pinned llama.cpp
Vulkan build (SHA256 verified) into `%LOCALAPPDATA%\Programs\Stemal\llama`,
copies `stemal.exe` next to it and registers start with Windows. Pick your
GGUF model from the tray menu on first run.

## Layout

- `crates/stemal` — Win32 resident: hotkey, clipboard flow, tray, sidecar client.
- `crates/stemal-core` — pure correction pipeline (masking, chunking, validation).
- `evaluation/` — Spanish spelling evaluation cases used by the test suite.
- `scripts/` — installer and RAM measurement.

## License

GPL-3.0-only. Based on Stet; see `NOTICE.md`.
