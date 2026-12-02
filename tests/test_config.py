from stemal.config import Settings

def test_defaults_are_product_decisions():
    settings = Settings()
    assert settings.hotkey == "ctrl+alt+a"
    assert settings.start_with_windows is True
    assert settings.model_path == ""
