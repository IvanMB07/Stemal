from __future__ import annotations
import ctypes
import ctypes.wintypes
import threading

MOD_ALT, MOD_CONTROL = 0x0001, 0x0002
VK_A = 0x41
class GlobalHotkey:
    def __init__(self, callback):
        self.callback = callback
        self.thread = None
        self.ready = threading.Event()
        self.error = None
    def start(self):
        self.thread = threading.Thread(target=self._run, daemon=True)
        self.thread.start()
        if not self.ready.wait(5):
            raise RuntimeError("No se pudo iniciar el atajo global.")
        if self.error:
            raise self.error
    def _run(self):
        user32 = ctypes.windll.user32
        if not user32.RegisterHotKey(None, 1, MOD_CONTROL | MOD_ALT, VK_A):
            self.error = RuntimeError("Ctrl+Alt+A no está disponible en este sistema.")
            self.ready.set()
            return
        self.ready.set()
        msg = ctypes.wintypes.MSG()
        while user32.GetMessageW(ctypes.byref(msg), None, 0, 0) > 0:
            if msg.message == 0x0312 and msg.wParam == 1:
                self.callback()
        user32.UnregisterHotKey(None, 1)
