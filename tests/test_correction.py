import pytest

from stemal.correction import CorrectionError, SYSTEM_PROMPT, _tokenize_words, validate_correction


@pytest.mark.parametrize("value", ["", "   ", "\n", "\t", " \n\t "])
def test_whitespace_only_input_is_preserved_even_if_model_output_is_empty(value):
    assert validate_correction(value, "") == value


def test_prompt_is_spanish_and_spelling_only():
    assert "ortográficos" in SYSTEM_PROMPT
    assert "No reescribas" in SYSTEM_PROMPT
    assert "Si no hay errores claros" in SYSTEM_PROMPT
    assert "No corrijas gramática" in SYSTEM_PROMPT
    assert "no conviertas «habían muchas personas» en «había muchas personas»" in SYSTEM_PROMPT


def test_boundary_whitespace_is_preserved():
    assert validate_correction("  holaa  \n", "Hola") == "  Hola  \n"


def test_line_breaks_are_preserved_when_model_returns_spaces():
    assert validate_correction("uno\ndos", "uno dos") == "uno\ndos"

def test_tab_is_preserved_when_model_returns_spaces():
    assert validate_correction("uno\tdos", "uno dos") == "uno\tdos"


def test_spelling_fix_survives_whitespace_formatting_change():
    assert validate_correction(
        "Primera linea\tSegunda linea dificil.",
        "Primera línea Segunda línea difícil.",
    ) == "Primera línea\tSegunda línea difícil."


def test_word_insertion_or_deletion_is_reverted_locally():
    assert validate_correction("Hola mundo", "Hola querido mundo") == "Hola mundo"


def test_punctuation_only_change_is_reverted_without_rejecting_text():
    assert validate_correction("Hola, mundo.", "Hola mundo!") == "Hola, mundo."


def test_unrelated_word_replacement_is_reverted_locally():
    assert validate_correction("examen", "película") == "examen"


def test_valid_typo_fix_survives_an_unrelated_unsafe_word_change():
    assert validate_correction(
        "Holaa, mañana tengo examen.",
        "Hola, mañana tengo película.",
    ) == "Hola, mañana tengo examen."


def test_small_typo_is_accepted():
    assert validate_correction("Holaa mundo", "Hola mundo") == "Hola mundo"


@pytest.mark.parametrize(
    ("original", "corrected"),
    [
        ("estube", "estuve"),
        ("havian", "habían"),
        ("miercoles", "miércoles"),
        ("dificil", "difícil"),
        ("hizieramos", "hiciéramos"),
    ],
)
def test_common_spanish_spelling_fixes_pass_conservative_guard(original, corrected):
    assert validate_correction(original, corrected) == corrected


def test_correct_text_can_be_returned_unchanged():
    value = "Mañana tengo que levantarme temprano para ir a clase."
    assert validate_correction(value, value) == value


def test_empty_model_output_is_rejected_for_nonempty_input():
    with pytest.raises(CorrectionError, match="vacía"):
        validate_correction("Hola", " ")



def test_multiple_adjacent_spelling_corrections_are_accepted_independently():
    assert validate_correction(
        "funcioan bien correctamete",
        "funciona bien correctamente",
    ) == "funciona bien correctamente"


def test_multiple_spelling_fixes_survive_model_punctuation_changes():
    assert validate_correction(
        "raton, ademas esta funcionandno.",
        "ratón además está funcionando!",
    ) == "ratón, además está funcionando."


def test_unsafe_neighbor_does_not_discard_valid_adjacent_spelling_fixes():
    assert validate_correction(
        "funcioan bien correctamete examen",
        "funciona bien correctamente película",
    ) == "funciona bien correctamente examen"



def test_candidate_word_tokenizer_extracts_unicode_words():
    assert _tokenize_words("funciona bien correctamente, ratón y está") == [
        "funciona", "bien", "correctamente", "ratón", "y", "está"
    ]
