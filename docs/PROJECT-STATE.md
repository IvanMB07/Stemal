# Stemal — Project State

Updated: 2026-12-02

## Goal
Deliver a usable Windows executable as early as possible while meeting the approved Stemal 1.0 scope.

## Current baseline
- Repository: `IvanMB07/Stemal`
- Default branch: `main`
- Working branch: `develop`
- Requirements: `docs/requirements/v1.0.md`
- Preliminary architecture: `docs/architecture/architecture-notes.md`
- Source analysis: `docs/analysis/stet-1.5.0-reuse-map.md`
- MVP tracking issue: https://github.com/IvanMB07/Stemal/issues/1

## Approved product decisions
- Windows only.
- Global hotkey Ctrl+Alt+A.
- Silent strict Spelling Only correction in Spanish.
- Preserve text structure.
- GGUF path configurable in basic settings; initial intended model Gemma 4 E2B IT UD Q4_K_XL.
- No clipboard fallback.
- No success notifications; specific discreet error notifications only.
- No history, undo, chat, alternate modes, profiles, templates, accounts, telemetry or persistent logs.
- Minimal tray UI; settings limited to shortcut, GGUF path and startup.
- Start with Windows enabled by default.

## Evidence-based technical findings
- Stet source archive is available in the conversation runtime at the time of this work; it has not yet been imported into Stemal.
- The original `spelling_only` profile and `correct_text_patch()` are candidates for reuse.
- The original deterministic typo dictionary is explicitly English-oriented and must not be used unchanged for Spanish.
- Direct UI Automation selection capture exists in `stet/core/clipboard.py`.
- The current silent flow in `stet/core/app.py` includes clipboard fallback, OSD and history side effects; it cannot be reused unchanged.
- Text insertion without clipboard remains the highest-risk unresolved technical point.
- The GGUF is not included in the source ZIP. The user's installed model path and existing llama.cpp backend path are not yet verified.

## Status
- Requirements: APPROVED by user.
- Initial architecture notes: PROPOSED; technical design not yet approved.
- Source code import: NOT_STARTED.
- Implementation: NOT_STARTED.
- Automated tests: NOT_RUN.
- Windows executable: NOT_BUILT.
- Real application compatibility: NOT_TESTED.

## Next actions
1. Establish a traceable copy of the exact Stet source version and license notices in the working branch.
2. Inspect native daemon IPC and the exact capture/replacement contracts.
3. Verify model/backend reuse strategy.
4. Implement a vertical slice for direct capture → local correction → direct replacement.
5. Build on Windows CI and test against real applications.
