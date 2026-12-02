# Stemal — Project State

Updated: 2026-12-02

## Goal
Deliver a usable Windows executable as early as possible while meeting the approved Stemal 1.0 scope.

## Current baseline
- Repository: `IvanMB07/Stemal`
- Working branch: `develop`
- Requirements: `docs/requirements/v1.0.md`
- Source analysis: `docs/analysis/stet-1.5.0-reuse-map.md`

## Implemented first vertical slice
- Python package and Windows tray entry point.
- Global `Ctrl+Alt+A` registration through Win32 `RegisterHotKey`.
- GGUF model path setting and lazy local inference through `llama-cpp-python`.
- Strict Spanish spelling-only system prompt.
- Selection capture through UI Automation.
- Replacement through Unicode `SendInput`, after rechecking the focused window and selected text.
- No clipboard API, clipboard fallback, text history or persistent text logs in the new Stemal code.
- Minimal tray menu, settings dialog and per-user Windows startup registry entry.
- Pytest checks and a Windows GitHub Actions packaging workflow.

## Known gaps / not yet verified
- The implementation is a new slim Stemal slice; it does not yet embed Stet's full correction pipeline. In particular, Stet's English-only deterministic typo dictionary was intentionally not copied.
- The hotkey is currently fixed to `Ctrl+Alt+A`; the settings field is informational, not editable.
- UI Automation support differs between applications and controls. Unsupported controls fail closed.
- The direct Unicode insertion path is implemented but has not yet been validated on real Windows applications. It must be tested for multiline text, Unicode, focus changes and rich-text editors.
- The selected Gemma GGUF and its chat template have not been tested with the inference wrapper.
- Windows dependency installation, PyInstaller packaging and the resulting executable have not yet been verified. GitHub Actions currently has no confirmed run result.
- No real Windows end-to-end test has been performed.

## Local verification performed
- Python bytecode compilation: passed.
- Pytest: 3 tests passed in the model-side environment.
- These checks do not validate Windows APIs, UI Automation, model inference or packaging.

## Next validation priorities
1. Run the Windows workflow and resolve dependency or packaging failures.
2. Test selection capture and direct replacement in Notepad, Word, browsers and representative rich-text editors.
3. Test the actual Gemma GGUF and confirm strict spelling-only behavior in Spanish.
4. Add integration tests for multiline text, tabs, emoji/surrogate pairs, selection changes and focus loss.
5. Implement editable shortcut configuration only if it remains part of the approved settings scope.
