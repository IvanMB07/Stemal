// En Windows, incrusta el icono propio como recurso del ejecutable (para el
// Explorador, el Administrador de tareas y la cabecera de las
// notificaciones) compilando un `.rc` con el `rc.exe` del SDK, sin
// dependencias nuevas. El `.ico` se materializa desde los bytes de
// `src/icon_data.rs`, así no hay un binario suelto que mantener. Si algo
// falla, el exe se construye igual y solo se vería el icono genérico fuera
// de la bandeja.

include!("src/icon_data.rs");

fn main() {
    println!("cargo:rerun-if-changed=src/icon_data.rs");
    println!("cargo:rerun-if-changed=build.rs");
    // El script corre en el host; lo que importa es el destino.
    let target = std::env::var("TARGET").unwrap_or_default();
    if !target.contains("windows") {
        return;
    }
    if let Err(e) = embed_icon() {
        println!("cargo:warning=no se pudo incrustar el icono: {e}");
    }
}

fn embed_icon() -> Result<(), String> {
    let out_dir = std::env::var("OUT_DIR").map_err(|e| e.to_string())?;
    let out = std::path::Path::new(&out_dir);
    std::fs::write(out.join("stemal.ico"), ICO_BYTES).map_err(|e| e.to_string())?;
    std::fs::write(out.join("stemal.rc"), "1 ICON \"stemal.ico\"\n")
        .map_err(|e| e.to_string())?;
    let rc = find_rc_exe().ok_or("no se encontró rc.exe del Windows SDK")?;
    let status = std::process::Command::new(&rc)
        .arg("/nologo")
        .arg(format!("/fo{}", out.join("stemal.res").display()))
        .arg(out.join("stemal.rc"))
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("rc.exe salió con {status}"));
    }
    println!(
        "cargo:rustc-link-arg-bins={}",
        out.join("stemal.res").display()
    );
    Ok(())
}

fn find_rc_exe() -> Option<std::path::PathBuf> {
    if let Ok(path) = std::env::var("RC") {
        return Some(path.into());
    }
    let kits = std::path::Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut candidates: Vec<std::path::PathBuf> = std::fs::read_dir(kits)
        .ok()?
        .flatten()
        .map(|e| e.path().join(r"x64\rc.exe"))
        .filter(|p| p.exists())
        .collect();
    candidates.sort();
    candidates.pop()
}
