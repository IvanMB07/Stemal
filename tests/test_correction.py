import pytest
from stemal.correction import CorrectionError, SYSTEM_PROMPT, validate_correction

@pytest.mark.parametrize("value", ["", "   ", "\n", "\t", " \n\t "])
def test_whitespace_only_input_is_preserved_even_if_model_output_is_empty(value):
    assert validate_correction(value, "") == value

def test_prompt_is_spanish_and_spelling_only():
    assert "español" in SYSTEM_PROMPT and "No reformules" in SYSTEM_PROMPT

def test_boundary_whitespace_is_preserved():
    assert validate_correction("  holaa  \n", "Hola") == "  Hola  \n"

def test_line_structure_change_is_rejected():
    with pytest.raises(CorrectionError, match="líneas"):
        validate_correction("uno\ndos", "uno dos")

def test_tab_structure_change_is_rejected():
    with pytest.raises(CorrectionError, match="tabulaciones"):
        validate_correction("uno\tdos", "uno dos")

def test_large_rewrite_is_rejected():
    with pytest.raises(CorrectionError, match="demasiado"):
        validate_correction("Este es un texto largo que debe mantenerse casi igual.", "La vida es maravillosa y diferente.")

def test_small_typo_is_accepted():
    assert validate_correction("Holaa mundo", "Hola mundo") == "Hola mundo"

def test_empty_model_output_is_rejected_for_nonempty_input():
    with pytest.raises(CorrectionError, match="vacía"):
        validate_correction("Hola", " ")
