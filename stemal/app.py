from __future__ import annotations
import os
import sys
import threading
from PySide6.QtCore import QObject, Signal
from PySide6.QtGui import QAction, QIcon, QKeyEvent, QPainter, QPixmap
from PySide6.QtSvg import QSvgRenderer
from PySide6.QtCore import Qt
from PySide6.QtWidgets import QApplication, QMenu, QSystemTrayIcon, QWidget, QWidgetAction, QVBoxLayout, QHBoxLayout, QLabel, QLineEdit, QPushButton, QCheckBox, QFileDialog, QStyle
from pathlib import Path
from .config import load_settings, save_settings, build_startup_command
from .correction import LocalCorrector
from .hotkey import GlobalHotkey, parse_hotkey
from .windows_text import capture_selection, replace_selection
from .instance import acquire_single_instance
from .diagnostics import diagnostic_path, log_event



_MODIFIER_NAMES = (
    (Qt.KeyboardModifier.ControlModifier, "ctrl"),
    (Qt.KeyboardModifier.AltModifier, "alt"),
    (Qt.KeyboardModifier.ShiftModifier, "shift"),
    (Qt.KeyboardModifier.MetaModifier, "win"),
)

_SPECIAL_KEYS = {
    Qt.Key.Key_Space: "space",
    Qt.Key.Key_Tab: "tab",
    Qt.Key.Key_Return: "enter",
    Qt.Key.Key_Enter: "enter",
    Qt.Key.Key_Escape: "esc",
    Qt.Key.Key_Backspace: "backspace",
    Qt.Key.Key_Delete: "delete",
    Qt.Key.Key_Insert: "insert",
    Qt.Key.Key_Home: "home",
    Qt.Key.Key_End: "end",
    Qt.Key.Key_PageUp: "pageup",
    Qt.Key.Key_PageDown: "pagedown",
    Qt.Key.Key_Up: "up",
    Qt.Key.Key_Down: "down",
    Qt.Key.Key_Left: "left",
    Qt.Key.Key_Right: "right",
}


def hotkey_from_qt_event(key, modifiers):
    """Convert one Qt key event into Stemal's stable hotkey syntax."""
    modifier_value = getattr(modifiers, "value", modifiers)
    modifier_bits = int(modifier_value)
    names = [name for flag, name in _MODIFIER_NAMES if modifier_bits & int(flag.value)]
    if 0x41 <= int(key) <= 0x5A:
        key_name = chr(int(key)).lower()
    elif 0x30 <= int(key) <= 0x39:
        key_name = chr(int(key))
    elif 0x01000030 <= int(key) <= 0x01000047:
        key_name = f"f{int(key) - 0x01000030 + 1}"
    else:
        key_name = _SPECIAL_KEYS.get(key)
    if not key_name:
        return None
    if not names:
        return None
    return "+".join([*names, key_name])


class HotkeyCaptureEdit(QLineEdit):
    """Capture a single shortcut chord without QKeySequenceEdit's AltGr parsing."""

    def __init__(self, value, parent=None):
        super().__init__(parent)
        self.setReadOnly(True)
        self.setFocusPolicy(Qt.FocusPolicy.StrongFocus)
        self.setPlaceholderText("Haz clic y pulsa una combinación…")
        self.set_hotkey(value)

    def set_hotkey(self, value):
        self._hotkey = value
        self.setText(" + ".join(part.upper() if len(part) == 1 or part.startswith("f") else part.title() for part in value.split("+")))

    def hotkey(self):
        return self._hotkey

    def keyPressEvent(self, event: QKeyEvent):
        if event.key() in (Qt.Key.Key_Control, Qt.Key.Key_Alt, Qt.Key.Key_Shift, Qt.Key.Key_Meta):
            return
        if event.key() == Qt.Key.Key_Backspace and not event.modifiers():
            self._hotkey = ""
            self.clear()
            return
        value = hotkey_from_qt_event(event.key(), event.modifiers())
        if value:
            self.set_hotkey(value)
        event.accept()


class Bridge(QObject):
    error = Signal(str)

