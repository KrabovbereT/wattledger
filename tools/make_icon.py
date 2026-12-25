# Генерация иконки WattLedger: .ico (16/32/48/256) + png 32x32 RGBA
from PIL import Image, ImageDraw
import os

ASSETS = r"X:\Strata\Workspace\wattledger\crates\wattledger-app\assets"
os.makedirs(ASSETS, exist_ok=True)

BG_TOP = (30, 41, 59)      # #1e293b
BG_BOT = (15, 23, 42)       # #0f172a
BOLT = (251, 191, 36)       # #fbbf24
EDGE = (245, 158, 11)       # #f59e0b
ACCENT = (34, 211, 238)     # #22d3ee

def make(size):
    s = size
    img = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    r = s // 6
    # скруглённый фон с вертикальным градиентом
    for y in range(s):
        t = y / max(1, s - 1)
        c = (
            int(BG_TOP[0] + (BG_BOT[0] - BG_TOP[0]) * t),
            int(BG_TOP[1] + (BG_BOT[1] - BG_TOP[1]) * t),
            int(BG_TOP[2] + (BG_BOT[2] - BG_TOP[2]) * t),
            255,
        )
        d.line([(0, y), (s - 1, y)], fill=c)
    # маска скругления
    mask = Image.new("L", (s, s), 0)
    md = ImageDraw.Draw(mask)
    md.rounded_rectangle([0, 0, s - 1, s - 1], radius=r, fill=255)
    bg = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    bg.paste(img, (0, 0), mask)
    d = ImageDraw.Draw(bg)
    # тонкая рамка
    d.rounded_rectangle([0, 0, s - 1, s - 1], radius=r, outline=(51, 65, 85, 255), width=max(1, s // 32))
    # молния (полигон)
    pts = [
        (0.62, 0.10), (0.30, 0.52), (0.46, 0.52), (0.36, 0.90),
        (0.72, 0.42), (0.54, 0.42), (0.68, 0.10),
    ]
    pts = [(int(x * s), int(y * s)) for x, y in pts]
    d.polygon(pts, fill=BOLT + (255,), outline=EDGE + (255,))
    # нижняя акцентная полоска (как график)
    bar_y = int(s * 0.90)
    d.line([(int(s * 0.16), bar_y), (int(s * 0.30), bar_y), (int(s * 0.38), bar_y - max(1, s // 16)),
           (int(s * 0.52), bar_y), (int(s * 0.66), bar_y - max(1, s // 12)), (int(s * 0.84), bar_y)],
           fill=ACCENT + (200,), width=max(1, s // 24))
    return bg

imgs = [make(256), make(48), make(32), make(16)]
imgs[0].save(os.path.join(ASSETS, "wattledger.ico"), format="ICO", sizes=[(256, 256), (48, 48), (32, 32), (16, 16)])
png32 = make(32)
png32.save(os.path.join(ASSETS, "wattledger.png"), format="PNG")
# сырые RGBA 32x32 (1024 байта) для Icon::from_rgba
with open(os.path.join(ASSETS, "wattledger.rgba"), "wb") as f:
    f.write(png32.tobytes())

# .rc для ресурса exe
rc = 'IDI_MAIN ICON "wattledger.ico"\n'
with open(os.path.join(ASSETS, "wattledger.rc"), "w", encoding="utf-8") as f:
    f.write(rc)

print("OK:", os.listdir(ASSETS))
