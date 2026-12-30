//! Clasificación pura de los formatos del portapapeles de Windows.
//!
//! Stemal conserva el contenido anterior copiando los formatos respaldados
//! por memoria global (`HGLOBAL`) y restaurándolos tal cual. Este módulo
//! decide, sin tocar Win32, qué formatos se copian, cuáles se omiten por ser
//! sintetizados por Windows o auxiliares sin memoria global, y cuándo el
//! contenido no se puede conservar sin riesgo.

pub const CF_TEXT: u32 = 1;
pub const CF_BITMAP: u32 = 2;
pub const CF_METAFILEPICT: u32 = 3;
pub const CF_SYLK: u32 = 4;
pub const CF_DIF: u32 = 5;
pub const CF_TIFF: u32 = 6;
pub const CF_OEMTEXT: u32 = 7;
pub const CF_DIB: u32 = 8;
pub const CF_PALETTE: u32 = 9;
pub const CF_PENDATA: u32 = 10;
pub const CF_RIFF: u32 = 11;
pub const CF_WAVE: u32 = 12;
pub const CF_UNICODETEXT: u32 = 13;
pub const CF_ENHMETAFILE: u32 = 14;
pub const CF_HDROP: u32 = 15;
pub const CF_LOCALE: u32 = 16;
pub const CF_DIBV5: u32 = 17;

/// Primer identificador de formato registrado (`RegisterClipboardFormatW`).
const CF_REGISTERED_FIRST: u32 = 0xC000;

/// Formato presente en el portapapeles. `name` solo existe para los
/// registrados; los estándar se identifican por su constante.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormatInfo {
    pub id: u32,
    pub name: Option<String>,
}

/// Formato que hay que copiar como bytes de memoria global.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlannedFormat {
    pub id: u32,
    /// Si no se puede leer, el contenido deja de ser conservable. Los no
    /// esenciales (formatos registrados desconocidos) se omiten si su
    /// lectura falla: son auxiliares de la aplicación de origen.
    pub essential: bool,
    /// Es contenido principal (texto, imagen, archivos...), no un auxiliar
    /// como el locale, el efecto de arrastre o las exclusiones de historial.
    pub primary: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreservationPlan {
    pub copy: Vec<PlannedFormat>,
    /// El contenido no se puede conservar sin riesgo: no se empieza el flujo.
    pub abort: bool,
}

/// Formatos registrados que son contenido principal por sí mismos.
const PRIMARY_NAMES: &[&str] = &[
    "html format",
    "rich text format",
    "png",
    "image/png",
    "jpeg",
    "jpg",
    "image/jpeg",
    "gif",
    "image/gif",
    "webp",
    "image/webp",
    "bmp",
    "image/bmp",
    "tiff",
    "image/tiff",
    "csv",
    "comma-separated value",
    "text/html",
    "text/plain",
    "text/uri-list",
    "filename",
    "filenamew",
    "shell idlist array",
];

/// Formatos registrados auxiliares que deben conservarse si están: el efecto
/// de arrastre distingue copiar de cortar, y las exclusiones mantienen el
/// contenido fuera del historial Win+V y de la nube.
const ESSENTIAL_AUXILIARY_NAMES: &[&str] = &[
    "preferred dropeffect",
    "dropeffect",
    "excludeclipboardcontentfrommonitorprocessing",
    "canincludeinclipboardhistory",
    "canuploadtocloudclipboard",
];

/// Formatos OLE cuyo manejador no es memoria global (flujos, almacenamientos
/// o punteros a objetos): nunca se copian como bytes. Son auxiliares del
/// contenido principal (texto, RTF, HTML, imagen) que sí se conserva.
const OLE_POINTER_NAMES: &[&str] = &[
    "dataobject",
    "embed source",
    "embedded object",
    "link source",
    "ole private data",
    "objectlink",
    "ownerlink",
    "native",
];

fn normalized_name(format: &FormatInfo) -> Option<String> {
    format.name.as_ref().map(|n| n.trim().to_lowercase())
}

