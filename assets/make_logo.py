"""Package the generated Amvelt artwork as a PNG and a multi-size Windows icon."""
from pathlib import Path

from PIL import Image

root = Path(__file__).resolve().parent
source = Image.open(root / "amvelt-source.png").convert("RGBA")
if source.width != source.height or source.getchannel("A").getextrema() != (0, 255):
    raise ValueError("Expected square artwork with transparent corners")

icon = source.resize((256, 256), Image.Resampling.LANCZOS)
icon.save(root / "amvelt.png", optimize=True)
icon.save(root / "amvelt.ico", sizes=[(s, s) for s in (16, 24, 32, 48, 64, 128, 256)])
