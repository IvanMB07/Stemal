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
