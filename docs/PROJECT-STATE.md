# Stemal — Project State

Updated: 2026-12-02

## Current implementation
- Windows tray app, Ctrl+Alt+A, GGUF selection, local llama.cpp inference.
- UI Automation selection capture; direct Unicode SendInput replacement.
- Controlled clipboard paste fallback only when SendInput reports zero events sent. Clipboard text is restored best-effort. Partial SendInput failure does not retry.
- Output guard rejects empty responses, changed newline/tab counts and large rewrites.
- Pytest suite covers correction guards, settings persistence, keyboard INPUT layout and UTF-16 surrogate-pair encoding.
- Windows CI installs dependencies, runs pytest-cov and packages with PyInstaller.

## Verification status
- Unit tests are authored but this commit has not yet been executed in a Windows runner.
- Real UI Automation, focus/selection race handling, clipboard restoration, Gemma GGUF chat-template compatibility and PyInstaller runtime remain NOT TESTED.
- Output structure checks are heuristic; they do not prove semantic preservation.
- No Windows end-to-end compatibility claim is made.

## Risks / next validation
1. Run Windows CI and inspect build logs/artifact.
2. Exercise Notepad, Word, browsers and rich-text editors, including Unicode, emoji, multiline and focus changes.
3. Test fallback while preserving the previous clipboard text and verify no fallback occurs after partial insertion.
4. Test the exact Gemma GGUF model and evaluate correction quality on Spanish examples.
5. Improve startup command for frozen builds and application lifecycle handling if Windows tests expose issues.
