import math, os, shutil, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
CHROME = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
W, H = 360, 640

def fmt(n):
    return f"{round(n, 2):g}"

def units(bw, bh):
    k = 100 / min(bw, bh)
    return bw * k, bh * k

def dir_of(deg):
    r = math.radians(deg)
    return math.sin(r), -math.cos(r)

def line_len(U, deg):
    d = dir_of(deg)
    return abs(U[0] * d[0]) + abs(U[1] * d[1])

def along(U, deg, px, py):
    d = dir_of(deg)
    return (px - U[0] / 2) * d[0] + (py - U[1] / 2) * d[1] + line_len(U, deg) / 2

def linear_mask(bw, bh, x, y, rot, feather):
    U = units(bw, bh)
    px, py = (0.5 + x) * U[0], (0.5 + y) * U[1]
    f = feather * 100
    L = line_len(U, rot)
    t = along(U, rot, px, py)
    return f"linear-gradient({fmt(rot % 360)}deg, #000 {fmt((t - f / 2) / L * 100)}%, transparent {fmt((t + f / 2) / L * 100)}%)"

def band(U, deg, px, py, hw, f):
    L = line_len(U, deg)
    t = along(U, deg, px, py)
    at = [t - hw - f / 2, t - hw + f / 2, t + hw - f / 2, t + hw + f / 2]
    cols = ["transparent", "#000", "#000", "transparent"]
    return f"linear-gradient({fmt(deg % 360)}deg, " + ", ".join(f"{c} {fmt(a / L * 100)}%" for c, a in zip(cols, at)) + ")"

def mirror_mask(bw, bh, x, y, rot, h, feather):
    U = units(bw, bh)
    band_w = h * 100
    return band(U, rot, (0.5 + x) * U[0], (0.5 + y) * U[1], band_w / 2, min(feather * 100, band_w))

def ellipse_mask(bw, bh, x, y, w, h, feather):
    U = units(bw, bh)
    rx, ry = w * 50, h * 50
    mean = (rx / 100 * U[0] + ry / 100 * U[1]) / 2
    k = min(feather * 100, 2 * mean) / 2 / mean * 100
    return f"radial-gradient(ellipse {fmt(rx)}% {fmt(ry)}% at {fmt((0.5 + x) * 100)}% {fmt((0.5 + y) * 100)}%, #000 {fmt(100 - k)}%, transparent {fmt(100 + k)}%)"

def box(left, top, w, h, extra=""):
    return f"position:absolute;left:{left}px;top:{top}px;width:{w}px;height:{h}px;{extra}"

SCENES = {
    "css_basic": f"""
<img src="pattern.png" style="{box(20, 20, 320, 240)}">
<div style="{box(0, 80, 360, 50, 'background:rgb(255,128,64);mix-blend-mode:multiply')}"></div>
<div style="{box(0, 150, 360, 50, 'background:rgb(64,128,255);mix-blend-mode:screen')}"></div>
<div style="{box(30, 210, 300, 40, 'background:rgb(200,60,120);mix-blend-mode:overlay;opacity:0.6')}"></div>
<img src="pattern.png" style="{box(30, 290, 200, 200, 'object-fit:cover;border-radius:30px;opacity:0.8')}">
<img src="pattern.png" style="{box(250, 290, 100, 200, 'object-fit:contain')}">
<img src="pattern.png" style="{box(150, 470, 160, 120, 'transform:rotate(20deg)')}">
<div style="{box(10, 600, 340, 30, 'background:rgb(30,220,90);mix-blend-mode:soft-light')}"></div>
""",
    "css_mask": f"""
<img src="pattern.png" style="{box(20, 20, 320, 240, '-webkit-mask-image:' + linear_mask(320, 240, 0.1, 0.0, 30, 0.2))}">
<img src="pattern.png" style="{box(20, 270, 320, 160, 'object-fit:fill;-webkit-mask-image:' + mirror_mask(320, 160, 0.0, 0.1, -15, 0.3, 0.1))}">
<img src="pattern.png" style="{box(40, 440, 280, 190, 'filter:brightness(1.3);-webkit-mask-image:' + ellipse_mask(280, 190, -0.1, 0.05, 0.6, 0.7, 0.15))}">
""",
}

def main():
    work = tempfile.mkdtemp(prefix="yunxin-chrome-")
    os.symlink(os.path.join(HERE, "pattern.png"), os.path.join(work, "pattern.png"))
    for name, body in SCENES.items():
        page = os.path.join(work, f"{name}.html")
        with open(page, "w") as f:
            f.write(f'<!doctype html><html><body style="margin:0;width:{W}px;height:{H}px;background:#203040;position:relative;overflow:hidden">{body}</body></html>')
        out = os.path.join(HERE, f"chrome_{name}.png")
        subprocess.run([CHROME, "--headless=new", "--disable-gpu", "--force-color-profile=srgb", "--hide-scrollbars",
                        "--force-device-scale-factor=1", f"--user-data-dir={work}/profile", f"--window-size={W},{H}",
                        f"--screenshot={out}", "file://" + page], check=True, capture_output=True)
        print("写好", out)
    shutil.rmtree(work, ignore_errors=True)

if __name__ == "__main__":
    sys.exit(main())
