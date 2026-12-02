import pytest
from stemal.correction import (CorrectionError,_mask_protected,_restore_protected,_split_chunks,validate_correction)

def test_masks_urls_emails_paths_and_inline_code():
    source=r"Visita https://example.com/a?b=1 o escribe a hola@example.com; ruta C:\Temp\x.txt y codigo x = 1."
    masked, protected=_mask_protected(source)
    assert len(protected)==3
    assert "https://example.com/a?b=1" not in masked
    assert _restore_protected(masked,protected)==source

def test_protected_token_must_be_present_exactly_once():
    with pytest.raises(CorrectionError,match="contenido protegido"):
        _restore_protected("Texto sin marcador",["https://example.com"])

def test_protected_token_duplication_is_rejected():
    with pytest.raises(CorrectionError,match="contenido protegido"):
        _restore_protected("STEMALPROTECTEDTOKEN1END STEMALPROTECTEDTOKEN1END",["https://example.com"])

def test_sentence_chunking_reassembles_original_exactly():
    source="Primera frase. Segunda frase.\n\nTercer párrafo."
    chunks=_split_chunks(source,3)
    assert "".join(chunks)==source
    assert len(chunks)>1

def test_chunking_empty_input():
    assert _split_chunks("")==[]

def test_preserves_crlf_and_tabs():
    original="\tHola\r\nMundo"
    assert validate_correction(original,"\tHola\r\nMundo") == original

def test_rejects_lost_crlf():
    with pytest.raises(CorrectionError,match="líneas"):
        validate_correction("Hola\r\nMundo","Hola\nMundo")

def test_model_added_protected_token_is_rejected():
    with pytest.raises(CorrectionError,match="marcadores"):
        _restore_protected("Texto STEMALPROTECTEDTOKEN99END",[])


def test_inline_code_is_protected():
    source = "antes " + chr(96) + "variable = 1" + chr(96) + " después"
    masked, protected = _mask_protected(source)
    assert len(protected) == 1
    assert _restore_protected(masked, protected) == source


def test_inline_code_is_protected():
    source = "antes " + chr(96) + "variable = 1" + chr(96) + " después"
    masked, protected = _mask_protected(source)
    assert len(protected) == 1
    assert _restore_protected(masked, protected) == source
