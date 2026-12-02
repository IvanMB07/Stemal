from stemal.config import Settings,load_settings,save_settings

def test_settings_file_is_utf8_and_does_not_store_text_content(tmp_path,monkeypatch):
    import stemal.config as config
    monkeypatch.setattr(config,"APP_DIR",tmp_path); monkeypatch.setattr(config,"CONFIG_PATH",tmp_path/"settings.json")
    save_settings(Settings(model_path="C:/Modelos/Gemma.gguf"))
    raw=config.CONFIG_PATH.read_text(encoding="utf-8")
    assert "Gemma.gguf" in raw
    assert "selected_text" not in raw and "history" not in raw and "prompt" not in raw
    assert load_settings().model_path=="C:/Modelos/Gemma.gguf"
