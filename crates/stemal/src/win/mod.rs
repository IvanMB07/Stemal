//! Todo lo que toca Win32. Solo se compila en Windows.

pub mod app;
pub mod clipboard;
pub mod desktop;
pub mod dialog;
pub mod registry;
pub mod sidecar;
pub mod util;
pub mod worker;

pub use app::run;
