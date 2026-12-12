from pathlib import Path

stage = Path(defines["stage"])
app = stage / "Hermes.app"
files = [str(app)]
symlinks = {"Applications": "/Applications"}
icon = str(app / "Contents/Resources/hermes-bot.icns")
background = str(stage / "background.png")
window_rect = ((220, 200), (520, 320))
icon_size = 96
icon_locations = {"Hermes.app": (152, 116), "Applications": (368, 116)}
