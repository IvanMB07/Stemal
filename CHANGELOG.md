# Changelog

## Unreleased

- Clipboard preservation: image, files and rich text copied before a
  correction are restored as-is (global-memory formats, 128 MiB cap) instead
  of aborting the correction.
- Documentation updated to the Rust architecture.

## 2026-12-27 — Migración a Rust

- Native Win32 resident in Rust replaces the Python application; idle RAM drops from about 150 MB to 13.4 MB.
- Inference moved to a pinned `llama-server` Vulkan sidecar that shuts down after 10 idle minutes.
- Clipboard flow as the single capture/insertion path, with image/file clipboard protection.
- Own charcoal/orange icon in tray, notifications and executable.
- Python version removed from the repository and from the user's machine; preserved in Git history and in `stable/v1.0.0`.
- CI switched to Rust: tests on PR/push, release build only on manual dispatch.
