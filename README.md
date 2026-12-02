# Stemal

Stemal is a minimal Windows tray application for local, strict Spanish spelling correction.

## Current implementation

- Configurable global shortcut, initially Ctrl+Alt+A.
- The shortcut can be recorded in Ajustes. It must contain Ctrl, Alt, Shift or Windows plus one supported key (A-Z, 0-9, F1-F24 and common navigation keys).
- Windows registers the shortcut through RegisterHotKey. If another application owns it, Stemal reports the conflict and keeps the previous shortcut.
- GGUF model selected by path in settings; loaded lazily on first correction.
- Local inference through llama-cpp-python.
- Text selection captured through UI Automation first, with a temporary clipboard-copy fallback when the target does not expose a readable TextPattern.
- Clipboard capture snapshots and restores the previous plain-text clipboard content. For recognized terminal windows it uses Ctrl+Shift+C without clearing the clipboard first.
- Clipboard-captured selections are copied and compared again immediately before replacement; replacement then uses Ctrl+V and restores the previous plain-text clipboard content. UIA-captured selections continue to use direct Unicode input first.
- No text history or persistent text logging.
- Single-instance Windows mutex; additional launches exit without registering another hotkey or tray icon.

## Run from source

Python 3.11 on Windows is required.

```powershell
py -3.11 -m venv .venv
.\.venv\Scripts\Activate.ps1
python -m pip install -r requirements-dev.txt
python -m stemal
```

Configure the path to a compatible GGUF model in Ajustes. The first model load can take time.

## Mouse button mapping (TECKNET TK-MS317)

The TK-MS317 exposes standard Forward and Back mouse buttons. The manual does not document a TECKNET utility for assigning custom macros. On Windows, use a separate remapping utility such as X-Mouse Button Control and assign one side button to the keyboard shortcut configured in Stemal (default Ctrl+Alt+A). This mapping is external to Stemal and works only while the remapping utility is running. Keep the other side button's default navigation action if desired.

Do not configure Ctrl+A as part of the mouse macro in this initial setup: Stemal corrects the current selection, and Ctrl+A selects all text in the focused control (which can mean the entire document or webpage).

## Known limitations

UI Automation support varies by target application. If the focused control does not expose a readable selection, Stemal falls back to Ctrl+C (or Ctrl+Shift+C for recognized terminal window classes), reads the temporary clipboard text, and restores the previous plain-text clipboard content. Immediately before replacing a clipboard-captured selection, Stemal copies it again and compares it with the original. Clipboard restoration preserves plain text only, not every registered clipboard format; applications with unusual copy behavior or unrecognized terminal classes may still be unsupported. These paths require end-to-end validation on real Windows applications.

The startup option writes to the current user's Windows Run registry key.

## Test suite

Run `python -m pytest --cov=stemal --cov-report=term-missing` to execute unit tests and inspect line coverage. Tests cover correction-output guards, model adapter behavior, protected URLs/emails/paths/code, sentence chunking, settings persistence, hotkey parsing and Win32 keyboard-event layout. Windows UI Automation, real clipboard behavior and the actual GGUF still require end-to-end testing on Windows.

## Real-model evaluation

A fixed Spanish spelling benchmark is included in `evaluation/spanish_spelling.json`. It contains typo corrections, already-correct text, punctuation, formatting, protected content and ambiguous examples. Run it against the configured GGUF model:

```powershell
python scripts/evaluate_corrections.py --model "C:\ruta\al\modelo.gguf"
```

The runner writes per-case input, expected output, actual output, exact-match status, errors and timing to `evaluation/last_run.json`. Review the differences rather than treating the aggregate exact-match percentage as a complete measure of linguistic quality. Do not commit evaluation output containing private text; use only the fixed benchmark dataset.
