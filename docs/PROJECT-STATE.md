# Emenda — Project State

Updated: 2026-12-03

Emenda is the approved product name. The current codebase still contains legacy Stemal identifiers; this document distinguishes the product identity from the implementation state.

## Implemented in develop
- Windows tray application, configurable global hotkey, GGUF path configuration and lazy local llama.cpp model loading.
- UI Automation selection capture; stable native window handle retained across COM apartment teardown; direct Unicode SendInput insertion using UTF-16 code units.
- Guarded clipboard insertion fallback only when SendInput reports zero events sent; previous plain-text clipboard content is restored best-effort. No retry after partial insertion.
- Stet-inspired correction flow: protected inline content (URLs, emails, paths and code), sentence-oriented chunking, Spanish-only prompt, output-structure checks and conservative rewrite rejection.
- The Stet English typo dictionary is intentionally not reused for Spanish.
- Pytest coverage includes configuration, correction validation, model adapter, protected content, chunking, Win32 INPUT layout and fallback decision paths.
- Windows Actions workflow is configured to run pytest-cov and package a PyInstaller artifact when GitHub Actions executes it.

## Not yet verified
- No successful Windows Actions run/build artifact has been confirmed from the available GitHub Actions results.
- Windows UI Automation/COM behavior and real target-app support are not tested here.
- Actual clipboard restoration and paste behavior are not tested on Windows.
- The exact Gemma GGUF chat template and Spanish correction quality are not verified.
- PyInstaller executable startup, model loading and startup registry behavior are not verified.
- No trustworthy coverage percentage has been generated.

## Known limitations
- UI Automation support depends on the target application and the selected control's exposed TextPattern.
- Clipboard fallback preserves/restores plain text only; other clipboard formats cannot be guaranteed to survive.
- A partial SendInput result intentionally aborts without fallback to avoid duplicate insertion.
- The output similarity/structure checks are heuristics, not semantic proof of preserved meaning.
- The shortcut is configurable in the current implementation.

## Brand migration status
- Approved product name: Emenda.
- Legacy implementation identifiers remain: Python package/import namespace `stemal`, runner `run_stemal.py`, settings/log directory `%APPDATA%\\Stemal` / `%LOCALAPPDATA%\\Stemal`, startup registry value, tray strings, PyInstaller artifact and SVG asset filename.
- These identifiers should be migrated in a coordinated change with backward-compatible settings/log handling and updated tests. The artwork itself is intentionally not redesigned as part of this naming/documentation change.
