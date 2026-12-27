//! Tests dorados y de propiedad añadidos tras la revisión de Claude (F3):
//! identidad, oráculo de la evaluación de 102 casos y casos límite de
//! mask/split/validate (NFD, correo con punto final, `https://` solo,
//! bloque de código sin cerrar).
use stemal_core::{
    correct, mask_protected, max_tokens_for, normalize_nfc, split_chunks, validate_correction,
    Inferencer, InferencerError,
};

/// Modelo identidad: devuelve el contenido entre delimitadores tal cual.
struct Echo;
impl Inferencer for Echo {
    fn complete(&self, _s: &str, u: &str, _m: usize) -> Result<String, InferencerError> {
        Ok(u["CONTENT_BEGIN\n".len()..u.len() - "\nCONTENT_END".len()].to_string())
    }
}

#[test]
fn identity_property() {
    // correct(x) == x si el modelo devuelve lo que recibe (x en NFC).
    for text in [
        "Hola mundo.",
        "Visita https://example.com/a?b=1 o escribe a hola@example.com.",
        "Ruta C:\\Temp\\x.txt y `codigo = 1` en línea.",
        "```\nbloque estube\n```\nTexto después.",
        "Primera línea\r\nSegunda línea\r\n",
        "Con\u{a0}NBSP y\u{2003}espacio ancho.",
        "  espacios al principio y al final  ",
        "Lista:\n- uno\n- dos\n",
        "¿Qué tal? ¡Muy bien! Año 2026, niño, café.",
        "www.ejemplo.es/oferta?x=1, gracias",
        "\x1c\x1f",
        "https:// solo, sin nada detrás",
        "```\ncodigo sin cerrar",
    ] {
        assert_eq!(correct(text, &Echo).unwrap(), text, "identidad: {text:?}");
    }
}

#[test]
fn nfd_input_is_normalized_and_corrected_without_double_accent() {
    struct Fixed;
    impl Inferencer for Fixed {
        fn complete(&self, _s: &str, _u: &str, _m: usize) -> Result<String, InferencerError> {
            Ok("El café está frío".to_string())
        }
    }
    // cafe + U+0301 (NFD): ni doble acento (Python) ni silencio (Rust previo).
    assert_eq!(
        correct("El cafe\u{301} esta frio", &Fixed).unwrap(),
        "El café está frío"
    );
    // Sin correcciones, NFD entra y NFC sale (documentado).
    assert_eq!(correct("El cafe\u{301}", &Echo).unwrap(), "El café");
    assert_eq!(normalize_nfc("nin\u{303}o y c\u{327}a"), "niño y ça");
    assert_eq!(normalize_nfc("ya en NFC: café"), "ya en NFC: café");
}

#[test]
fn golden_mask_split_validate() {
    // Correo con punto final: el punto queda fuera; en URL, dentro.
    let (masked, values) = mask_protected("correo hola@example.com. Fin");
    assert_eq!(values, vec!["hola@example.com"]);
    assert_eq!(masked, "correo STEMALPROTECTEDTOKEN1END. Fin");
    let (_, values) = mask_protected("Visita https://example.com/a. Luego");
    assert_eq!(values, vec!["https://example.com/a."]);

    // Esquema sin nada detrás: no es protegido.
    let (masked, values) = mask_protected("https:// solo");
    assert!(values.is_empty());
    assert_eq!(masked, "https:// solo");
    let (_, values) = mask_protected("ftp:// y https://");
    assert!(values.is_empty());

    // Bloque de código sin cerrar: no se enmascara nada.
    let (masked, values) = mask_protected("```\ncodigo sin cerrar");
    assert!(values.is_empty());
    assert_eq!(masked, "```\ncodigo sin cerrar");
    assert_eq!(
        split_chunks("```\ncodigo sin cerrar", 3),
        vec!["```\n", "codigo sin cerrar"]
    );

    // NFD en validate directo replica al Python (la normalización vive en
    // correct): la marca es token de puntuación y se conserva.
    assert_eq!(
        validate_correction("El cafe\u{301} esta frio", "El café está frío").unwrap(),
        "El café\u{301} está frío"
    );

    // \x1c-\x1f cuentan como espacio (strip de Python).
    assert_eq!(validate_correction("\x1cholaa\x1f", "hola").unwrap(), "\x1chola\x1f");
    assert!(validate_correction("hola", "\x1c\x1f").is_err());
}

#[test]
fn max_tokens_counts_characters_not_bytes() {
    assert_eq!(max_tokens_for(""), 96);
    assert_eq!(max_tokens_for(&"á".repeat(48)), 96);
    assert_eq!(max_tokens_for(&"á".repeat(100)), 200);
    assert_eq!(max_tokens_for(&"a".repeat(600)), 1024);
}

// ---------- Oráculo de la evaluación (102 casos) ----------

/// Parser mínimo para extraer id/input/expected del fixture JSON sin
/// añadir serde_json como dev-dependency.
fn json_string_field<'a>(object: &'a str, field: &str) -> String {
    let key = format!("\"{field}\"");
    let start = object.find(&key).unwrap_or_else(|| panic!("sin {field}"));
    let rest = &object[start + key.len()..];
    let rest = rest[rest.find('"').unwrap() + 1..].to_string();
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => break,
            '\\' => match chars.next().unwrap() {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    let code = u32::from_str_radix(&hex, 16).unwrap();
                    out.push(char::from_u32(code).unwrap());
                }
                other => out.push(other),
            },
            other => out.push(other),
        }
    }
    out
}

#[test]
fn evaluation_oracle_102_cases() {
    let fixture = include_str!("fixtures/spanish_spelling.json");
    // Objetos de primer nivel: el fixture no anida objetos en los valores.
    let objects: Vec<&str> = fixture
        .split("\n  {")
        .skip(1)
        .map(|chunk| chunk.split("\n  }").next().unwrap())
        .collect();
    assert_eq!(objects.len(), 102, "el fixture debe tener 102 casos");
    for object in objects {
        let id = json_string_field(object, "id");
        let input = json_string_field(object, "input");
        let expected = json_string_field(object, "expected");
        let result = validate_correction(&input, &expected).unwrap();
        if id == "typo_19" {
            // Rechazo por diseño: el guard no sustituye 1 palabra por 2
            // ("Haver" -> "A ver"); expected inalcanzable, igual que Python.
            assert_eq!(result, input, "{id}");
        } else {
            assert_eq!(result, expected, "{id}: {input:?}");
        }
    }
}
