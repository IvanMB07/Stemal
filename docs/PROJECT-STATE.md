# Stemal — Project State

Updated: 2026-12-02

## Implemented
- Windows tray application, fixed Ctrl+Alt+A hotkey, GGUF path configuration and local llama.cpp adapter.
- UI Automation selection capture; direct Unicode SendInput insertion using UTF-16 code units.
- Guarded clipboard insertion fallback only when SendInput reports zero events sent; previous clipboard text is restored best-effort. No retry after partial insertion.
- Correction output guards for empty output, line/tab structure changes and large rewrites.
- Expanded pytest suite for prompt/output validation, model adapter, config persistence, Win32 INPUT layout, UTF-16 surrogate pairs and replacement fallback decision paths.
- Windows Actions workflow runs tests with pytest-cov and packages a PyInstaller artifact.

## Not yet verified
- The latest push has not produced a visible GitHub Actions run in the available run listing.
- Windows UI Automation/COM behavior and real target-app support are not tested here.
- Actual clipboard restoration and paste behavior are not tested on Windows.
- The exact Gemma GGUF chat template and Spanish correction quality are not verified.
- PyInstaller executable startup, model loading and startup registry behavior are not verified.
- Current coverage report has not been generated; test count is not a coverage percentage.

## Known limitations
- UI Automation support depends on the target application.
- Clipboard fallback preserves/restores plain text only; other clipboard formats cannot be guaranteed to survive.
- A partial SendInput result intentionally aborts without fallback to avoid duplicate insertion.
- The correction output guard is heuristic, not a semantic proof that the model preserved meaning.
