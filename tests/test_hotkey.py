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
