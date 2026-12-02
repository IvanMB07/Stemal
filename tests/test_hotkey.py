import ctypes
import threading

from stemal.hotkey import GlobalHotkey, WM_HOTKEY


class FakeWinFunction:
    """Callable Win32 API double that supports ctypes function attributes."""

    def __init__(self, callback):
        self.callback = callback
        self.argtypes = None
        self.restype = None

    def __call__(self, *args):
        return self.callback(*args)


class FakeUser32:
    def __init__(self, registered=True, messages=None):
        self.registered = registered
        self.messages = list(messages or [])
        self.register_args = None
        self.unregistered = False

        # ctypes.WinDLL exposes function objects with writable argtypes/restype.
        # Model that interface rather than using bound Python methods directly.
        self.PeekMessageW = FakeWinFunction(self._peek_message)
        self.RegisterHotKey = FakeWinFunction(self._register_hotkey)
        self.GetMessageW = FakeWinFunction(self._get_message)
        self.UnregisterHotKey = FakeWinFunction(self._unregister_hotkey)

    def _peek_message(self, *args):
        return 0

    def _register_hotkey(self, *args):
        self.register_args = args
        return int(self.registered)

    def _get_message(self, msg_ptr, *args):
        if not self.messages:
            return 0
        message, wparam = self.messages.pop(0)
        msg_ptr._obj.message = message
        msg_ptr._obj.wParam = wparam
        return 1

    def _unregister_hotkey(self, *args):
        self.unregistered = True
        return 1


def fake_win_dll(monkeypatch, user32):
    monkeypatch.setattr(ctypes, "WinDLL", lambda *args, **kwargs: user32, raising=False)
    monkeypatch.setattr(ctypes, "get_last_error", lambda: 1409)


def test_hotkey_registers_and_dispatches_callback(monkeypatch):
    user32 = FakeUser32(messages=[(WM_HOTKEY, 1)])
    fake_win_dll(monkeypatch, user32)
    calls = []
    hotkey = GlobalHotkey(lambda: calls.append("called"))
    hotkey._run()
    assert hotkey.ready.is_set()
    assert hotkey.error is None
    assert calls == ["called"]
    assert user32.register_args is not None
    assert user32.unregistered is True


def test_hotkey_registration_conflict_is_reported(monkeypatch):
    user32 = FakeUser32(registered=False)
    fake_win_dll(monkeypatch, user32)
    hotkey = GlobalHotkey(lambda: None)
    hotkey._run()
    assert hotkey.ready.is_set()
    assert "ya está registrado" in str(hotkey.error)


def test_hotkey_callback_exception_does_not_kill_message_loop(monkeypatch):
    user32 = FakeUser32(messages=[(WM_HOTKEY, 1), (WM_HOTKEY, 1)])
    fake_win_dll(monkeypatch, user32)
    calls = []

    def callback():
        calls.append(1)
        if len(calls) == 1:
            raise RuntimeError("expected")

    hotkey = GlobalHotkey(callback)
    hotkey._run()
    assert len(calls) == 2
    assert hotkey.error is None


def test_start_surfaces_thread_registration_error(monkeypatch):
    hotkey = GlobalHotkey(lambda: None)
    hotkey._run = lambda: (
        setattr(hotkey, "error", RuntimeError("registration failed")),
        hotkey.ready.set(),
    )
    monkeypatch.setattr(
        threading,
        "Thread",
        lambda **kwargs: type(
            "T",
            (),
            {
                "start": lambda self: kwargs["target"](),
                "is_alive": lambda self: False,
            },
        )(),
    )
    try:
        hotkey.start()
    except RuntimeError as exc:
        assert "registration failed" in str(exc)
    else:
        raise AssertionError("Expected registration error")
