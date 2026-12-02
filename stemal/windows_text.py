"""Windows UI Automation capture with direct Unicode insertion and guarded clipboard fallback."""
from __future__ import annotations
import ctypes
import time
from ctypes import wintypes

INPUT_KEYBOARD = 1
KEYEVENTF_UNICODE = 0x0004
KEYEVENTF_KEYUP = 0x0002
VK_CONTROL, VK_V, VK_C = 0x11, 0x56, 0x43
CLIPBOARD_GRACE_SECONDS = 0.05
CLIPBOARD_POLL_INTERVAL = 0.015
CLIPBOARD_MAX_POLLS = 40
HOTKEY_SETTLE_SECONDS = 0.08
MODIFIER_RELEASE_TIMEOUT = 0.20
VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN = 0x10, 0x12, 0x5B, 0x5C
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


def _foreground_window():
    user32 = ctypes.WinDLL("user32", use_last_error=True)
    user32.GetForegroundWindow.argtypes = ()
    user32.GetForegroundWindow.restype = wintypes.HWND
    return int(user32.GetForegroundWindow() or 0)


def _is_terminal_window(hwnd):
    """Detect common terminal classes/processes; fail closed if identity is unknown."""
    if not hwnd:
        return True
    user32 = ctypes.WinDLL("user32", use_last_error=True)
    user32.GetClassNameW.argtypes = (wintypes.HWND, wintypes.LPWSTR, ctypes.c_int)
    user32.GetClassNameW.restype = ctypes.c_int
    user32.GetWindowThreadProcessId.argtypes = (wintypes.HWND, ctypes.POINTER(wintypes.DWORD))
    user32.GetWindowThreadProcessId.restype = wintypes.DWORD
    name = ctypes.create_unicode_buffer(256)
    if not user32.GetClassNameW(hwnd, name, len(name)):
        return True
    class_name = name.value.casefold()
    terminal_classes = (
        "consolewindowclass", "cascadiahostingwindowclass", "cascadia",
        "windows.ui.core.corewindow", "mintty", "vte",
    )
    if any(token in class_name for token in terminal_classes):
        return True

    # Ctrl+C can interrupt a running shell process. Inspect the owning process
    # rather than assuming every non-console window class is safe.
    pid = wintypes.DWORD()
    user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
    if not pid.value:
        return True
    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel32.OpenProcess.argtypes = (wintypes.DWORD, wintypes.BOOL, wintypes.DWORD)
    kernel32.OpenProcess.restype = wintypes.HANDLE
    kernel32.CloseHandle.argtypes = (wintypes.HANDLE,)
    kernel32.CloseHandle.restype = wintypes.BOOL
    process = kernel32.OpenProcess(0x1000, False, pid.value)  # PROCESS_QUERY_LIMITED_INFORMATION
    if not process:
        return True
    try:
        query = kernel32.QueryFullProcessImageNameW
        query.argtypes = (wintypes.HANDLE, wintypes.DWORD, wintypes.LPWSTR, ctypes.POINTER(wintypes.DWORD))
        query.restype = wintypes.BOOL
        buffer = ctypes.create_unicode_buffer(32768)
        size = wintypes.DWORD(len(buffer))
        if not query(process, 0, buffer, ctypes.byref(size)):
            return True
        executable = buffer.value.rsplit(chr(92), 1)[-1].casefold()
        terminals = {
            "cmd.exe", "powershell.exe", "pwsh.exe", "windowsterminal.exe",
            "conhost.exe", "wt.exe", "mintty.exe", "bash.exe", "wsl.exe",
            "ubuntu.exe", "debian.exe", "alacritty.exe", "wezterm-gui.exe",
            "windowsterminal.exe", "putty.exe",
        }
        return executable in terminals
    finally:
        kernel32.CloseHandle(process)


def _key_is_down(vk):
    user32 = ctypes.WinDLL("user32", use_last_error=True)
    user32.GetAsyncKeyState.argtypes = (ctypes.c_int,)
    user32.GetAsyncKeyState.restype = ctypes.c_short
    return bool(user32.GetAsyncKeyState(vk) & 0x8000)


def _send_copy_chord(terminal=False):
    # The global shortcut itself is Ctrl+Alt+A. WM_HOTKEY may arrive before
    # the physical Alt key-up, so wait briefly and then explicitly release
    # any conflicting physical modifiers before injecting Ctrl+C.
    conflicting = (VK_MENU, VK_LWIN, VK_RWIN) if terminal else (
        VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN
    )
    deadline = time.monotonic() + MODIFIER_RELEASE_TIMEOUT
    while time.monotonic() < deadline and any(_key_is_down(key) for key in conflicting):
        time.sleep(0.01)

    events = []
    for key in conflicting:
        if _key_is_down(key):
            events.append(_event(vk=key, flags=KEYEVENTF_KEYUP))

    events.append(_event(vk=VK_CONTROL))
    if terminal:
        events.append(_event(vk=VK_SHIFT))
    events.extend((_event(vk=VK_C), _event(vk=VK_C, flags=KEYEVENTF_KEYUP)))
    if terminal:
        events.append(_event(vk=VK_SHIFT, flags=KEYEVENTF_KEYUP))
    events.append(_event(vk=VK_CONTROL, flags=KEYEVENTF_KEYUP))
    if _send_inputs(events) != len(events):
        raise RuntimeError("Windows no ha podido enviar el atajo de copia.")


