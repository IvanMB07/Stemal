"""Direct Windows UI Automation selection access; deliberately no clipboard path."""
from __future__ import annotations
import ctypes
import time
from ctypes import wintypes

INPUT_KEYBOARD = 1
KEYEVENTF_UNICODE = 0x0004
KEYEVENTF_KEYUP = 0x0002
class KEYBDINPUT(ctypes.Structure):
    _fields_ = [("wVk", wintypes.WORD), ("wScan", wintypes.WORD), ("dwFlags", wintypes.DWORD), ("time", wintypes.DWORD), ("dwExtraInfo", ctypes.POINTER(ctypes.c_ulong))]
class INPUT_UNION(ctypes.Union):
    _fields_ = [("ki", KEYBDINPUT)]
class INPUT(ctypes.Structure):
    _fields_ = [("type", wintypes.DWORD), ("union", INPUT_UNION)]

def _uia():
    try:
        import uiautomation as auto
    except ImportError as exc:
        raise RuntimeError("No está disponible el componente Windows UI Automation.") from exc
    return auto

def capture_selection():
    auto = _uia()
    control = auto.GetFocusedControl()
    if control is None:
        raise RuntimeError("No se ha encontrado un control de texto enfocado.")
    pattern = control.GetTextPattern()
    if pattern is None:
        raise RuntimeError("La aplicación activa no expone una selección mediante UI Automation.")
    ranges = pattern.GetSelection()
    if not ranges or len(ranges) != 1:
        raise RuntimeError("No se ha podido identificar una única selección de texto.")
    selected = ranges[0].GetText(-1)
    if not selected:
        raise RuntimeError("Selecciona primero el texto que quieres corregir.")
    return control, selected

def _send_unicode(text: str) -> None:
    user32 = ctypes.windll.user32
    for char in text:
        events = (INPUT * 2)()
        events[0].type = INPUT_KEYBOARD
        events[0].union.ki = KEYBDINPUT(0, ord(char), KEYEVENTF_UNICODE, 0, None)
        events[1].type = INPUT_KEYBOARD
        events[1].union.ki = KEYBDINPUT(0, ord(char), KEYEVENTF_UNICODE | KEYEVENTF_KEYUP, 0, None)
        if user32.SendInput(2, ctypes.byref(events), ctypes.sizeof(INPUT)) != 2:
            raise RuntimeError("Windows no ha permitido insertar el texto corregido.")

def replace_selection(original: str, corrected: str, original_control) -> None:
    if original == corrected:
        return
    auto = _uia()
    current = auto.GetFocusedControl()
    if current is None or current.NativeWindowHandle != original_control.NativeWindowHandle:
        raise RuntimeError("La ventana activa ha cambiado; no se ha modificado el texto.")
    pattern = current.GetTextPattern()
    ranges = pattern.GetSelection() if pattern else []
    if not ranges or len(ranges) != 1 or ranges[0].GetText(-1) != original:
        raise RuntimeError("La selección ha cambiado durante la corrección; no se ha modificado el texto.")
    ranges[0].Select()
    time.sleep(0.03)
    _send_unicode(corrected)
