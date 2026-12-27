#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    std::process::exit(stemal::win::run());
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Stemal residente solo funciona en Windows.");
    std::process::exit(1);
}
