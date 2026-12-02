"""Windows named-mutex guard for a single Stemal process."""
from __future__ import annotations

import ctypes

_MUTEX_NAME = "Local\\Stemal.SingleInstance"
_ERROR_ALREADY_EXISTS = 183
_MUTEX_HANDLE = None


def acquire_single_instance(kernel32=None, last_error=None) -> bool:
    """Return True for the first process; False when another instance exists.

    The mutex handle is intentionally retained for the process lifetime.
    Optional API arguments make the Win32 boundary unit-testable off Windows.
    """
    global _MUTEX_HANDLE
    if _MUTEX_HANDLE is not None:
        return True

    if kernel32 is None:
        if not hasattr(ctypes, "WinDLL"):
            raise OSError("El control de instancia única requiere Windows.")
        kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    if last_error is None:
        last_error = ctypes.get_last_error

    create_mutex = kernel32.CreateMutexW
    create_mutex.argtypes = (ctypes.c_void_p, ctypes.c_bool, ctypes.c_wchar_p)
    create_mutex.restype = ctypes.c_void_p
    handle = create_mutex(None, False, _MUTEX_NAME)
    if not handle:
        code = last_error()
        raise OSError(code, "No se pudo crear el mutex de instancia única.")

    if last_error() == _ERROR_ALREADY_EXISTS:
        kernel32.CloseHandle(handle)
        return False

    _MUTEX_HANDLE = handle
    return True
