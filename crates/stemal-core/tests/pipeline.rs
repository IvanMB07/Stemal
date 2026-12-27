//! Tests portados de tests/test_correction.py, test_correction_pipeline.py,
//! test_correction_prompt.py y test_model_adapter.py (lógica pura).
use std::sync::Mutex;

use stemal_core::{
    correct, mask_protected, restore_protected, split_chunks, tokenize_words,
    validate_correction, Inferencer, InferencerError, SYSTEM_PROMPT,
};

// ---------- Inferencer falso (equivalente a FakeModel) ----------

struct FakeInferencer {
    outputs: Mutex<Vec<Result<String, InferencerError>>>,
    calls: Mutex<Vec<(String, String, usize)>>,
}

impl FakeInferencer {
    fn new(outputs: Vec<Result<String, InferencerError>>) -> Self {
        Self {
            outputs: Mutex::new(outputs),
            calls: Mutex::new(Vec::new()),
        }
    }
    fn ok(texts: &[&str]) -> Self {
        Self::new(texts.iter().map(|t| Ok(t.to_string())).collect())
    }
}

impl Inferencer for FakeInferencer {
    fn complete(
        &self,
        system: &str,
        user: &str,
        max_tokens: usize,
    ) -> Result<String, InferencerError> {
        self.calls
            .lock()
            .unwrap()
            .push((system.to_string(), user.to_string(), max_tokens));
        let mut outputs = self.outputs.lock().unwrap();
        if outputs.is_empty() {
            return Err(InferencerError::Unavailable);
        }
        outputs.remove(0)
    }
}

// ---------- Prompt ----------

#[test]
fn prompt_is_spanish_and_spelling_only() {
    assert!(SYSTEM_PROMPT.contains("ortográficos"));
    assert!(SYSTEM_PROMPT.contains("español"));
    assert!(SYSTEM_PROMPT.contains("No reescribas"));
    assert!(SYSTEM_PROMPT.contains("saltos de línea"));
    assert!(SYSTEM_PROMPT.contains("Devuelve únicamente"));
    assert!(SYSTEM_PROMPT.contains("Si no hay errores claros"));
    assert!(SYSTEM_PROMPT.contains("No corrijas gramática"));
    assert!(SYSTEM_PROMPT
        .contains("no conviertas «habían muchas personas» en «había muchas personas»"));
}

// ---------- validate_correction ----------

#[test]
fn whitespace_only_input_is_preserved_even_if_model_output_is_empty() {
    for value in ["", "   ", "\n", "\t", " \n\t "] {
        assert_eq!(validate_correction(value, "").unwrap(), value);
    }
}

#[test]
fn boundary_whitespace_is_preserved() {
    assert_eq!(validate_correction("  holaa  \n", "Hola").unwrap(), "  Hola  \n");
}

#[test]
fn line_breaks_and_tabs_are_preserved_when_model_returns_spaces() {
    assert_eq!(validate_correction("uno\ndos", "uno dos").unwrap(), "uno\ndos");
    assert_eq!(validate_correction("uno\tdos", "uno dos").unwrap(), "uno\tdos");
    assert_eq!(
        validate_correction("Primera linea\tSegunda linea dificil.", "Primera línea Segunda línea difícil.").unwrap(),
        "Primera línea\tSegunda línea difícil."
    );
}

#[test]
fn preserves_crlf() {
    assert_eq!(validate_correction("\tHola\r\nMundo", "\tHola\r\nMundo").unwrap(), "\tHola\r\nMundo");
    assert_eq!(validate_correction("Hola\r\nMundo", "Hola\nMundo").unwrap(), "Hola\r\nMundo");
}

#[test]
fn word_insertion_or_deletion_is_reverted_locally() {
    assert_eq!(validate_correction("Hola mundo", "Hola querido mundo").unwrap(), "Hola mundo");
}

#[test]
fn punctuation_only_change_is_reverted_without_rejecting_text() {
    assert_eq!(validate_correction("Hola, mundo.", "Hola mundo!").unwrap(), "Hola, mundo.");
}

#[test]
fn unrelated_word_replacement_is_reverted_locally() {
    assert_eq!(validate_correction("examen", "película").unwrap(), "examen");
}

#[test]
fn valid_typo_fix_survives_an_unrelated_unsafe_word_change() {
    assert_eq!(
        validate_correction("Holaa, mañana tengo examen.", "Hola, mañana tengo película.").unwrap(),
        "Hola, mañana tengo examen."
    );
}

