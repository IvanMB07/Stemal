from pathlib import Path

from stemal.diagnostics import diagnostic_path, log_event


def test_diagnostic_log_records_stage_without_user_text(tmp_path, monkeypatch):
    monkeypatch.setenv("LOCALAPPDATA", str(tmp_path))
    log_event("HOTKEY_RECEIVED")
    path = diagnostic_path()
    assert path.exists()
    assert "HOTKEY_RECEIVED" in path.read_text(encoding="utf-8")
    assert "selected" not in path.read_text(encoding="utf-8").lower()
