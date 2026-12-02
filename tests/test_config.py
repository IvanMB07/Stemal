from stemal.config import Settings,load_settings,save_settings

def test_defaults():
    s=Settings(); assert s.hotkey=="ctrl+alt+a" and s.start_with_windows is True and s.model_path==""

def test_config_round_trip(tmp_path,monkeypatch):
    import stemal.config as c
    monkeypatch.setattr(c,"APP_DIR",tmp_path); monkeypatch.setattr(c,"CONFIG_PATH",tmp_path/"settings.json")
    expected=Settings(model_path="C:/models/test.gguf",start_with_windows=False); save_settings(expected)
    assert load_settings()==expected

def test_invalid_json_uses_defaults(tmp_path,monkeypatch):
    import stemal.config as c
    monkeypatch.setattr(c,"CONFIG_PATH",tmp_path/"settings.json"); c.CONFIG_PATH.write_text("{",encoding="utf-8")
    assert load_settings()==Settings()


def test_source_startup_command_uses_pythonw_and_absolute_script(tmp_path):
    from stemal.config import build_startup_command
    python = tmp_path / "python.exe"
    pythonw = tmp_path / "pythonw.exe"
    script = tmp_path / "run_stemal.py"
    python.touch()
    pythonw.touch()
    script.touch()
    command = build_startup_command(str(python), str(script), False)
    assert str(pythonw) in command
    assert str(script) in command
    assert "-m stemal" not in command

def test_frozen_startup_command_points_to_executable(tmp_path):
    from stemal.config import build_startup_command
    exe = tmp_path / "Stemal.exe"
    assert build_startup_command(str(exe), "unused", True) == f'"{exe}"'
