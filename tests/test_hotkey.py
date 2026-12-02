import pytest

from stemal.hotkey import parse_hotkey


@pytest.mark.parametrize(
    ("value", "modifiers", "vk", "canonical"),
    [
        ("ctrl+alt+a", 0x0003, 0x41, "ctrl+alt+a"),
        ("Ctrl + Shift + F8", 0x0006, 0x77, "ctrl+shift+f8"),
        ("Win+1", 0x0008, 0x31, "win+1"),
        ("alt+pageup", 0x0001, 0x21, "alt+pageup"),
    ],
)
def test_parse_hotkey(value, modifiers, vk, canonical):
    assert parse_hotkey(value) == (modifiers, vk, canonical)


@pytest.mark.parametrize(
    "value",
    ["", "a", "ctrl", "ctrl+a+b", "ctrl+ctrl+a", "ctrl+f12", "ctrl+f25", "ctrl+unknown"],
)
def test_rejects_invalid_hotkeys(value):
    with pytest.raises(ValueError):
        parse_hotkey(value)


@pytest.mark.parametrize(
    ("key", "modifiers", "expected"),
    [
        (0x41, "ctrl_alt", "ctrl+alt+a"),
        (0x42, "ctrl_alt", "ctrl+alt+b"),
        (0x41, "ctrl_shift", "ctrl+shift+a"),
        (0x43, "alt_only", "alt+c"),
    ],
)
def test_qt_event_hotkey_capture(key, modifiers, expected):
    from PySide6.QtCore import Qt
    from stemal.app import hotkey_from_qt_event

    modifier_sets = {
        "ctrl_alt": Qt.KeyboardModifier.ControlModifier | Qt.KeyboardModifier.AltModifier,
        "ctrl_shift": Qt.KeyboardModifier.ControlModifier | Qt.KeyboardModifier.ShiftModifier,
        "alt_only": Qt.KeyboardModifier.AltModifier,
    }
    assert hotkey_from_qt_event(key, modifier_sets[modifiers]) == expected