/// Decide qué copiar de los formatos presentes.
///
/// - Los formatos sintetizados por Windows (texto ANSI/OEM desde Unicode,
///   `CF_BITMAP`/`CF_PALETTE` desde el DIB, `CF_DIB` desde `CF_DIBV5`) se
///   omiten: al restaurar la fuente, Windows los regenera.
/// - Los formatos sin memoria global (metaficheros, privados, objetos GDI,
///   de visualización) se omiten como auxiliares; si no queda contenido
///   principal conservable, se aborta.
/// - Los archivos virtuales (`FileContents`/`FileGroupDescriptor` sin
///   `CF_HDROP`) se abortan: su contenido es un flujo `IStream`, no bytes
///   copiables, y restaurar solo el descriptor dejaría un pegado roto.
pub fn plan(formats: &[FormatInfo]) -> PreservationPlan {
    let has = |id: u32| formats.iter().any(|f| f.id == id);
    let names: Vec<Option<String>> = formats.iter().map(normalized_name).collect();
    let has_name = |name: &str| names.iter().any(|n| n.as_deref() == Some(name));

    let virtual_files = (has_name("filecontents")
        || has_name("filegroupdescriptor")
        || has_name("filegroupdescriptorw"))
        && !has(CF_HDROP);
    // Un bitmap sin DIB no debería ocurrir (Windows sintetiza el DIB), pero
    // si ocurre, conservar solo el texto perdería la imagen en silencio.
    let orphan_bitmap = has(CF_BITMAP) && !has(CF_DIB) && !has(CF_DIBV5) && !has(CF_TIFF);

    let mut copy = Vec::new();
    let mut push = |id: u32, essential: bool, primary: bool| {
        copy.push(PlannedFormat {
            id,
            essential,
            primary,
        });
    };

    for (format, name) in formats.iter().zip(&names) {
        match format.id {
            CF_UNICODETEXT => push(format.id, true, true),
            CF_TEXT => {
                if !has(CF_UNICODETEXT) {
                    push(format.id, true, true);
                }
            }
            CF_OEMTEXT => {
                if !has(CF_UNICODETEXT) && !has(CF_TEXT) {
                    push(format.id, true, true);
                }
            }
            CF_LOCALE => push(format.id, true, false),
            CF_DIBV5 => push(format.id, true, true),
            CF_DIB => {
                if !has(CF_DIBV5) {
                    push(format.id, true, true);
                }
            }
            CF_TIFF | CF_HDROP => push(format.id, true, true),
            CF_SYLK | CF_DIF | CF_PENDATA | CF_RIFF | CF_WAVE => push(format.id, false, true),
            // Sin memoria global o sintetizados: auxiliares que se omiten.
            CF_BITMAP | CF_METAFILEPICT | CF_PALETTE | CF_ENHMETAFILE => {}
            id if id >= CF_REGISTERED_FIRST => {
                let name = name.as_deref().unwrap_or("");
                if PRIMARY_NAMES.contains(&name) {
                    push(id, true, true);
                } else if ESSENTIAL_AUXILIARY_NAMES.contains(&name) {
                    push(id, true, false);
                } else if OLE_POINTER_NAMES.contains(&name) {
                    // Manejador OLE, no bytes: se omite como auxiliar.
                } else if name == "filecontents"
                    || name == "filegroupdescriptor"
                    || name == "filegroupdescriptorw"
                {
                    // Con CF_HDROP los archivos ya van en el HDROP; sin él
                    // se aborta arriba. Nunca se copia el descriptor suelto.
                } else {
                    // Registrado desconocido: se intenta copiar como bytes
                    // de memoria global y se omite si no lo es.
                    push(id, false, false);
                }
            }
            // Privados, objetos GDI, de visualización y desconocidos sin
            // memoria global garantizada: auxiliares que se omiten.
            _ => {}
        }
    }

    let has_primary = copy.iter().any(|f| f.primary);
    PreservationPlan {
        abort: virtual_files || orphan_bitmap || !has_primary,
        copy,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn std(id: u32) -> FormatInfo {
        FormatInfo { id, name: None }
    }
    fn reg(id: u32, name: &str) -> FormatInfo {
        FormatInfo {
            id,
            name: Some(name.into()),
        }
    }
    fn copied(plan: &PreservationPlan) -> Vec<u32> {
        plan.copy.iter().map(|f| f.id).collect()
    }

    #[test]
    fn screenshot_keeps_dibv5_and_skips_synthesized() {
        // Captura de pantalla típica: DIB/DIBV5/bitmap/paleta sintetizados.
        let p = plan(&[std(CF_DIB), std(CF_DIBV5), std(CF_BITMAP), std(CF_PALETTE)]);
        assert!(!p.abort);
        assert_eq!(copied(&p), [CF_DIBV5]);
    }

    #[test]
    fn browser_image_keeps_png_html_and_dib() {
        let p = plan(&[
            std(CF_DIB),
            std(CF_BITMAP),
            reg(0xC001, "PNG"),
            reg(0xC002, "HTML Format"),
            reg(0xC003, "Chromium internal source URL"),
        ]);
        assert!(!p.abort);
        assert_eq!(copied(&p), [CF_DIB, 0xC001, 0xC002, 0xC003]);
        assert!(p.copy[..3].iter().all(|f| f.essential));
        assert!(!p.copy[3].essential, "el desconocido es prescindible");
    }

    #[test]
    fn explorer_files_keep_hdrop_and_drop_effect() {
        // Cortar en el Explorador: HDROP + Preferred DropEffect (cortar).
        let p = plan(&[
            std(CF_HDROP),
            reg(0xC010, "Preferred DropEffect"),
            reg(0xC011, "Shell IDList Array"),
            reg(0xC012, "FileNameW"),
        ]);
        assert!(!p.abort);
        assert_eq!(copied(&p), [CF_HDROP, 0xC010, 0xC011, 0xC012]);
    }

    #[test]
    fn rich_text_keeps_text_rtf_html_and_skips_metafile() {
        let p = plan(&[
            std(CF_UNICODETEXT),
            std(CF_TEXT),
            std(CF_OEMTEXT),
            std(CF_LOCALE),
            std(CF_ENHMETAFILE),
            std(CF_METAFILEPICT),
            reg(0xC020, "Rich Text Format"),
            reg(0xC021, "HTML Format"),
        ]);
        assert!(!p.abort);
        assert_eq!(
            copied(&p),
            [CF_UNICODETEXT, CF_LOCALE, 0xC020, 0xC021],
            "ANSI/OEM y metaficheros se regeneran o son auxiliares"
        );
    }

    #[test]
    fn ansi_only_text_is_kept_with_its_locale() {
        let p = plan(&[
            std(CF_TEXT),
            std(CF_OEMTEXT),
            std(CF_UNICODETEXT),
            std(CF_LOCALE),
        ]);
        assert_eq!(copied(&p), [CF_UNICODETEXT, CF_LOCALE]);
        let p = plan(&[std(CF_TEXT), std(CF_LOCALE)]);
        assert!(!p.abort);
        assert_eq!(copied(&p), [CF_TEXT, CF_LOCALE]);
    }

    #[test]
    fn virtual_files_without_hdrop_abort() {
        let p = plan(&[
            reg(0xC030, "FileGroupDescriptorW"),
            reg(0xC031, "FileContents"),
        ]);
        assert!(p.abort, "el contenido es un IStream, no bytes");
        // Con HDROP, los archivos reales ya van ahí y el descriptor sobra.
        let p = plan(&[
            std(CF_HDROP),
            reg(0xC030, "FileGroupDescriptorW"),
            reg(0xC031, "FileContents"),
        ]);
        assert!(!p.abort);
        assert_eq!(copied(&p), [CF_HDROP]);
    }

    #[test]
    fn private_or_metafile_only_content_aborts() {
        assert!(plan(&[std(0x0200), std(0x0081)]).abort);
        assert!(plan(&[std(CF_ENHMETAFILE), std(CF_METAFILEPICT)]).abort);
        assert!(plan(&[reg(0xC040, "DataObject")]).abort);
        assert!(plan(&[]).abort);
    }

    #[test]
    fn bitmap_without_dib_aborts_instead_of_losing_the_image() {
        assert!(plan(&[std(CF_BITMAP), std(CF_UNICODETEXT)]).abort);
    }

    #[test]
    fn ole_pointer_formats_are_never_copied_as_bytes() {
        let p = plan(&[
            std(CF_UNICODETEXT),
            reg(0xC060, "Embed Source"),
            reg(0xC061, "Object Descriptor"),
            reg(0xC062, "Rich Text Format"),
        ]);
        assert!(!p.abort);
        assert_eq!(copied(&p), [CF_UNICODETEXT, 0xC061, 0xC062]);
    }

    #[test]
    fn exclusion_formats_are_essential_auxiliaries() {
        let p = plan(&[
            std(CF_UNICODETEXT),
            reg(0xC050, "CanIncludeInClipboardHistory"),
            reg(0xC051, "CanUploadToCloudClipboard"),
        ]);
        assert!(!p.abort);
        assert!(p.copy[1].essential && !p.copy[1].primary);
        assert!(p.copy[2].essential && !p.copy[2].primary);
    }
}
