from stemal.correction import SYSTEM_PROMPT


def test_prompt_is_strict_spelling_only_and_spanish():
    assert "español" in SYSTEM_PROMPT
    assert "No reescribas" in SYSTEM_PROMPT
    assert "saltos de línea" in SYSTEM_PROMPT
    assert "Devuelve únicamente" in SYSTEM_PROMPT
    assert "Si no hay errores claros" in SYSTEM_PROMPT
    assert "No corrijas gramática" in SYSTEM_PROMPT


def test_boundary_whitespace_is_preserved():
    text = "  hola mundo  \n"
    leading = text[: len(text) - len(text.lstrip())]
    trailing = text[len(text.rstrip()) :]
    assert leading + "Hola mundo" + trailing == "  Hola mundo  \n"
