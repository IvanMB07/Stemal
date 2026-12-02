# Stemal

Stemal is a minimal Windows tray application for local, strict Spanish spelling correction.

## Current implementation

- Global shortcut: Ctrl+Alt+A.
- GGUF model selected by path in settings; loaded lazily on first correction.
- Local inference through llama-cpp-python.
- Text selection read through Windows UI Automation.
- Replacement sent as Unicode keyboard input to the original focused control. There is no clipboard-based capture. Replacement uses direct Unicode input first and a guarded clipboard fallback only if Windows rejects the direct insertion before sending any key; the previous clipboard text is restored best-effort.
- No text history or persistent text logging.
- Single-instance Windows mutex; additional launches exit without registering another hotkey or tray icon.\n- Custom Stemal SVG icon in the tray and settings window; startup preference stored in the per-user Windows Run registry key.

## Run from source

Python 3.11 on Windows is required.

```powershell
py -3.11 -m venv .venv
.\.venv\Scripts\Activate.ps1
python -m pip install -r requirements-dev.txt
python -m stemal
```

Configure the path to a compatible GGUF model in Ajustes. The first model load can take time.

## Known limitations

UI Automation support varies by target application. Stemal fails with an error when the focused control does not expose a single readable selection. Replacement rechecks the focused window and selected text before typing. Clipboard fallback is attempted only if direct Unicode insertion is rejected before any input event is sent; the prior plain-text clipboard content is restored best-effort. Unicode SendInput, clipboard fallback and UI Automation interoperability still require validation on real Windows applications. The initial implementation has not yet been validated against the target Gemma GGUF or packaged on Windows.

The shortcut is fixed to Ctrl+Alt+A. The startup option writes to the current user's Windows Run registry key.


## Test suite

Run `python -m pytest --cov=stemal --cov-report=term-missing` to execute unit tests and inspect line coverage. Tests cover correction-output guards, model adapter behavior, protected URLs/emails/paths/code, sentence chunking, settings persistence, Win32 keyboard-event layout, UTF-16 surrogate encoding, target-selection identity and replacement fallback decisions. Windows UI Automation, real clipboard behavior and the actual GGUF still require end-to-end testing on Windows.
