import weakref

from stemal import app as app_module


def test_main_keeps_application_controller_alive_during_event_loop(monkeypatch):
    class FakeQtApp:
        def __init__(self, argv):
            self.controller_ref = None

        def setQuitOnLastWindowClosed(self, value):
            assert value is False

        def exec(self):
            assert self.controller_ref is not None
            assert self.controller_ref() is not None
            return 0

    qt_app = FakeQtApp([])
    class FakeController:
        def __init__(self, app):
            qt_app.controller_ref = weakref.ref(self)

    monkeypatch.setattr(app_module.sys, "platform", "win32")
    monkeypatch.setattr(app_module, "acquire_single_instance", lambda: True)
    monkeypatch.setattr(app_module, "QApplication", lambda argv: qt_app)
    monkeypatch.setattr(app_module, "StemalApp", FakeController)
    monkeypatch.setattr(app_module.sys, "exit", lambda code: None)

    app_module.main()


def test_second_instance_exits_before_creating_qt_app(monkeypatch):
    class ShouldNotStart:
        def __init__(self, argv):
            raise AssertionError("Qt must not start for a duplicate process")

    monkeypatch.setattr(app_module.sys, "platform", "win32")
    monkeypatch.setattr(app_module, "acquire_single_instance", lambda: False)
    monkeypatch.setattr(app_module, "QApplication", ShouldNotStart)
    monkeypatch.setattr(app_module.sys, "exit", lambda code: None)

    assert app_module.main() is None
