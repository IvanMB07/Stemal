import ctypes

from stemal.windows_text import (
    INPUT,
    _event,
    INPUT_KEYBOARD,
    KEYEVENTF_UNICODE,
    KEYEVENTF_KEYUP,
)


def test_input_structure_matches_windows_abi_size():
    # sizeof(INPUT) is 40 bytes on 64-bit Windows and 28 on 32-bit Windows.
    expected = 40 if ctypes.sizeof(ctypes.c_void_p) == 8 else 28
    assert ctypes.sizeof(INPUT) == expected


def test_unicode_keyboard_event_layout():
    item = _event(scan=0x00F1, flags=KEYEVENTF_UNICODE)
    assert item.type == INPUT_KEYBOARD
    assert item.union.ki.wScan == 0x00F1
    assert item.union.ki.dwFlags == KEYEVENTF_UNICODE


def test_key_up_flag():
    assert _event(vk=0x41, flags=KEYEVENTF_KEYUP).union.ki.dwFlags == KEYEVENTF_KEYUP


def test_utf16_surrogate_pair_round_trip():
    value = "A😀ñ"
    raw = value.encode("utf-16-le")
    units = [int.from_bytes(raw[i:i + 2], "little") for i in range(0, len(raw), 2)]
    assert b"".join(x.to_bytes(2, "little") for x in units).decode("utf-16-le") == value


def test_send_unicode_emits_utf16_events(monkeypatch):
    captured = []
    monkeypatch.setattr(
        "stemal.windows_text._send_inputs",
        lambda events: captured.extend(events) or len(events),
    )
    from stemal.windows_text import _send_unicode

    _send_unicode("A😀")
    assert len(captured) == 6  # A plus two UTF-16 surrogate code units, key down/up each


def test_selection_identity_requires_same_window_and_exact_text(monkeypatch):
    from stemal import windows_text as wt

    class Range:
        def GetText(self, length):
            return "selected"

    class Pattern:
        def GetSelection(self):
            return [Range()]

    class Control:
        NativeWindowHandle = 123

        def GetPattern(self, pattern_id):
            assert pattern_id == 10014
            return Pattern()

    class PatternId:
        TextPattern = 10014

    class Automation:
        def GetFocusedControl(self):
            return Control()

    Automation.PatternId = PatternId

    monkeypatch.setattr(wt, "_uia", lambda: Automation())
    assert wt._selection_is_unchanged(123, "selected") is True
    assert wt._selection_is_unchanged(456, "selected") is False
    assert wt._selection_is_unchanged(123, "different") is False


def test_clipboard_capture_restores_previous_text(monkeypatch):
    from stemal import windows_text as wt

    clipboard_values = iter(["clipboard anterior", "texto seleccionado"])
    restored = []
    monkeypatch.setattr(wt, "_foreground_window", lambda: 123)
    monkeypatch.setattr(wt, "_is_terminal_window", lambda hwnd: False)
    monkeypatch.setattr(wt, "_clipboard_text", lambda: next(clipboard_values))
    monkeypatch.setattr(wt, "_clipboard_set", restored.append)
    monkeypatch.setattr(wt, "_send_copy_chord", lambda terminal=False: None)
    monkeypatch.setattr(wt.time, "sleep", lambda delay: None)

    assert wt._copy_selection_via_clipboard(123) == "texto seleccionado"
    assert restored == ["", "clipboard anterior"]


def test_clipboard_capture_rejects_changed_selection_and_restores(monkeypatch):
    import pytest
    from stemal import windows_text as wt

    clipboard_values = iter(["previous", "different selection"])
    restored = []
    monkeypatch.setattr(wt, "_foreground_window", lambda: 123)
    monkeypatch.setattr(wt, "_is_terminal_window", lambda hwnd: False)
    monkeypatch.setattr(wt, "_clipboard_text", lambda: next(clipboard_values))
    monkeypatch.setattr(wt, "_clipboard_set", restored.append)
    monkeypatch.setattr(wt, "_send_copy_chord", lambda terminal=False: None)
    monkeypatch.setattr(wt.time, "sleep", lambda delay: None)

    with pytest.raises(RuntimeError, match="selección ha cambiado"):
        wt._copy_selection_via_clipboard(123, expected="expected")
    assert restored == ["", "previous"]


def test_terminal_copy_does_not_clear_existing_clipboard(monkeypatch):
    from stemal import windows_text as wt

    clipboard_values = iter(["previous", "copied terminal selection"])
    writes = []
    chords = []
    monkeypatch.setattr(wt, "_foreground_window", lambda: 123)
    monkeypatch.setattr(wt, "_is_terminal_window", lambda hwnd: True)
    monkeypatch.setattr(wt, "_clipboard_text", lambda: next(clipboard_values))
    monkeypatch.setattr(wt, "_clipboard_set", writes.append)
    monkeypatch.setattr(wt, "_send_copy_chord", lambda terminal=False: chords.append(terminal))
    monkeypatch.setattr(wt.time, "sleep", lambda delay: None)

    assert wt._copy_selection_via_clipboard(123) == "copied terminal selection"
    assert chords == [True]
    assert writes == ["previous"]