class TraySettingsPanel(QWidget):
    """Compact settings embedded directly in the tray context menu."""

    def __init__(self, settings, save_callback, parent=None):
        super().__init__(parent)
        self._save_callback = save_callback
        self.setMinimumWidth(360)
        layout = QVBoxLayout(self)
        layout.setContentsMargins(12, 10, 12, 10)
        layout.setSpacing(7)

        layout.addWidget(QLabel("Atajo global"))
        self.hotkey = HotkeyCaptureEdit(settings.hotkey, self)
        layout.addWidget(self.hotkey)
        layout.addWidget(QLabel("Haz clic y pulsa una combinación con Ctrl, Alt, Shift o Windows."))

        layout.addWidget(QLabel("Modelo GGUF"))
        model_row = QHBoxLayout()
        self.model = QLineEdit(settings.model_path, self)
        self.model.setPlaceholderText("Selecciona el modelo GGUF…")
        browse = QPushButton("Examinar…", self)
        browse.clicked.connect(self._browse)
        model_row.addWidget(self.model, 1)
        model_row.addWidget(browse)
        layout.addLayout(model_row)

        self.startup = QCheckBox("Iniciar Stemal al iniciar Windows", self)
        self.startup.setChecked(settings.start_with_windows)
        layout.addWidget(self.startup)

        save = QPushButton("Guardar ajustes", self)
        save.clicked.connect(self._save)
        layout.addWidget(save)

    def _browse(self):
        path, _ = QFileDialog.getOpenFileName(
            self, "Seleccionar modelo GGUF", self.model.text(),
            "Modelos GGUF (*.gguf)"
        )
        if path:
            self.model.setText(path)

    def _save(self):
        self._save_callback(self)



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
        icon = app.style().standardIcon(QStyle.StandardPixmap.SP_ComputerIcon)
        if icon_path.is_file():
            renderer = QSvgRenderer(str(icon_path))
            if renderer.isValid():
                pixmap = QPixmap(renderer.defaultSize())
                pixmap.fill(Qt.GlobalColor.transparent)
                painter = QPainter(pixmap)
                renderer.render(painter)
                painter.end()
                rendered_icon = QIcon(pixmap)
                if not rendered_icon.isNull():
                    icon = rendered_icon
                    log_event("TRAY_ICON_LOADED", "source=svg_renderer")
                else:
                    log_event("TRAY_ICON_LOAD_FAILED", "rendered QPixmap produced a null QIcon")
            else:
                log_event("TRAY_ICON_LOAD_FAILED", f"invalid SVG: {icon_path}")
        else:
            log_event("TRAY_ICON_LOAD_FAILED", f"missing SVG: {icon_path}")
        app.setWindowIcon(icon)
        self.tray = QSystemTrayIcon(icon, app)
        menu = QMenu()
        settings_action = QWidgetAction(menu)
        self.settings_panel = TraySettingsPanel(self.settings, self.save_tray_settings, menu)
        settings_action.setDefaultWidget(self.settings_panel)
        menu.addAction(settings_action)
        menu.addSeparator()
        diagnostics_action = QAction("Abrir diagnóstico", menu)
        diagnostics_action.triggered.connect(self.open_diagnostics)
        quit_action = QAction("Salir", menu)
        quit_action.triggered.connect(app.quit)
        menu.addAction(diagnostics_action)
        menu.addAction(quit_action)
        self.tray.setContextMenu(menu)
        self.tray.setToolTip("Stemal · Corrección ortográfica local")
        self.tray.show()

        self.hotkey = GlobalHotkey(self.trigger, self.settings.hotkey, self.bridge.error.emit)
        app.installNativeEventFilter(self.hotkey)
        try:
            self.hotkey.start()
        except (OSError, RuntimeError, ValueError) as exc:
            log_event("HOTKEY_STARTUP_EXCEPTION", repr(exc))
            app.removeNativeEventFilter(self.hotkey)
            self.bridge.error.emit(f"No se pudo activar {self.settings.hotkey}: {exc}")
        app.aboutToQuit.connect(self.stop)
        self._apply_startup()
        log_event("APP_READY", f"hotkey={self.settings.hotkey} diagnostics={diagnostic_path()}")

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

    def _replace_hotkey(self, new_value):
        old_hotkey = self.hotkey
        self.app.removeNativeEventFilter(old_hotkey)
        old_hotkey.stop()
        replacement = GlobalHotkey(self.trigger, new_value, self.bridge.error.emit)
        self.app.installNativeEventFilter(replacement)
        try:
            replacement.start()
        except (OSError, RuntimeError, ValueError):
            self.app.removeNativeEventFilter(replacement)
            replacement.stop()
            restored = GlobalHotkey(self.trigger, old_hotkey.hotkey, self.bridge.error.emit)
            self.app.installNativeEventFilter(restored)
            try:
                restored.start()
            except Exception as rollback_error:
                self.app.removeNativeEventFilter(restored)
                log_event("HOTKEY_ROLLBACK_FAILED", repr(rollback_error))
                self.bridge.error.emit("No se pudo registrar el nuevo atajo ni recuperar el anterior. Reinicia Stemal.")
                return False
            self.hotkey = restored
            return False
        self.hotkey = replacement
        return True

    def _apply_startup(self):
        try:
            import winreg
            key = winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Run", 0, winreg.KEY_SET_VALUE)
            if self.settings.start_with_windows:
                runner = Path(__file__).resolve().parent.parent / "run_stemal.py"
                command = build_startup_command(sys.executable, str(runner), getattr(sys, "frozen", False))
                winreg.SetValueEx(key, "Stemal", 0, winreg.REG_SZ, command)
            else:
                try:
                    winreg.DeleteValue(key, "Stemal")
                except FileNotFoundError:
                    pass
            winreg.CloseKey(key)
        except OSError as exc:
            log_event("WINDOWS_STARTUP_CONFIG_FAILED", repr(exc))
            self.bridge.error.emit(f"No se pudo actualizar el inicio con Windows: {exc}")

    def save_tray_settings(self, panel):
        try:
            _, _, normalized = parse_hotkey(panel.hotkey.hotkey())
        except ValueError as exc:
            self.bridge.error.emit(f"Atajo no válido: {exc}")
            return

        candidate = load_settings()
        candidate.hotkey = normalized
        candidate.model_path = panel.model.text().strip()
        candidate.start_with_windows = panel.startup.isChecked()

        if candidate.hotkey != self.settings.hotkey:
            if not self._replace_hotkey(candidate.hotkey):
                self.bridge.error.emit(
                    f"No se ha podido registrar {candidate.hotkey}. Se conserva el atajo anterior."
                )
                panel.hotkey.set_hotkey(self.settings.hotkey)
                return

        model_changed = candidate.model_path != self.settings.model_path
        self.settings = candidate
        save_settings(self.settings)
        if model_changed:
            self.corrector = None
        self._apply_startup()
        log_event("SETTINGS_SAVED", f"hotkey={self.settings.hotkey} model_configured={bool(self.settings.model_path)}")
        self.tray.showMessage(
            "Stemal", "Ajustes guardados", QSystemTrayIcon.MessageIcon.Information, 1800
        )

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
