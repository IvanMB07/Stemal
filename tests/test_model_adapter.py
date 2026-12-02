import pytest
from stemal.correction import LocalCorrector,CorrectionError

class FakeModel:
    def __init__(self,outputs=None,error=None):
        self.outputs=list(outputs or []); self.error=error; self.calls=[]
    def create_chat_completion(self,**kwargs):
        self.calls.append(kwargs)
        if self.error: raise self.error
        return self.outputs.pop(0)

def adapter(outputs=None,error=None):
    obj=LocalCorrector.__new__(LocalCorrector); obj._model=FakeModel(outputs,error); return obj

def response(text):
    return {"choices":[{"message":{"content":text}}]}

def test_model_called_with_strict_system_prompt():
    obj=adapter([response("Hola mundo")])
    assert obj.correct("Holaa mundo")=="Hola mundo"
    assert obj._model.calls[0]["temperature"]==0.0
    assert obj._model.calls[0]["messages"][0]["role"]=="system"

def test_empty_input_does_not_call_model():
    obj=adapter()
    assert obj.correct("  ")=="  "
    assert obj._model.calls==[]

def test_model_exception_is_wrapped_without_selected_text():
    obj=adapter(error=ValueError("private selected content"))
    with pytest.raises(CorrectionError,match="modelo local") as error:
        obj.correct("texto privado")
    assert "private selected content" not in str(error.value)

def test_missing_or_empty_choices_are_rejected():
    obj=adapter([{"choices":[{"message":{"content":""}}]}])
    with pytest.raises(CorrectionError,match="vacía"):
        obj.correct("Texto")

def test_model_receives_content_delimiters():
    obj=adapter([response("Hola mundo")])
    obj.correct("Hola mundo")
    user=obj._model.calls[0]["messages"][1]["content"]
    assert user.startswith("CONTENT_BEGIN") and user.endswith("CONTENT_END")

def test_urls_are_protected_and_restored():
    source="Visita https://example.com/a"
    obj=adapter([response("Visita STEMALPROTECTEDTOKEN1END")])
    assert obj.correct(source)==source

def test_multiple_chunks_are_corrected_in_order(monkeypatch):
    import stemal.correction as correction
    monkeypatch.setattr(correction,"_split_chunks",lambda text,max_words: ["Holaa mundo."," Adiós mundo."])
    obj=adapter([response("Hola mundo."),response("Adiós mundo.")])
    source="Holaa mundo. Adiós mundo."
    assert obj.correct(source)=="Hola mundo. Adiós mundo."
    assert len(obj._model.calls)==2