#[test]
fn small_typo_is_accepted() {
    assert_eq!(validate_correction("Holaa mundo", "Hola mundo").unwrap(), "Hola mundo");
}

#[test]
fn common_spanish_spelling_fixes_pass_conservative_guard() {
    for (original, corrected) in [
        ("estube", "estuve"),
        ("havian", "habían"),
        ("miercoles", "miércoles"),
        ("dificil", "difícil"),
        ("hizieramos", "hiciéramos"),
    ] {
        assert_eq!(validate_correction(original, corrected).unwrap(), corrected);
    }
}

#[test]
fn correct_text_can_be_returned_unchanged() {
    let value = "Mañana tengo que levantarme temprano para ir a clase.";
    assert_eq!(validate_correction(value, value).unwrap(), value);
}

#[test]
fn empty_model_output_is_rejected_for_nonempty_input() {
    let e = validate_correction("Hola", " ").unwrap_err();
    assert!(e.0.contains("vacía"));
}

#[test]
fn multiple_adjacent_spelling_corrections_are_accepted_independently() {
    assert_eq!(
        validate_correction("funcioan bien correctamete", "funciona bien correctamente").unwrap(),
        "funciona bien correctamente"
    );
}

#[test]
fn multiple_spelling_fixes_survive_model_punctuation_changes() {
    assert_eq!(
        validate_correction("raton, ademas esta funcionandno.", "ratón además está funcionando!").unwrap(),
        "ratón, además está funcionando."
    );
}

#[test]
fn unsafe_neighbor_does_not_discard_valid_adjacent_spelling_fixes() {
    assert_eq!(
        validate_correction("funcioan bien correctamete examen", "funciona bien correctamente película").unwrap(),
        "funciona bien correctamente examen"
    );
}

#[test]
fn candidate_word_tokenizer_extracts_unicode_words() {
    assert_eq!(
        tokenize_words("funciona bien correctamente, ratón y está"),
        vec!["funciona", "bien", "correctamente", "ratón", "y", "está"]
    );
}

// ---------- Enmascarado / troceado ----------

#[test]
fn masks_urls_emails_paths_and_inline_code() {
    let source = r"Visita https://example.com/a?b=1 o escribe a hola@example.com; ruta C:\Temp\x.txt y codigo x = 1.";
    let (masked, protected) = mask_protected(source);
    assert_eq!(protected.len(), 3);
    assert!(!masked.contains("https://example.com/a?b=1"));
    assert_eq!(restore_protected(&masked, &protected).unwrap(), source);
}

#[test]
fn inline_code_is_protected() {
    let source = "antes `variable = 1` después";
    let (masked, protected) = mask_protected(source);
    assert_eq!(protected.len(), 1);
    assert_eq!(restore_protected(&masked, &protected).unwrap(), source);
}

#[test]
fn protected_token_must_be_present_exactly_once() {
    let e = restore_protected("Texto sin marcador", &["https://example.com".into()]).unwrap_err();
    assert!(e.0.contains("contenido protegido"));
    let e = restore_protected(
        "STEMALPROTECTEDTOKEN1END STEMALPROTECTEDTOKEN1END",
        &["https://example.com".into()],
    )
    .unwrap_err();
    assert!(e.0.contains("contenido protegido"));
}

#[test]
fn model_added_protected_token_is_rejected() {
    let e = restore_protected("Texto STEMALPROTECTEDTOKEN99END", &[]).unwrap_err();
    assert!(e.0.contains("marcadores"));
}

#[test]
fn sentence_chunking_reassembles_original_exactly() {
    let source = "Primera frase. Segunda frase.\n\nTercer párrafo.";
    let chunks = split_chunks(source, 3);
    assert_eq!(chunks.concat(), source);
    assert!(chunks.len() > 1);
}

#[test]
fn chunking_empty_input() {
    assert!(split_chunks("", 120).is_empty());
}

// ---------- Pipeline con Inferencer falso ----------

#[test]
fn model_called_with_strict_system_prompt_and_delimiters() {
    let fake = FakeInferencer::ok(&["Hola mundo"]);
    assert_eq!(correct("Holaa mundo", &fake).unwrap(), "Hola mundo");
    let calls = fake.calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, SYSTEM_PROMPT);
    assert!(calls[0].1.starts_with("CONTENT_BEGIN"));
    assert!(calls[0].1.ends_with("CONTENT_END"));
    assert_eq!(calls[0].2, stemal_core::max_tokens_for("Holaa mundo"));
}