def test_clipboard_capture_replacement_rechecks_selection(monkeypatch):
    from stemal import windows_text as wt

    calls = []
    monkeypatch.setattr(wt, "_copy_selection_via_clipboard", lambda hwnd, expected: calls.append((hwnd, expected)))
    monkeypatch.setattr(wt, "_paste_clipboard_text", lambda text: calls.append(("paste", text)))

    assert wt.replace_selection("selected", "corrected", 123, "clipboard") == "clipboard_capture_and_paste"
    assert calls == [(123, "selected"), ("paste", "corrected")]


def test_capture_uses_clipboard_fallback_when_uia_has_no_text_pattern(monkeypatch):
    from stemal import windows_text as wt

    class Control:
        NativeWindowHandle = 123

    class Automation:
        def GetFocusedControl(self):
            return Control()

    monkeypatch.setattr(wt, "_com_initialize", lambda: (None, False))
    monkeypatch.setattr(wt, "_com_uninitialize", lambda state: None)
    monkeypatch.setattr(wt, "_uia", lambda: Automation())
    monkeypatch.setattr(wt, "_get_text_pattern", lambda control, auto: None)
    monkeypatch.setattr(wt, "_foreground_window", lambda: 456)
    monkeypatch.setattr(wt, "_copy_selection_via_clipboard", lambda hwnd: "selection from clipboard")

    assert wt.capture_selection() == (456, "selection from clipboard", "clipboard")


def test_copy_chord_releases_hotkey_alt_before_ctrl_c(monkeypatch):
    from stemal import windows_text as wt

    sent = []
    monkeypatch.setattr(wt.time, "monotonic", iter([0.0, 1.0]).__next__)
    monkeypatch.setattr(wt, "_key_is_down", lambda key: key == wt.VK_MENU)
    monkeypatch.setattr(wt, "_send_inputs", lambda events: sent.extend(events) or len(events))

    wt._send_copy_chord(terminal=False)

    assert sent[0].union.ki.wVk == wt.VK_MENU
    assert sent[0].union.ki.dwFlags == wt.KEYEVENTF_KEYUP
    assert sent[1].union.ki.wVk == wt.VK_CONTROL
    assert sent[2].union.ki.wVk == wt.VK_C


def test_terminal_copy_chord_releases_alt_but_preserves_shift_copy(monkeypatch):
    from stemal import windows_text as wt

    sent = []
    monkeypatch.setattr(wt.time, "monotonic", iter([0.0, 1.0]).__next__)
    monkeypatch.setattr(wt, "_key_is_down", lambda key: key == wt.VK_MENU)
    monkeypatch.setattr(wt, "_send_inputs", lambda events: sent.extend(events) or len(events))

    wt._send_copy_chord(terminal=True)

    assert sent[0].union.ki.wVk == wt.VK_MENU
    assert sent[0].union.ki.dwFlags == wt.KEYEVENTF_KEYUP
    assert sent[1].union.ki.wVk == wt.VK_CONTROL
    assert sent[2].union.ki.wVk == wt.VK_SHIFT
    assert sent[3].union.ki.wVk == wt.VK_C


def test_uia_selection_mismatch_uses_verified_clipboard_fallback(monkeypatch):
    from stemal import windows_text as wt

    calls = []
    monkeypatch.setattr(wt, "_com_initialize", lambda: (None, False))
    monkeypatch.setattr(wt, "_com_uninitialize", lambda state: None)
    monkeypatch.setattr(wt, "_selection_is_unchanged", lambda hwnd, original: False)
    monkeypatch.setattr(
        wt, "_copy_selection_via_clipboard",
        lambda hwnd, expected: calls.append(("verify", hwnd, expected)),
    )
    monkeypatch.setattr(
        wt, "_paste_clipboard_text",
        lambda text: calls.append(("paste", text)),
    )

    result = wt.replace_selection("selected", "corrected", 123, "uia")

    assert result == "clipboard_capture_and_paste_fallback"
    assert calls == [
        ("verify", 123, "selected"),
        ("paste", "corrected"),
    ]


def test_uia_selection_mismatch_does_not_paste_if_clipboard_verification_fails(monkeypatch):
    import pytest
    from stemal import windows_text as wt

    pasted = []
    monkeypatch.setattr(wt, "_com_initialize", lambda: (None, False))
    monkeypatch.setattr(wt, "_com_uninitialize", lambda state: None)

    def reject_selection(hwnd, expected):
        raise RuntimeError("La selección ha cambiado; no se modificará el texto.")

    monkeypatch.setattr(wt, "_selection_is_unchanged", lambda hwnd, original: False)
    monkeypatch.setattr(wt, "_copy_selection_via_clipboard", reject_selection)
    monkeypatch.setattr(wt, "_paste_clipboard_text", pasted.append)

    with pytest.raises(RuntimeError, match="selección ha cambiado"):
        wt.replace_selection("selected", "corrected", 123, "uia")

    assert pasted == []
