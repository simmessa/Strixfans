from strixfans.autostart import Autostart


def test_install_remove(tmp_path):
    a = Autostart(home=tmp_path)
    assert not a.is_installed()
    p = a.install()
    assert a.is_installed()
    text = p.read_text()
    assert text.startswith("[Desktop Entry]")
    assert "Exec=" in text
    assert a.remove()
    assert not a.is_installed()
    assert not a.remove()

def test_launcher_prefers_appimage(monkeypatch):
    from strixfans.autostart import launcher_command
    monkeypatch.setenv("APPIMAGE", "/opt/Strix-Fans-x86_64.AppImage")
    assert launcher_command() == '"/opt/Strix-Fans-x86_64.AppImage"'
