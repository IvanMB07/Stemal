from __future__ import annotations

import ctypes
import ctypes.wintypes
import threading

MOD_ALT, MOD_CONTROL = 0x0001, 0x0002
VK_A = 0x41
WM_HOTKEY = 0x0312
WM_QUIT = 0x0012


class GlobalHotkey:
    """Owns the Ctrl+Alt+A registration and message loop on one thread."""

    def __init__(self, callback):
        self.callback = callback
        self.thread = None
        self.ready = threading.Event()
        self.error = None
        self._user32 = None

    def start(self):
        if self.thread and self.thread.is_alive():
            return
        self.thread = threading.Thread(target=self._run, name="StemalHotkey", daemon=True)
        self.thread.start()
        if not self.ready.wait(5):
            raise RuntimeError("Windows no confirmó el registro del atajo Ctrl+Alt+A en 5 segundos.")
        if self.error:
            raise RuntimeError(f"No se pudo activar Ctrl+Alt+A: {self.error}") from self.error

    def _run(self):
        try:
            user32 = ctypes.WinDLL("user32", use_last_error=True)
            self._user32 = user32
            user32.PeekMessageW.argtypes = (
                ctypes.POINTER(ctypes.wintypes.MSG), ctypes.c_void_p,
                ctypes.wintypes.UINT, ctypes.wintypes.UINT, ctypes.wintypes.UINT,
            )
            user32.PeekMessageW.restype = ctypes.wintypes.BOOL
            user32.RegisterHotKey.argtypes = (
                ctypes.c_void_p, ctypes.c_int, ctypes.c_uint, ctypes.c_uint,
            )
            user32.RegisterHotKey.restype = ctypes.wintypes.BOOL
            user32.GetMessageW.argtypes = (
                ctypes.POINTER(ctypes.wintypes.MSG), ctypes.c_void_p,
                ctypes.wintypes.UINT, ctypes.wintypes.UINT,
            )
            user32.GetMessageW.restype = ctypes.c_int
            user32.UnregisterHotKey.argtypes = (ctypes.c_void_p, ctypes.c_int)
            user32.UnregisterHotKey.restype = ctypes.wintypes.BOOL

            # Force creation of this thread's message queue before registration.
            msg = ctypes.wintypes.MSG()
            user32.PeekMessageW(ctypes.byref(msg), None, 0, 0, 0)

            if not user32.RegisterHotKey(None, 1, MOD_CONTROL | MOD_ALT, VK_A):
                code = ctypes.get_last_error()
                if code == 1409:
                    raise RuntimeError("Ctrl+Alt+A ya está registrado por otra aplicación.")
                raise OSError(code, "RegisterHotKey ha fallado.")

            self.ready.set()
            while True:
                result = user32.GetMessageW(ctypes.byref(msg), None, 0, 0)
                if result == -1:
                    raise OSError(ctypes.get_last_error(), "GetMessageW ha fallado.")
                if result == 0:
                    break
                if msg.message == WM_HOTKEY and msg.wParam == 1:
                    try:
                        self.callback()
                    except Exception:
                        # Keep the native message loop alive; application errors
                        # are reported by the processing worker.
                        continue
        except Exception as exc:
            self.error = exc
            self.ready.set()
        finally:
            if self._user32 is not None:
                try:
                    self._user32.UnregisterHotKey(None, 1)
                except Exception:
                    pass

    def stop(self):
        if self.thread and self.thread.is_alive() and self._user32 is not None:
            thread_id = self.thread.ident
            if thread_id:
                ctypes.windll.user32.PostThreadMessageW(thread_id, WM_QUIT, 0, 0)
