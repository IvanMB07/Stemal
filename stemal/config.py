from __future__ import annotations
import json
import os
from dataclasses import asdict, dataclass
from pathlib import Path

APP_DIR = Path(os.environ.get("APPDATA", Path.home())) / "Stemal"
CONFIG_PATH = APP_DIR / "settings.json"

@dataclass
class Settings:
    hotkey: str = "ctrl+alt+a"
    model_path: str = ""
    start_with_windows: bool = True

def load_settings() -> Settings:
    try:
        raw = json.loads(CONFIG_PATH.read_text(encoding="utf-8"))
        return Settings(hotkey=str(raw.get("hotkey", "ctrl+alt+a")), model_path=str(raw.get("model_path", "")), start_with_windows=bool(raw.get("start_with_windows", True)))
    except (OSError, ValueError, TypeError):
        return Settings()

def save_settings(settings: Settings) -> None:
    APP_DIR.mkdir(parents=True, exist_ok=True)
    temporary = CONFIG_PATH.with_suffix(".tmp")
    temporary.write_text(json.dumps(asdict(settings), ensure_ascii=False, indent=2), encoding="utf-8")
    temporary.replace(CONFIG_PATH)
