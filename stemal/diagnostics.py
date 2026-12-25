"""Local, privacy-preserving diagnostic log. Never log selected or corrected text."""
from __future__ import annotations

import os
import threading
from datetime import datetime
from pathlib import Path

_LOCK = threading.Lock()
_MAX_BYTES = 512 * 1024


def diagnostic_path() -> Path:
    base = Path(os.environ.get("LOCALAPPDATA") or (Path.home() / "AppData" / "Local"))
    return base / "Stemal" / "diagnostics.log"


def log_event(stage: str, detail: str | None = None) -> None:
    path = diagnostic_path()
    try:
        with _LOCK:
            path.parent.mkdir(parents=True, exist_ok=True)
            if path.exists() and path.stat().st_size > _MAX_BYTES:
                backup = path.with_suffix(".log.old")
                try:
                    backup.unlink(missing_ok=True)
                    path.replace(backup)
                except OSError:
                    path.write_text("", encoding="utf-8")
            timestamp = datetime.now().astimezone().isoformat(timespec="seconds")
            line = f"{timestamp} | {stage}"
            if detail:
                # Callers must pass stage/error metadata only, never user text.
                line += f" | {detail.replace(chr(10), ' ')[:1200]}"
            with path.open("a", encoding="utf-8") as stream:
                stream.write(line + "\n")
    except OSError:
        # Diagnostics must not prevent the application from working.
        pass
