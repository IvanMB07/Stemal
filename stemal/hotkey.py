from __future__ import annotations

import ctypes
import ctypes.wintypes
import re
import sys
from collections.abc import Callable

from PySide6.QtCore import QAbstractNativeEventFilter

from .diagnostics import log_event

MOD_ALT = 0x0001
MOD_CONTROL = 0x0002
MOD_SHIFT = 0x0004
MOD_WIN = 0x0008
MOD_NOREPEAT = 0x4000
WM_HOTKEY = 0x0312
HOTKEY_ID = 1

_MODIFIERS = {
    "ctrl": MOD_CONTROL,
    "control": MOD_CONTROL,
    "alt": MOD_ALT,
    "shift": MOD_SHIFT,
    "win": MOD_WIN,
    "windows": MOD_WIN,
}
_SPECIAL_KEYS = {
    "space": 0x20, "tab": 0x09, "enter": 0x0D, "return": 0x0D,
    "esc": 0x1B, "escape": 0x1B, "backspace": 0x08,
    "delete": 0x2E, "del": 0x2E, "insert": 0x2D, "ins": 0x2D,
    "home": 0x24, "end": 0x23, "pageup": 0x21, "pgup": 0x21,
    "pagedown": 0x22, "pgdn": 0x22,
    "left": 0x25, "up": 0x26, "right": 0x27, "down": 0x28,
}

def parse_hotkey(value: str) -> tuple[int, int, str]:
    """Parse one Ctrl/Alt/Shift/Win chord into RegisterHotKey flags and VK."""
    if not isinstance(value, str) or not value.strip():
        raise ValueError("Selecciona una combinación de teclas.")
    parts = [part.strip().casefold() for part in re.split(r"\s*\+\s*", value.strip())]
    if any(not part for part in parts):
        raise ValueError("La combinación de teclas no es válida.")

    modifiers = 0
    key_parts = []
    for part in parts:
        if part in _MODIFIERS:
            flag = _MODIFIERS[part]
            if modifiers & flag:
                raise ValueError("No repitas modificadores en el atajo.")
            modifiers |= flag
        else:
            key_parts.append(part)

    if not modifiers:
        raise ValueError("El atajo debe incluir Ctrl, Alt, Shift o Windows.")
    if len(key_parts) != 1:
        raise ValueError("El atajo debe contener exactamente una tecla principal.")

    key = key_parts[0]
    if len(key) == 1 and key.isascii() and key.isalpha():
        vk = ord(key.upper())
        display_key = key.upper()
    elif len(key) == 1 and key.isascii() and key.isdigit():
        vk = ord(key)
        display_key = key
    elif re.fullmatch(r"f(?:[1-9]|1[0-9]|2[0-4])", key):
        if key == "f12":
            raise ValueError("F12 está reservada por Windows y no se puede utilizar.")
        vk = 0x70 + int(key[1:]) - 1
        display_key = key.upper()
    elif key in _SPECIAL_KEYS:
        vk = _SPECIAL_KEYS[key]
        display_key = key.upper()
    else:
        raise ValueError(f"La tecla «{key}» no está admitida.")

    names = []
    if modifiers & MOD_CONTROL: names.append("ctrl")
    if modifiers & MOD_ALT: names.append("alt")
    if modifiers & MOD_SHIFT: names.append("shift")
    if modifiers & MOD_WIN: names.append("win")
    canonical = "+".join(names + [display_key.lower()])
    return modifiers, vk, canonical


class GlobalHotkey(QAbstractNativeEventFilter):
    """Qt-thread Win32 hotkey registration using RegisterHotKey."""

    def __init__(self, callback: Callable[[], None], hotkey: str = "ctrl+alt+a",
                 on_error: Callable[[str], None] | None = None):
        super().__init__()
        self.callback = callback
        self.hotkey = hotkey
        self.on_error = on_error
        self._registered = False
        self._user32 = None
        self._modifiers, self._vk, self.hotkey = parse_hotkey(hotkey)

    def start(self) -> None:
        log_event("HOTKEY_REGISTER_BEGIN", self.hotkey)
        if sys.platform != "win32":
            raise RuntimeError("Stemal solo está disponible en Windows.")
        if self._registered:
            log_event("HOTKEY_ALREADY_REGISTERED")
            return

        user32 = ctypes.WinDLL("user32", use_last_error=True)
        user32.RegisterHotKey.argtypes = (
            ctypes.wintypes.HWND, ctypes.c_int,
            ctypes.wintypes.UINT, ctypes.wintypes.UINT,
        )
        user32.RegisterHotKey.restype = ctypes.wintypes.BOOL
        user32.UnregisterHotKey.argtypes = (ctypes.wintypes.HWND, ctypes.c_int)
        user32.UnregisterHotKey.restype = ctypes.wintypes.BOOL

        if not user32.RegisterHotKey(None, HOTKEY_ID, self._modifiers | MOD_NOREPEAT, self._vk):
            code = ctypes.get_last_error()
            log_event("HOTKEY_REGISTER_FAILED", f"hotkey={self.hotkey} winerror={code}")
            if code == 1409:
                raise RuntimeError(f"{self.hotkey} ya está registrado por otra aplicación.")
            raise OSError(code, "RegisterHotKey ha fallado.")

        self._user32 = user32
        self._registered = True
        log_event("HOTKEY_REGISTERED", self.hotkey)

    def nativeEventFilter(self, event_type, message):
        try:
            event_name = bytes(event_type)
            if event_name not in (b"windows_generic_MSG", b"windows_dispatcher_MSG"):
                return False, 0
            msg = ctypes.wintypes.MSG.from_address(int(message))
            if msg.message != WM_HOTKEY or msg.wParam != HOTKEY_ID:
                return False, 0
            log_event("HOTKEY_RECEIVED", f"hotkey={self.hotkey} event_type={event_name.decode('ascii', errors='replace')}")
            try:
                self.callback()
            except Exception as exc:
                log_event("HOTKEY_CALLBACK_FAILED", repr(exc))
                if self.on_error:
                    self.on_error(f"No se pudo iniciar la corrección: {exc}")
            return True, 0
        except Exception as exc:
            log_event("HOTKEY_FILTER_FAILED", repr(exc))
            if self.on_error:
                self.on_error(f"Error al procesar el atajo global: {exc}")
            return False, 0

    def stop(self) -> None:
        if not self._registered:
            return
        try:
            if self._user32 is not None:
                ok = self._user32.UnregisterHotKey(None, HOTKEY_ID)
                log_event("HOTKEY_UNREGISTERED" if ok else "HOTKEY_UNREGISTER_FAILED", self.hotkey)
        finally:
            self._registered = False
            self._user32 = None
