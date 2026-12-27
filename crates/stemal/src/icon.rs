//! Icono propio de Stemal, embebido en el ejecutable.
//!
//! El `.ico` (fuente: `assets/stemal.svg`, estética carbón/naranja de
//! JustNotes) se incluye con `include_bytes!` y aquí solo se elige la entrada
//! del tamaño pedido; crear el `HICON` es cosa de `win::app`. Así el residente
//! no depende de ningún fichero externo ni de recursos `.rc`.

use crate::icon_data::ICO_BYTES;

/// Entrada del `.ico` más cercana a `size` píxeles (en empate, la mayor, para
/// que Windows reduzca en vez de ampliar). Devuelve los bytes de la imagen
/// (PNG) listos para `CreateIconFromResourceEx`, o `None` si el `.ico` no es
/// válido.
pub fn ico_entry(size: u32) -> Option<&'static [u8]> {
    let bytes = ICO_BYTES;
    if bytes.len() < 6 {
        return None;
    }
    let reserved = u16::from_le_bytes([bytes[0], bytes[1]]);
    let kind = u16::from_le_bytes([bytes[2], bytes[3]]);
    let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
    if reserved != 0 || kind != 1 || count == 0 || bytes.len() < 6 + count * 16 {
        return None;
    }
    let mut best: Option<(u32, usize, usize)> = None; // (ancho, offset, len)
    for i in 0..count {
        let e = &bytes[6 + i * 16..6 + (i + 1) * 16];
        let width = if e[0] == 0 { 256 } else { e[0] as u32 };
        let len = u32::from_le_bytes([e[8], e[9], e[10], e[11]]) as usize;
        let offset = u32::from_le_bytes([e[12], e[13], e[14], e[15]]) as usize;
        if offset.checked_add(len).is_none_or(|end| end > bytes.len()) {
            return None;
        }
        let better = match best {
            None => true,
            Some((best_width, _, _)) => {
                let dist = width.abs_diff(size);
                let best_dist = best_width.abs_diff(size);
                dist < best_dist || (dist == best_dist && width > best_width)
            }
        };
        if better {
            best = Some((width, offset, len));
        }
    }
    let (_, offset, len) = best?;
    Some(&bytes[offset..offset + len])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_ico_has_all_sizes_as_png() {
        for size in [16, 20, 24, 28, 32, 40, 48, 50, 56, 60, 64, 70, 80, 96, 128] {
            let entry = ico_entry(size).expect("entrada");
            assert_eq!(&entry[..4], b"\x89PNG", "tamaño {size}");
        }
    }

    #[test]
    fn ico_entry_picks_closest_size() {
        // 30 px está entre 28 y 32: en empate elige la mayor.
        assert_eq!(ico_entry(30), ico_entry(32));
        // Por encima del máximo, la mayor.
        assert_eq!(ico_entry(512), ico_entry(128));
        // Por debajo del mínimo, la menor.
        assert_eq!(ico_entry(8), ico_entry(16));
    }
}
