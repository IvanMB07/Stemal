//! Cadenas UTF-16 para la API de Windows (puro: se prueba en cualquier sistema).

/// UTF-16 terminado en NUL.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// UTF-16 hasta el primer NUL (o el final), con sustitución de inválidos.
pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// Copia `s` en un búfer fijo (para `szTip`, `szInfo`...), truncando y
/// dejando siempre un NUL final.
pub fn copy_to_fixed<const N: usize>(s: &str, out: &mut [u16; N]) {
    let mut i = 0;
    for unit in s.encode_utf16() {
        if i >= N - 1 {
            break;
        }
        out[i] = unit;
        i += 1;
    }
    // No cortar un par sustituto por la mitad.
    if i > 0 && (0xD800..0xDC00).contains(&out[i - 1]) {
        i -= 1;
    }
    out[i] = 0;
    for slot in out.iter_mut().skip(i + 1) {
        *slot = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_copy_truncates_and_terminates() {
        let mut buf = [0xFFFFu16; 8];
        copy_to_fixed("abcdefghijkl", &mut buf);
        assert_eq!(from_wide(&buf), "abcdefg");
        assert_eq!(buf[7], 0);
        let mut buf = [0xFFFFu16; 4];
        copy_to_fixed("ab😀", &mut buf); // 😀 = par sustituto; solo cabe media unidad
        assert_eq!(from_wide(&buf), "ab");
    }
}
