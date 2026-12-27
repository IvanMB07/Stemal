//! Log de diagnóstico local con rotación manual. Port de `stemal/diagnostics.py`.
//! Solo metadatos de etapas y errores: **nunca** texto seleccionado ni corregido.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_BYTES: u64 = 512 * 1024;
const MAX_DETAIL_CHARS: usize = 1200;
static LOCK: Mutex<()> = Mutex::new(());

/// `%LOCALAPPDATA%\Stemal\diagnostics.log` (como el Python).
pub fn diagnostic_path() -> PathBuf {
    if let Some(custom) = std::env::var_os("STEMAL_LOG_PATH") {
        return PathBuf::from(custom);
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            home.join("AppData").join("Local")
        });
    base.join("Stemal").join("diagnostics.log")
}

/// Días desde 1970-01-01 → (año, mes, día), calendario gregoriano.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Marca de tiempo ISO 8601 en UTC con segundos, como el `isoformat` del
/// Python pero siempre con desplazamiento `+00:00`.
pub fn timestamp(now: SystemTime) -> String {
    let secs = now
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    let rem = secs.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}+00:00",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

pub fn format_line(now: SystemTime, stage: &str, detail: Option<&str>) -> String {
    let mut line = format!("{} | {}", timestamp(now), stage);
    if let Some(detail) = detail.filter(|d| !d.is_empty()) {
        let clean: String = detail
            .replace('\n', " ")
            .chars()
            .take(MAX_DETAIL_CHARS)
            .collect();
        line.push_str(" | ");
        line.push_str(&clean);
    }
    line
}

fn rotate_if_needed(path: &Path) {
    let too_big = fs::metadata(path)
        .map(|m| m.len() > MAX_BYTES)
        .unwrap_or(false);
    if !too_big {
        return;
    }
    let mut backup = path.as_os_str().to_owned();
    backup.push(".old");
    let backup = PathBuf::from(backup);
    let _ = fs::remove_file(&backup);
    if fs::rename(path, &backup).is_err() {
        // Como el Python: si no se puede rotar, vaciar el log.
        let _ = fs::write(path, "");
    }
}

pub fn log_event_to(path: &Path, stage: &str, detail: Option<&str>) {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(parent) = path.parent() {
        if fs::create_dir_all(parent).is_err() {
            return;
        }
    }
    rotate_if_needed(path);
    let line = format_line(SystemTime::now(), stage, detail);
    // El diagnóstico nunca debe impedir que la aplicación funcione.
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{line}");
    }
}

/// Los llamadores deben pasar solo metadatos (etapa, códigos de error,
/// contadores), nunca texto del usuario.
pub fn log_event(stage: &str, detail: Option<&str>) {
    log_event_to(&diagnostic_path(), stage, detail);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn timestamp_known_values() {
        assert_eq!(timestamp(UNIX_EPOCH), "1970-01-01T00:00:00+00:00");
        // 2026-12-26T09:41:07Z
        let t = UNIX_EPOCH + Duration::from_secs(1_798_278_067);
        assert_eq!(timestamp(t), "2026-12-26T09:41:07+00:00");
        // Bisiesto: 2024-02-29T23:59:59Z
        let t = UNIX_EPOCH + Duration::from_secs(1_709_251_199);
        assert_eq!(timestamp(t), "2024-02-29T23:59:59+00:00");
    }

    #[test]
    fn line_format_and_detail_limits() {
        let line = format_line(UNIX_EPOCH, "CAPTURE_OK", Some("a\nb"));
        assert_eq!(line, "1970-01-01T00:00:00+00:00 | CAPTURE_OK | a b");
        assert_eq!(
            format_line(UNIX_EPOCH, "X", None),
            "1970-01-01T00:00:00+00:00 | X"
        );
        let long = "ñ".repeat(3000);
        let line = format_line(UNIX_EPOCH, "X", Some(&long));
        assert_eq!(line.chars().filter(|c| *c == 'ñ').count(), 1200);
    }

    #[test]
    fn rotates_when_over_limit() {
        let dir = std::env::temp_dir().join(format!("stemal-diag-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("diagnostics.log");
        fs::write(&path, vec![b'x'; (MAX_BYTES + 10) as usize]).unwrap();
        log_event_to(&path, "NEW", None);
        let old = dir.join("diagnostics.log.old");
        assert!(old.exists());
        let fresh = fs::read_to_string(&path).unwrap();
        assert!(fresh.contains("| NEW") && fresh.lines().count() == 1);
    }
}
