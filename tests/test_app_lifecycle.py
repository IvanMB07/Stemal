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

    controller = object()
    qt_app = FakeQtApp([])
    class FakeController:
        def __init__(self, app):
            qt_app.controller_ref = weakref.ref(controller)

    monkeypatch.setattr(app_module.sys, "platform", "win32")
    monkeypatch.setattr(app_module, "acquire_single_instance", lambda: True)
    monkeypatch.setattr(app_module, "QApplication", lambda argv: qt_app)
    monkeypatch.setattr(app_module, "StemalApp", FakeController)
    monkeypatch.setattr(app_module.sys, "exit", lambda code: None)

    app_module.main()
