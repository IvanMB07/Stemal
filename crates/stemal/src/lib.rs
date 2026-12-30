//! Stemal residente: lógica propia del binario de Windows.
//!
//! Los módulos puros (`hotkey`, `config`, `diagnostics`, `flow`, `http`,
//! `sidecar_cfg`) compilan y se prueban en cualquier sistema; todo lo que toca
//! Win32 vive en `win`, solo para Windows.

pub mod clipboard_formats;
pub mod config;
pub mod debug_inferencer;
pub mod diagnostics;
pub mod flow;
pub mod hotkey;
pub mod http;
pub mod icon;
pub mod icon_data;
pub mod sidecar_cfg;
pub mod wstr;

#[cfg(windows)]
pub mod win;