def _clipboard_text():
    try:
        import pyperclip
        return pyperclip.paste()
    except Exception:
        return ""


def _clipboard_set(text):
    try:
        import pyperclip
        pyperclip.copy(text)
    except Exception as exc:
        raise RuntimeError("No se ha podido acceder al portapapeles de Windows.") from exc


def _copy_selection_via_clipboard(hwnd, expected=None):
    """Copy the current selection, returning its text while restoring prior clipboard text."""
    if _foreground_window() != hwnd:
        raise RuntimeError("La ventana de destino ha cambiado; no se ha leído el portapapeles.")
    terminal = _is_terminal_window(hwnd)
    previous = _clipboard_text()
    try:
        if not terminal:
            _clipboard_set("")
        # Let the target process the hotkey and restore its normal modifier state.
        time.sleep(HOTKEY_SETTLE_SECONDS)
        _send_copy_chord(terminal=terminal)
        time.sleep(CLIPBOARD_GRACE_SECONDS)
        copied = ""
        for _ in range(CLIPBOARD_MAX_POLLS):
            time.sleep(CLIPBOARD_POLL_INTERVAL)
            current = _clipboard_text()
            if current and (terminal is False or current != previous):
                copied = current
                break
        if not copied:
            raise RuntimeError("La aplicación no ha proporcionado el texto seleccionado al copiar.")
        if expected is not None and copied != expected:
            raise RuntimeError("La selección ha cambiado; no se modificará el texto.")
        return copied
    finally:
        _clipboard_set(previous)


def capture_selection():
    try:
        state = _com_initialize()
    except Exception:
        state = None
    if state is not None:
        try:
            auto = _uia()
            control = auto.GetFocusedControl()
            if control is not None:
                hwnd = int(control.NativeWindowHandle or _foreground_window())
                try:
                    pattern = _get_text_pattern(control, auto)
                    ranges = pattern.GetSelection() if pattern else []
                    if ranges and len(ranges) == 1:
                        selected = ranges[0].GetText(-1)
                        if selected:
                            if len(selected) >= 50000:
                                raise RuntimeError("La selección es demasiado extensa.")
                            return hwnd, selected, "uia"
                except Exception:
                    # UIA is best-effort; many Electron/Qt controls do not expose TextPattern.
                    pass
        except Exception:
            # COM/UIA initialization failure also falls through to clipboard capture.
            pass
        finally:
            _com_uninitialize(state)

    hwnd = _foreground_window()
    if not hwnd:
        raise RuntimeError("No se ha encontrado la ventana de destino.")
    selected = _copy_selection_via_clipboard(hwnd)
    if not selected:
        raise RuntimeError("Selecciona primero el texto que quieres corregir.")
    if len(selected) >= 50000:
        raise RuntimeError("La selección es demasiado extensa.")
    return hwnd, selected, "clipboard"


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


def _paste_clipboard_text(text):
    previous = _clipboard_text()
    try:
        _clipboard_set(text)
        events = [
            _event(vk=VK_CONTROL), _event(vk=VK_V),
            _event(vk=VK_V, flags=KEYEVENTF_KEYUP),
            _event(vk=VK_CONTROL, flags=KEYEVENTF_KEYUP),
        ]
        if _send_inputs(events) != len(events):
            raise RuntimeError("Windows no ha permitido pegar el texto corregido.")
        time.sleep(0.08)
    finally:
        _clipboard_set(previous)


def replace_selection(original, corrected, original_hwnd, capture_method="uia"):
    if original == corrected:
        return "unchanged"
    if capture_method == "clipboard":
        # Re-copy and compare immediately before replacement to ensure the
        # original app/window still owns the same selection.
        _copy_selection_via_clipboard(original_hwnd, expected=original)
        _paste_clipboard_text(corrected)
        return "clipboard_capture_and_paste"

    # UIA selection identity is not consistently exposed by Chromium/Electron
    # controls. If the direct path cannot verify the same selection, re-copy it
    # and compare the exact text before using the explicitly permitted paste fallback.
    state = _com_initialize()
    try:
        try:
            unchanged = _selection_is_unchanged(original_hwnd, original)
        except Exception:
            unchanged = False

        if not unchanged:
            _copy_selection_via_clipboard(original_hwnd, expected=original)
            _paste_clipboard_text(corrected)
            return "clipboard_capture_and_paste_fallback"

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
