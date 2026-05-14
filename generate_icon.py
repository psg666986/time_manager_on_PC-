"""
生成 Tauri 所需的图标文件。
运行前请确保已安装 Pillow：pip install pillow
"""
from PIL import Image, ImageDraw
import os

OUT = os.path.join(os.path.dirname(__file__), "src-tauri", "icons")
os.makedirs(OUT, exist_ok=True)


def make_icon(size: int) -> Image.Image:
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    # 蓝色圆形背景
    pad = size // 12
    d.ellipse([pad, pad, size - pad, size - pad], fill="#42a5f5")
    # 白色眼睛
    cx, cy = size // 2, size // 2
    ew = size // 9
    ey = cy - size // 10
    for ex in [cx - size // 5, cx + size // 5]:
        d.ellipse([ex - ew, ey - ew, ex + ew, ey + ew], fill="white")
    # 白色微笑
    smile_box = [cx - size // 4, cy, cx + size // 4, cy + size // 4]
    d.arc(smile_box, start=10, end=170, fill="white", width=max(2, size // 20))
    return img


# PNG 尺寸
for size, name in [(32, "32x32.png"), (128, "128x128.png")]:
    make_icon(size).save(os.path.join(OUT, name))

# 128x128@2x（实际存 256px 内容）
make_icon(256).save(os.path.join(OUT, "128x128@2x.png"))

# ICO（多尺寸）
sizes = [16, 32, 48, 64, 128]
frames = [make_icon(s) for s in sizes]
frames[0].save(
    os.path.join(OUT, "icon.ico"),
    format="ICO",
    sizes=[(s, s) for s in sizes],
    append_images=frames[1:],
)

print(f"图标已生成至 {OUT}")
