"""Draw the ClipboardJunkie icon (a syringe whose plunger is a clipboard clip).

Concept made with Gemini, redrawn here as flat shapes so every size stays sharp.
Writes src-tauri/icons/source.png (1024x1024); then run
`npx @tauri-apps/cli icon src-tauri/icons/source.png` to build the full set.
"""
from pathlib import Path

from PIL import Image, ImageDraw

S = 4  # supersample, then shrink for smooth edges
N = 1024

TILE = "#232733"
GREEN = "#2bc4a0"
ORANGE = "#ff7a1a"


def p(*v):
    return [x * S for x in v]


img = Image.new("RGBA", (N * S, N * S), (0, 0, 0, 0))
d = ImageDraw.Draw(img)

# Tile
d.rounded_rectangle(p(40, 40, 984, 984), radius=200 * S, fill=TILE)

cx = 512
stroke = 40

# Clipboard clip as the plunger top: a tab with a hole, on a wide base
d.rounded_rectangle(p(cx - 70, 150, cx + 70, 250), radius=40 * S, fill=GREEN)
d.rounded_rectangle(p(cx - 120, 220, cx + 120, 280), radius=24 * S, fill=GREEN)
d.ellipse(p(cx - 22, 172, cx + 22, 216), fill=TILE)

# Plunger rod
d.rectangle(p(cx - 22, 280, cx + 22, 340), fill=GREEN)

# Finger flange
d.rounded_rectangle(p(cx - 190, 330, cx + 190, 330 + stroke), radius=20 * S, fill=GREEN)

# Barrel (outline) and liquid
top, bottom = 330 + stroke, 730
left, right = cx - 130, cx + 130
d.rounded_rectangle(p(left + stroke, 520, right - stroke, bottom),
                    radius=10 * S, fill=ORANGE, corners=(True, True, False, False))
d.rectangle(p(left, top, left + stroke, bottom), fill=GREEN)
d.rectangle(p(right - stroke, top, right, bottom), fill=GREEN)

# Tapered bottom to the nozzle
d.polygon(p(left, bottom, right, bottom, cx + 40, 800, cx - 40, 800), fill=GREEN)
d.polygon(p(left + stroke, bottom, right - stroke, bottom,
            cx + 12, 770, cx - 12, 770), fill=ORANGE)

# Needle
d.rounded_rectangle(p(cx - 14, 790, cx + 14, 900), radius=14 * S, fill=GREEN)

root = Path(__file__).resolve().parent.parent
out = root / "src-tauri" / "icons" / "source.png"
img.resize((N, N), Image.LANCZOS).save(out)
print(out)

# The header logo in the app's own pages (shown at 20 css px, 64 px covers high-DPI screens)
logo = root / "ui" / "logo.png"
img.resize((64, 64), Image.LANCZOS).save(logo)
print(logo)
