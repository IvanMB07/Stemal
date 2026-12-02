import pytest
from stemal.correction import LocalCorrector,CorrectionError

class FakeModel:
    def __init__(self,result=None,error=None): self.result=result; self.error=error; self.kwargs=None
    def create_chat_completion(self,**kwargs):
        self.kwargs=kwargs
        if self.error: raise self.error
        return self.result

def adapter(result=None,error=None):
    obj=LocalCorrector.__new__(LocalCorrector); obj._model=FakeModel(result,error); return obj

def test_model_called_with_strict_system_prompt():
    obj=adapter({"choices":[{"message":{"content":"Hola mundo"}}]})
    assert obj.correct("Holaa mundo")=="Hola mundo"
    assert obj._model.kwargs["temperature"]==0.0
    assert obj._model.kwargs["messages"][0]["role"]=="system"

def test_empty_input_does_not_call_model():
    obj=adapter(); assert obj.correct("  ")=="  "; assert obj._model.kwargs is None

def test_model_exception_is_wrapped_without_text():
    obj=adapter(error=ValueError("private selected content"))
    with pytest.raises(CorrectionError,match="modelo local") as error: obj.correct("texto privado")
    assert "private selected content" not in str(error.value)

def test_missing_or_empty_choices_are_rejected():
    obj=adapter({"choices":[{"message":{"content":""}}]})
    with pytest.raises(CorrectionError,match="vacía"): obj.correct("Texto")
