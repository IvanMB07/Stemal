"""Windows UI Automation capture with direct Unicode insertion and guarded clipboard fallback."""
from __future__ import annotations
import ctypes
import time
from ctypes import wintypes

INPUT_KEYBOARD = 1
KEYEVENTF_UNICODE = 0x0004
KEYEVENTF_KEYUP = 0x0002
VK_CONTROL, VK_V = 0x11, 0x56
ULONG_PTR = ctypes.c_size_t


class KEYBDINPUT(ctypes.Structure):
    _fields_ = [
        ("wVk", wintypes.WORD),
        ("wScan", wintypes.WORD),
        ("dwFlags", wintypes.DWORD),
        ("time", wintypes.DWORD),
        ("dwExtraInfo", ULONG_PTR),
    ]


class MOUSEINPUT(ctypes.Structure):
    _fields_ = [
        ("dx", wintypes.LONG),
        ("dy", wintypes.LONG),
        ("mouseData", wintypes.DWORD),
        ("dwFlags", wintypes.DWORD),
        ("time", wintypes.DWORD),
        ("dwExtraInfo", ULONG_PTR),
    ]


class HARDWAREINPUT(ctypes.Structure):
    _fields_ = [
        ("uMsg", wintypes.DWORD),
        ("wParamL", wintypes.WORD),
        ("wParamH", wintypes.WORD),
    ]


class INPUT_UNION(ctypes.Union):
    # INPUT uses the size of its largest native member, MOUSEINPUT.
    _fields_ = [
        ("ki", KEYBDINPUT),
        ("mi", MOUSEINPUT),
        ("hi", HARDWAREINPUT),
    ]


class INPUT(ctypes.Structure):
    _fields_ = [("type", wintypes.DWORD), ("union", INPUT_UNION)]


class DirectInputUnavailable(RuntimeError):
    pass


def _uia():
    try:
        import uiautomation as auto
    except ImportError as exc:
        raise RuntimeError("No está disponible Windows UI Automation.") from exc
    return auto


def _com_initialize():
    ole32 = ctypes.OleDLL("ole32")
    ole32.CoInitializeEx.argtypes = (ctypes.c_void_p, wintypes.DWORD)
    # ctypes.wintypes does not expose HRESULT on all supported Python builds.
    # HRESULT is a signed 32-bit Windows type.
    ole32.CoInitializeEx.restype = ctypes.c_long
    hr = ole32.CoInitializeEx(None, 0x2)
    if hr not in (0, 1, -2147417850):
        raise RuntimeError(f"No se pudo inicializar COM (HRESULT {hr}).")
    return ole32, hr in (0, 1)


def _com_uninitialize(state):
    ole32, owned = state
    if owned:
        ole32.CoUninitialize()


def _get_text_pattern(control, auto):
    """Return TextPattern through uiautomation's generic pattern API."""
    return control.GetPattern(auto.PatternId.TextPattern)


def capture_selection():
    state = _com_initialize()
    try:
        auto = _uia()
        control = auto.GetFocusedControl()
        if control is None:
            raise RuntimeError("No se ha encontrado un control enfocado.")
        pattern = _get_text_pattern(control, auto)
        if pattern is None:
            raise RuntimeError("Esta aplicación no permite acceder a la selección mediante accesibilidad.")
        ranges = pattern.GetSelection()
        if not ranges or len(ranges) != 1:
            raise RuntimeError("No se ha podido identificar una única selección de texto.")
        selected = ranges[0].GetText(-1)
        if not selected:
            raise RuntimeError("Selecciona primero el texto que quieres corregir.")
        if len(selected) >= 50000:
            raise RuntimeError("La selección es demasiado extensa.")
        return int(control.NativeWindowHandle), selected
    finally:
        _com_uninitialize(state)


def _event(vk=0, scan=0, flags=0):
    item = INPUT()
    item.type = INPUT_KEYBOARD
    item.union.ki = KEYBDINPUT(vk, scan, flags, 0, 0)
    return item


def _send_inputs(events):
    user32 = ctypes.WinDLL("user32", use_last_error=True)
    user32.SendInput.argtypes = (wintypes.UINT, ctypes.POINTER(INPUT), ctypes.c_int)
    user32.SendInput.restype = wintypes.UINT
    array = (INPUT * len(events))(*events)
    return int(user32.SendInput(len(events), array, ctypes.sizeof(INPUT)))


def _send_unicode(text):
    # Windows KEYEVENTF_UNICODE consumes UTF-16 code units, including surrogate pairs.
    raw = text.encode("utf-16-le", errors="strict")
    units = [int.from_bytes(raw[i:i + 2], "little") for i in range(0, len(raw), 2)]
    events = []
    for unit in units:
        events.extend((
            _event(scan=unit, flags=KEYEVENTF_UNICODE),
            _event(scan=unit, flags=KEYEVENTF_UNICODE | KEYEVENTF_KEYUP),
        ))
    if not events:
        return
    sent = _send_inputs(events)
    if sent == 0:
        raise DirectInputUnavailable("Windows ha rechazado la inserción Unicode directa.")
    if sent != len(events):
        raise RuntimeError("La inserción se interrumpió parcialmente; no se repetirá para evitar duplicados.")


def _clipboard_paste_fallback(text):
    try:
        import pyperclip
    except ImportError as exc:
        raise RuntimeError("El mecanismo alternativo de pegado no está disponible.") from exc
    try:
        previous = pyperclip.paste()
    except Exception:
        previous = None
    try:
        pyperclip.copy(text)
        events = [
            _event(vk=VK_CONTROL),
            _event(vk=VK_V),
            _event(vk=VK_V, flags=KEYEVENTF_KEYUP),
            _event(vk=VK_CONTROL, flags=KEYEVENTF_KEYUP),
        ]
        if _send_inputs(events) != len(events):
            raise RuntimeError("Windows no ha permitido pegar el texto corregido.")
        time.sleep(0.08)
    finally:
        if previous is not None:
            try:
                pyperclip.copy(previous)
            except Exception:
                pass


def _selection_is_unchanged(original_hwnd, original):
    auto = _uia()
    current = auto.GetFocusedControl()
    if current is None or current.NativeWindowHandle != original_hwnd:
        return False
    pattern = _get_text_pattern(current, auto)
    ranges = pattern.GetSelection() if pattern else []
    return bool(ranges and len(ranges) == 1 and ranges[0].GetText(-1) == original)


def replace_selection(original, corrected, original_hwnd):
    if original == corrected:
        return "unchanged"
    state = _com_initialize()
    try:
        if not _selection_is_unchanged(original_hwnd, original):
            raise RuntimeError("La ventana o selección ha cambiado; no se ha modificado el texto.")
        auto = _uia()
        current = auto.GetFocusedControl()
        _get_text_pattern(current, auto).GetSelection()[0].Select()
        time.sleep(0.025)
        try:
            _send_unicode(corrected)
            return "direct"
        except DirectInputUnavailable:
            if not _selection_is_unchanged(original_hwnd, original):
                raise RuntimeError("La selección ha cambiado; no se ha utilizado el portapapeles.")
            _clipboard_paste_fallback(corrected)
            return "clipboard_fallback"
    finally:
        _com_uninitialize(state)
