import ctypes
import ctypes.wintypes

from stemal.hotkey import GlobalHotkey, HOTKEY_ID, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, VK_A, WM_HOTKEY


class FakeFunction:
    def __init__(self, result=1):
        self.result = result
        self.argtypes = None
        self.restype = None
        self.args = None

    def __call__(self, *args):
        self.args = args
        return self.result


class FakeUser32:
    def __init__(self, registered=True):
        self.RegisterHotKey = FakeFunction(int(registered))
        self.UnregisterHotKey = FakeFunction(1)


def install_fake_windows(monkeypatch, user32):
    monkeypatch.setattr("stemal.hotkey.sys.platform", "win32")
    monkeypatch.setattr(ctypes, "WinDLL", lambda *args, **kwargs: user32, raising=False)
    monkeypatch.setattr(ctypes, "get_last_error", lambda: 1409)


def test_registers_fixed_hotkey_on_qt_thread(monkeypatch):
    user32 = FakeUser32()
    install_fake_windows(monkeypatch, user32)
    hotkey = GlobalHotkey(lambda: None)
    hotkey.start()
    assert user32.RegisterHotKey.args[1:] == (
        HOTKEY_ID, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_A
    )
    hotkey.stop()
    assert user32.UnregisterHotKey.args == (None, HOTKEY_ID)


def test_registration_conflict_is_reported(monkeypatch):
    user32 = FakeUser32(registered=False)
    install_fake_windows(monkeypatch, user32)
    hotkey = GlobalHotkey(lambda: None)
    try:
        hotkey.start()
    except RuntimeError as exc:
        assert "ya está registrado" in str(exc)
    else:
        raise AssertionError("Expected registration conflict")


def test_native_event_filter_dispatches_wm_hotkey():
    calls = []
    hotkey = GlobalHotkey(lambda: calls.append("called"))
    message = ctypes.wintypes.MSG()
    message.message = WM_HOTKEY
    message.wParam = HOTKEY_ID
    address = ctypes.addressof(message)
    handled, result = hotkey.nativeEventFilter(
        b"windows_generic_MSG", address
    )
    assert (handled, result) == (True, 0)
    assert calls == ["called"]


def test_native_event_filter_ignores_other_messages():
    hotkey = GlobalHotkey(lambda: None)
    message = ctypes.wintypes.MSG()
    message.message = 0x0010
    handled, result = hotkey.nativeEventFilter(
        b"windows_generic_MSG", ctypes.addressof(message)
    )
    assert (handled, result) == (False, 0)
