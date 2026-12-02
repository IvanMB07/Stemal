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
