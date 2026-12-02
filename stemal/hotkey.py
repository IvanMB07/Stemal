from __future__ import annotations

import ctypes
import ctypes.wintypes
import sys
from collections.abc import Callable

from PySide6.QtCore import QAbstractNativeEventFilter

MOD_ALT = 0x0001
MOD_CONTROL = 0x0002
MOD_NOREPEAT = 0x4000
VK_A = 0x41
WM_HOTKEY = 0x0312
HOTKEY_ID = 1


class GlobalHotkey(QAbstractNativeEventFilter):
    """Register Ctrl+Alt+A on the Qt thread and receive WM_HOTKEY via Qt.

    This mirrors Stet's in-process Windows fallback. RegisterHotKey(None, ...)
    posts WM_HOTKEY to the registering thread, whose message queue is pumped by
    Qt; a separate Python GetMessage loop is deliberately not created.
    """

    def __init__(self, callback: Callable[[], None], on_error: Callable[[str], None] | None = None):
        super().__init__()
        self.callback = callback
        self.on_error = on_error
        self._registered = False
        self._user32 = None

    def start(self) -> None:
        if sys.platform != "win32":
            raise RuntimeError("Stemal solo está disponible en Windows.")
        if self._registered:
            return

        user32 = ctypes.WinDLL("user32", use_last_error=True)
        user32.RegisterHotKey.argtypes = (
            ctypes.wintypes.HWND,
            ctypes.c_int,
            ctypes.wintypes.UINT,
            ctypes.wintypes.UINT,
        )
        user32.RegisterHotKey.restype = ctypes.wintypes.BOOL
        user32.UnregisterHotKey.argtypes = (ctypes.wintypes.HWND, ctypes.c_int)
        user32.UnregisterHotKey.restype = ctypes.wintypes.BOOL

        modifiers = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT
        if not user32.RegisterHotKey(None, HOTKEY_ID, modifiers, VK_A):
            code = ctypes.get_last_error()
            if code == 1409:
                raise RuntimeError("Ctrl+Alt+A ya está registrado por otra aplicación.")
            raise OSError(code, "RegisterHotKey ha fallado.")

        self._user32 = user32
        self._registered = True

    def nativeEventFilter(self, event_type, message):
        try:
            event_name = bytes(event_type)
            if event_name not in (b"windows_generic_MSG", b"windows_dispatcher_MSG"):
                return False, 0
            msg = ctypes.wintypes.MSG.from_address(int(message))
            if msg.message != WM_HOTKEY or msg.wParam != HOTKEY_ID:
                return False, 0
            try:
                self.callback()
            except Exception as exc:
                if self.on_error:
                    self.on_error(f"No se pudo iniciar la corrección: {exc}")
            return True, 0
        except Exception as exc:
            if self.on_error:
                self.on_error(f"Error al procesar el atajo global: {exc}")
            return False, 0

    def stop(self) -> None:
        if not self._registered:
            return
        try:
            if self._user32 is not None:
                self._user32.UnregisterHotKey(None, HOTKEY_ID)
        finally:
            self._registered = False
            self._user32 = None
