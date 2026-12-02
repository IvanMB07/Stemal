from __future__ import annotations
import os
import sys
import threading
from PySide6.QtCore import QObject, Signal
from PySide6.QtGui import QAction, QIcon
from PySide6.QtWidgets import QApplication, QMenu, QSystemTrayIcon, QDialog, QVBoxLayout, QLabel, QLineEdit, QPushButton, QCheckBox, QFileDialog, QStyle
from pathlib import Path
from .config import load_settings, save_settings, build_startup_command
from .correction import LocalCorrector
from .hotkey import GlobalHotkey
from .windows_text import capture_selection, replace_selection
from .instance import acquire_single_instance
from .diagnostics import diagnostic_path, log_event

class Bridge(QObject):
    error = Signal(str)

class SettingsDialog(QDialog):
    def __init__(self, settings, parent=None):
        super().__init__(parent)
        self.setWindowTitle("Stemal · Ajustes")
        self.setMinimumWidth(440)
        layout = QVBoxLayout(self)
        layout.addWidget(QLabel("Atajo global"))
        self.hotkey = QLineEdit(settings.hotkey)
        self.hotkey.setReadOnly(True)
        layout.addWidget(self.hotkey)
        layout.addWidget(QLabel("Ruta del modelo GGUF"))
        self.model = QLineEdit(settings.model_path)
        browse = QPushButton("Seleccionar modelo…")
        browse.clicked.connect(self._browse)
        layout.addWidget(self.model)
        layout.addWidget(browse)
        self.startup = QCheckBox("Iniciar Stemal al iniciar Windows")
        self.startup.setChecked(settings.start_with_windows)
        layout.addWidget(self.startup)
        save = QPushButton("Guardar")
        save.clicked.connect(self.accept)
        layout.addWidget(save)
    def _browse(self):
        path, _ = QFileDialog.getOpenFileName(self, "Seleccionar modelo GGUF", "", "Modelos GGUF (*.gguf)")
        if path: self.model.setText(path)
    def values(self, old):
        old.model_path = self.model.text().strip()
        old.start_with_windows = self.startup.isChecked()
        return old

