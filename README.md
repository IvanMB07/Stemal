# Stemal

Stemal is a minimal Windows tray application for local, strict Spanish spelling correction.

## Current implementation

- Global shortcut: Ctrl+Alt+A.
- GGUF model selected by path in settings; loaded lazily on first correction.
- Local inference through llama-cpp-python.
- Text selection captured through UI Automation first, with a temporary clipboard-copy fallback when the target does not expose a readable TextPattern.
- Clipboard capture snapshots and restores the previous plain-text clipboard content. For recognized terminal windows it uses Ctrl+Shift+C without clearing the clipboard first.
- Clipboard-captured selections are copied and compared again immediately before replacement; replacement then uses Ctrl+V and restores the previous plain-text clipboard content. UIA-captured selections continue to use direct Unicode input first.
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

UI Automation support varies by target application. If the focused control does not expose a readable selection, Stemal falls back to Ctrl+C (or Ctrl+Shift+C for recognized terminal window classes), reads the temporary clipboard text, and restores the previous plain-text clipboard content. Immediately before replacing a clipboard-captured selection, Stemal copies it again and compares it with the original. Clipboard restoration preserves plain text only, not every registered clipboard format; applications with unusual copy behavior or unrecognized terminal classes may still be unsupported. These paths require end-to-end validation on real Windows applications.

The shortcut is fixed to Ctrl+Alt+A. The startup option writes to the current user's Windows Run registry key.


## Test suite

Run `python -m pytest --cov=stemal --cov-report=term-missing` to execute unit tests and inspect line coverage. Tests cover correction-output guards, model adapter behavior, protected URLs/emails/paths/code, sentence chunking, settings persistence, Win32 keyboard-event layout, UTF-16 surrogate encoding, target-selection identity and replacement fallback decisions. Windows UI Automation, real clipboard behavior and the actual GGUF still require end-to-end testing on Windows.


## Real-model evaluation

A fixed Spanish spelling benchmark is included in `evaluation/spanish_spelling.json`. It contains typo corrections, already-correct text, punctuation, formatting, protected content and ambiguous examples. Run it against the configured GGUF model:

```powershell
python scripts/evaluate_corrections.py --model "C:\ruta\al\modelo.gguf"
```

The runner writes per-case input, expected output, actual output, exact-match status, errors and timing to `evaluation/last_run.json`. Review the differences rather than treating the aggregate exact-match percentage as a complete measure of linguistic quality. Do not commit evaluation output containing private text; use only the fixed benchmark dataset.
