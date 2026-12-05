"""Generate Still's icon (embedded in the exe through still.rc) from simple primitives."""

from pathlib import Path

from PIL import Image, ImageDraw


ROOT = Path(__file__).resolve().parents[1]
ICONS = ROOT / "src-tauri" / "icons"
SIZE = 512


def build_icon() -> Image.Image:
    image = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    draw = ImageDraw.Draw(image)
    draw.rounded_rectangle((28, 28, 484, 484), radius=118, fill="#111712")

    # A quiet leaf/crescent: recognisable at 16 px without tiny details.
    draw.ellipse((132, 104, 380, 376), fill="#A6E3A1")
    draw.ellipse((218, 68, 420, 310), fill="#111712")
    draw.line((174, 354, 324, 206), fill="#A6E3A1", width=34)
    return image


def main() -> None:
    ICONS.mkdir(parents=True, exist_ok=True)
    icon = build_icon()
    icon.save(ICONS / "icon.ico", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])


if __name__ == "__main__":
    main()
