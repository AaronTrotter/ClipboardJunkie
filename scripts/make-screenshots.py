"""Draws the README pictures in docs/images/ from the real pages in ui/.

The pages are copied to a temporary folder with scripts/screenshots/mock-tauri.js loaded first,
which fakes the app's commands with a made-up history, then headless Edge takes each picture.
No real clipboard history is read.

    python scripts/make-screenshots.py
"""

import pathlib
import shutil
import subprocess
import tempfile

from PIL import Image

ROOT = pathlib.Path(__file__).resolve().parent.parent
UI = ROOT / "ui"
MOCK = ROOT / "scripts" / "screenshots" / "mock-tauri.js"
OUT = ROOT / "docs" / "images"
EDGE = pathlib.Path(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe")

# (picture, page, url hash, width, height): the window sizes come from tauri.conf.json.
# Headless Edge will not make a window narrower than about 500 px, so each page is pinned to its
# size (mock-tauri.js reads w and h from the hash) inside a larger window and the picture is cropped.
SCALE = 2
SHOTS = [
    ("chooser.png", "chooser.html", "", 560, 640),
    ("chooser-search.png", "chooser.html", "q=1042", 560, 640),
    ("sensitive.png", "toast.html", "", 380, 170),
    ("settings.png", "settings.html", "", 560, 720),
]


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        site = pathlib.Path(tmp) / "ui"
        shutil.copytree(UI, site)
        shutil.copy(MOCK, site / "mock-tauri.js")
        for page in site.glob("*.html"):
            html = page.read_text(encoding="utf-8")
            html = html.replace('<script src="common.js">', '<script src="mock-tauri.js"></script>\n  <script src="common.js">')
            page.write_text(html, encoding="utf-8")
        profile = pathlib.Path(tmp) / "edge-profile"
        for name, page, hash_, w, h in SHOTS:
            url = (site / page).as_uri() + f"#w={w}&h={h}" + (f"&{hash_}" if hash_ else "")
            target = OUT / name
            subprocess.run(
                [str(EDGE), "--headless=new", "--disable-gpu", "--hide-scrollbars",
                 f"--user-data-dir={profile}", f"--force-device-scale-factor={SCALE}",
                 f"--window-size={max(w, 800)},{max(h, 600)}", "--virtual-time-budget=1500",
                 f"--screenshot={target}", url],
                check=True, capture_output=True,
            )
            if not target.exists() or target.stat().st_size == 0:
                raise SystemExit(f"Edge did not write {target}")
            with Image.open(target) as img:
                img.crop((0, 0, w * SCALE, h * SCALE)).save(target, optimize=True)
            print("wrote", target.relative_to(ROOT))


if __name__ == "__main__":
    main()
