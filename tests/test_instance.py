import ctypes

from stemal import instance


class FakeFunction:
    def __init__(self, callback):
        self.callback = callback
        self.argtypes = None
        self.restype = None

    def __call__(self, *args):
        return self.callback(*args)


class FakeKernel32:
    def __init__(self, handle=123):
        self.handle = handle
        self.closed = []
        self.CreateMutexW = FakeFunction(lambda *args: self.handle)
        self.CloseHandle = FakeFunction(lambda handle: self.closed.append(handle))


def test_first_process_keeps_mutex_handle(monkeypatch):
    monkeypatch.setattr(instance, "_MUTEX_HANDLE", None)
    kernel = FakeKernel32()
    assert instance.acquire_single_instance(kernel, lambda: 0) is True
    assert instance._MUTEX_HANDLE == 123
    assert kernel.closed == []


def test_second_process_closes_duplicate_mutex_handle(monkeypatch):
    monkeypatch.setattr(instance, "_MUTEX_HANDLE", None)
    kernel = FakeKernel32(handle=456)
    assert instance.acquire_single_instance(kernel, lambda: 183) is False
    assert kernel.closed == [456]
    assert instance._MUTEX_HANDLE is None


def test_mutex_creation_failure_raises_os_error(monkeypatch):
    monkeypatch.setattr(instance, "_MUTEX_HANDLE", None)
    kernel = FakeKernel32(handle=None)
    try:
        instance.acquire_single_instance(kernel, lambda: 5)
    except OSError:
        pass
    else:
        raise AssertionError("Expected Win32 mutex creation failure")


def test_existing_handle_means_current_process_already_owns_guard(monkeypatch):
    monkeypatch.setattr(instance, "_MUTEX_HANDLE", 789)
    assert instance.acquire_single_instance() is True