#[test]
fn empty_input_does_not_call_model() {
    let fake = FakeInferencer::ok(&[]);
    assert_eq!(correct("  ", &fake).unwrap(), "  ");
    assert!(fake.calls.lock().unwrap().is_empty());
}

#[test]
fn model_exception_is_wrapped_without_selected_text() {
    let fake = FakeInferencer::new(vec![Err(InferencerError::Other("private selected content".into()))]);
    let e = correct("texto privado", &fake).unwrap_err();
    assert!(e.0.contains("modelo local"));
    assert!(!e.0.contains("private selected content"));
}

#[test]
fn empty_model_response_is_rejected() {
    let fake = FakeInferencer::ok(&[""]);
    let e = correct("Texto", &fake).unwrap_err();
    assert!(e.0.contains("vacía"));
}

#[test]
fn urls_are_protected_and_restored() {
    let fake = FakeInferencer::ok(&["Visita STEMALPROTECTEDTOKEN1END"]);
    let source = "Visita https://example.com/a";
    assert_eq!(correct(source, &fake).unwrap(), source);
}

#[test]
fn multiple_chunks_are_corrected_in_order() {
    // >120 palabras para forzar dos fragmentos sin monkeypatching:
    // 130 palabras en dos frases.
    let sentence = "Holaa mundo esto es una frase de prueba con varias palabras mas. ";
    let source = sentence.repeat(12); // 12 frases x 12 palabras = 144
    let fake = FakeInferencer::ok(&[
        &sentence.replace("Holaa", "Hola").repeat(10),
        &sentence.replace("Holaa", "Hola").repeat(2),
    ]);
    let result = correct(source.trim_end(), &fake).unwrap();
    assert_eq!(fake.calls.lock().unwrap().len(), 2);
    assert!(!result.contains("Holaa"));
}

#[test]
fn model_echoing_delimiters_is_unwrapped() {
    let fake = FakeInferencer::ok(&["CONTENT_BEGIN\nHola mundo\nCONTENT_END"]);
    assert_eq!(correct("Holaa mundo", &fake).unwrap(), "Hola mundo");
}

// ---------- Casos diferenciales verificados contra el Python ----------

#[test]
fn differential_masking_cases() {
    let (masked, values) = mask_protected("Visita https://example.com/a. Luego escribe.");
    assert_eq!(values, vec!["https://example.com/a."]);
    assert_eq!(masked, "Visita STEMALPROTECTEDTOKEN1END Luego escribe.");

    let (_, values) = mask_protected("correo hola@example.com. Fin");
    assert_eq!(values, vec!["hola@example.com"]);

    let (_, values) = mask_protected(r"ruta C:\Temp\mi archivo.txt y D:/datos/x-1.csv fin");
    assert_eq!(values, vec![r"C:\Temp\mi", "D:/datos/x-1.csv"]);

    let (_, values) = mask_protected("ver www.ejemplo.es/oferta?x=1, gracias");
    assert_eq!(values, vec!["www.ejemplo.es/oferta?x=1,"]);

    let (_, values) = mask_protected("```\ncodigo estube\n``` y `x=1` fin");
    assert_eq!(values, vec!["```\ncodigo estube\n```", "`x=1`"]);

    let (_, values) = mask_protected("sin cierre `codigo y mas texto");
    assert!(values.is_empty());

    let (_, values) = mask_protected("ftp://servidor/ruta y file:///C:/temp/a.txt");
    assert_eq!(values, vec!["ftp://servidor/ruta", "file:///C:/temp/a.txt"]);
}

#[test]
fn differential_validation_cases() {
    // Ojo: el guard acepta habian->había (distancia pequeña); la protección
    // gramatical real la hace el prompt, igual que en Python.
    assert_eq!(
        validate_correction("habian muchas personas", "había muchas personas").unwrap(),
        "había muchas personas"
    );
    assert_eq!(validate_correction("el examen final", "el examen").unwrap(), "el examen final");
    assert_eq!(validate_correction("ABC def", "ABD def").unwrap(), "ABC def");
    assert_eq!(validate_correction("año 2026", "año 2027").unwrap(), "año 2026");
}
