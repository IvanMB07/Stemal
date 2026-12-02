# Stemal

Minimal, privacy-focused local spelling correction for Windows, derived from Stet.

## Product goal

Stemal provides one silent spelling-correction workflow:

1. Select text in a supported Windows application.
2. Press `Ctrl + Alt + A`.
3. Stemal corrects spelling locally in Spanish.
4. The corrected text replaces the selection without a success notification.

The application should remain discreet and avoid collecting the text it processes.

## Scope of version 1.0

- Windows only.
- One global shortcut: `Ctrl + Alt + A`.
- One correction mode: strict spelling-only correction.
- Spanish only.
- Preserve paragraphs, line breaks, lists and text structure.
- Local GGUF model selected by file path in basic settings.
- Initial intended model: `Gemma 4 E2B IT UD Q4_K_XL`.
- No clipboard fallback.
- No success notifications, chat, alternate modes, profiles, templates, history, undo, accounts, telemetry or persistent logs.
- Discreet, specific error notifications.
- Minimal system-tray interface.
- Basic settings: shortcut, GGUF model path and start with Windows.
- Start with Windows enabled by default.

## Development principles

- Reuse the original Stet implementation where technically appropriate.
- Verify dependencies before removing modules.
- Keep the original Stet source and its license notices traceable.
- Never commit model weights, secrets, generated binaries or user correction content.
- Verify behavior with automated tests and real Windows application tests.

## Project status

Requirements are captured in [docs/requirements/v1.0.md](docs/requirements/v1.0.md). Architecture and implementation decisions remain subject to inspection and approval.

## License

This project is derived from Stet. Its licensing and retained third-party notices must be reviewed before redistribution. See [NOTICE.md](NOTICE.md).
