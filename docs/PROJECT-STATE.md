# Stemal — Project State

Updated: 2026-12-27

## Implemented in main
- Native Win32 tray resident in Rust (`crates/stemal`), configurable global hotkey (default Ctrl+Alt+A), GGUF path selection and start with Windows from the tray menu.
- Clipboard capture/insertion as the single flow: copy selection, correct, paste, restore previous plain text. Image or file clipboards abort before any keystroke. Terminal-aware chords (Ctrl+Shift+C/V, Shift+Insert for PuTTY), elevated-window (UIPI) rejection.
- Local inference in a separate `llama-server` sidecar (pinned llama.cpp Vulkan build, SHA256 verified at install), dedicated GPU chosen by name, `enable_thinking=false`, loopback only with a per-launch random key. The sidecar starts on first correction and shuts down after 10 minutes idle.
- Pure correction pipeline in `crates/stemal-core`: protected inline content (URLs, emails, paths and code), chunking up to 120 words, Spanish-only prompt, word-by-word conservative validation, NFD to NFC normalization.
- Own charcoal/orange icon in tray, notifications and executable resource.
- Diagnostics log with size rotation; metadata only, never user text.
- Windows Actions workflow runs `cargo test --workspace` on PR/push; release build and artifact only on manual dispatch.

## Measured on the user's machine (Lenovo LOQ, RTX 4060 Laptop)
- Resident idle RAM: 13.4 MB working set (2.1 MB private), 14.8 MB after a correction. The retired Python version used about 150 MB idle.
- Warm correction: about 314-339 ms. Cold sidecar start: about 2.6 s.
- Sidecar shutdown after 10 idle minutes verified; resident stays in tray.
- 112 resident tests and 37 core tests green on Windows and in CI.

## Not yet verified
- Automatic start after reboot or sign-in.
- Exact behaviour in applications outside the user's real use (browser, WhatsApp, editors, terminals).

## Known limitations
- Clipboard restore preserves plain text only; rich formats are lost, image/file clipboards abort untouched.
- Integrated terminals in VS Code/JetBrains are treated as normal editors.
- The sidecar key travels on its command line, visible to same-user processes; a conscious documented decision.
- `typo_19` ("Haber si" -> "A ver si") is rejected by design: the validator never replaces one word with two.