class StemalApp:
    def __init__(self, app):
        self.app = app
        log_event("APP_INITIALIZING", f"frozen={getattr(sys, 'frozen', False)} python={sys.version.split()[0]}")
        self.settings = load_settings()
        self.corrector = None
        self._work_lock = threading.Lock()
        self.bridge = Bridge()
        self.bridge.error.connect(self.show_error)
        icon_path = Path(__file__).resolve().parent / "assets" / "stemal.svg"
        icon = QIcon(str(icon_path)) if icon_path.is_file() else app.style().standardIcon(QStyle.StandardPixmap.SP_ComputerIcon)
        app.setWindowIcon(icon)
        self.tray = QSystemTrayIcon(icon, app)
        menu = QMenu()
        settings_action = QAction("Ajustes", menu)
        settings_action.triggered.connect(self.open_settings)
        diagnostics_action = QAction("Abrir diagnóstico", menu)
        diagnostics_action.triggered.connect(self.open_diagnostics)
        quit_action = QAction("Salir", menu)
        quit_action.triggered.connect(app.quit)
        menu.addAction(settings_action)
        menu.addAction(diagnostics_action)
        menu.addSeparator()
        menu.addAction(quit_action)
        self.tray.setContextMenu(menu)
        self.tray.setToolTip("Stemal · Corrección ortográfica local")
        self.tray.show()

        self.hotkey = GlobalHotkey(self.trigger, self.bridge.error.emit)
        app.installNativeEventFilter(self.hotkey)
        try:
            self.hotkey.start()
        except (OSError, RuntimeError) as exc:
            log_event("HOTKEY_STARTUP_EXCEPTION", repr(exc))
            app.removeNativeEventFilter(self.hotkey)
            self.bridge.error.emit(f"No se pudo activar Ctrl+Alt+A: {exc}")
        app.aboutToQuit.connect(self.stop)
        self._apply_startup()
        log_event("APP_READY", f"diagnostics={diagnostic_path()}")

    def open_diagnostics(self):
        path = diagnostic_path()
        log_event("DIAGNOSTICS_OPENED")
        try:
            os.startfile(str(path))
        except OSError as exc:
            self.bridge.error.emit(f"No se pudo abrir el diagnóstico: {exc}. Ruta: {path}")

    def stop(self):
        log_event("APP_SHUTTING_DOWN")
        try:
            self.hotkey.stop()
        finally:
            self.app.removeNativeEventFilter(self.hotkey)

    def _apply_startup(self):
        try:
            import winreg
            key = winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Run", 0, winreg.KEY_SET_VALUE)
            if self.settings.start_with_windows:
                runner = Path(__file__).resolve().parent.parent / "run_stemal.py"
                command = build_startup_command(sys.executable, str(runner), getattr(sys, "frozen", False))
                winreg.SetValueEx(key, "Stemal", 0, winreg.REG_SZ, command)
            else:
                try: winreg.DeleteValue(key, "Stemal")
                except FileNotFoundError: pass
            winreg.CloseKey(key)
        except OSError as exc:
            log_event("WINDOWS_STARTUP_CONFIG_FAILED", repr(exc))
            self.bridge.error.emit(f"No se pudo actualizar el inicio con Windows: {exc}")

    def open_settings(self):
        dialog = SettingsDialog(self.settings)
        if dialog.exec():
            self.settings = dialog.values(self.settings)
            save_settings(self.settings)
            self.corrector = None
            self._apply_startup()

    def trigger(self):
        log_event("PROCESS_TRIGGERED")
        if not self._work_lock.acquire(blocking=False):
            log_event("PROCESS_SKIPPED", "another operation is running")
            return
        try:
            threading.Thread(target=self._process, daemon=True).start()
            log_event("PROCESS_THREAD_STARTED")
        except Exception as exc:
            self._work_lock.release()
            log_event("PROCESS_THREAD_START_FAILED", repr(exc))
            self.bridge.error.emit(f"No se ha podido iniciar el proceso de corrección: {exc}")

    def _process(self):
        stage = "CAPTURE_BEGIN"
        log_event(stage)
        try:
            control, original, capture_method = capture_selection()
            log_event("CAPTURE_OK", f"characters={len(original)} method={capture_method}")
            stage = "MODEL_LOAD_BEGIN"
            log_event(stage)
            if self.corrector is None:
                if not self.settings.model_path:
                    raise RuntimeError("Configura primero la ruta del modelo GGUF en Ajustes.")
                self.corrector = LocalCorrector(self.settings.model_path)
            log_event("MODEL_LOAD_OK")
            stage = "CORRECTION_BEGIN"
            log_event(stage)
            corrected = self.corrector.correct(original)
            log_event("CORRECTION_OK", f"changed={corrected != original} characters={len(corrected)}")
            stage = "REPLACEMENT_BEGIN"
            log_event(stage)
            result = replace_selection(original, corrected, control, capture_method)
            log_event("REPLACEMENT_OK", f"method={result}")
        except Exception as exc:
            log_event(f"{stage}_FAILED", repr(exc))
            self.bridge.error.emit(f"Error durante {stage.lower().replace('_', ' ')}: {exc}")
        finally:
            self._work_lock.release()

    def show_error(self, message):
        log_event("TRAY_ERROR_SHOWN", message)
        self.tray.showMessage("Stemal", message, QSystemTrayIcon.MessageIcon.Warning, 6000)

def main():
    if sys.platform != "win32":
        raise SystemExit("Stemal solo está disponible en Windows.")
    log_event("PROCESS_STARTED", f"executable={sys.executable}")
    if not acquire_single_instance():
        log_event("SECOND_INSTANCE_EXIT")
        return
    app = QApplication(sys.argv)
    app.setQuitOnLastWindowClosed(False)
    stemal = StemalApp(app)
    sys.exit(app.exec())
