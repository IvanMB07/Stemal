import pytest
from stemal import windows_text as wt

def setup_replace(monkeypatch, send):
    monkeypatch.setattr(wt,"_com_initialize",lambda: (None,False))
    monkeypatch.setattr(wt,"_com_uninitialize",lambda state: None)
    monkeypatch.setattr(wt,"_selection_is_unchanged",lambda control,original: True)
    class Range:
        def Select(self): pass
    class Pattern:
        def GetSelection(self): return [Range()]
    class Control:
        def GetTextPattern(self): return Pattern()
    class Auto:
        def GetFocusedControl(self): return Control()
    monkeypatch.setattr(wt,"_uia",lambda: Auto())
    monkeypatch.setattr(wt.time,"sleep",lambda delay: None)
    monkeypatch.setattr(wt,"_send_unicode",send)

def test_direct_insert_is_preferred(monkeypatch):
    calls=[]; setup_replace(monkeypatch,lambda text: calls.append(text))
    monkeypatch.setattr(wt,"_clipboard_paste_fallback",lambda text: pytest.fail("fallback must not run"))
    assert wt.replace_selection("hola","Hola",object())=="direct"
    assert calls==["Hola"]

def test_clipboard_fallback_only_when_direct_sends_zero(monkeypatch):
    calls=[]
    def fail_before_sending(text): raise wt.DirectInputUnavailable()
    setup_replace(monkeypatch,fail_before_sending)
    monkeypatch.setattr(wt,"_clipboard_paste_fallback",lambda text: calls.append(text))
    assert wt.replace_selection("hola","Hola",object())=="clipboard_fallback"
    assert calls==["Hola"]

def test_no_fallback_after_partial_insert(monkeypatch):
    def partial(text): raise RuntimeError("partial input")
    setup_replace(monkeypatch,partial)
    monkeypatch.setattr(wt,"_clipboard_paste_fallback",lambda text: pytest.fail("must not retry partial input"))
    with pytest.raises(RuntimeError,match="partial"): wt.replace_selection("hola","Hola",object())

def test_changed_selection_is_not_modified(monkeypatch):
    monkeypatch.setattr(wt,"_com_initialize",lambda: (None,False))
    monkeypatch.setattr(wt,"_com_uninitialize",lambda state: None)
    monkeypatch.setattr(wt,"_selection_is_unchanged",lambda control,original: False)
    monkeypatch.setattr(wt,"_send_unicode",lambda text: pytest.fail("must not type"))
    with pytest.raises(RuntimeError,match="cambiado"): wt.replace_selection("hola","Hola",object())

def test_unchanged_text_skips_all_windows_calls(monkeypatch):
    monkeypatch.setattr(wt,"_com_initialize",lambda: pytest.fail("should not initialize COM"))
    assert wt.replace_selection("igual","igual",object())=="unchanged"
