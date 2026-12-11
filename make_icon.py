"""Generate a multi-size Windows .ico for netwatch using only the stdlib."""
import struct
import zlib

SS = 4
N = 256
W = N * SS
H = N * SS
buf = bytearray(W * H * 4)

BG = (15, 26, 45)
BORDER = (52, 130, 214)
RING = (44, 124, 214)
SPOKE = (44, 124, 214)
GREEN = (39, 196, 111)
TEAL = (28, 175, 190)
WAVE = (46, 213, 115)


def clamp(v, lo, hi):
    return lo if v < lo else hi if v > hi else v


def blend(x, y, r, g, b, a=1.0):
    if x < 0 or y < 0 or x >= W or y >= H or a <= 0:
        return
    a = clamp(a, 0.0, 1.0)
    i = (y * W + x) * 4
    ba = buf[i + 3] / 255.0
    oa = a + ba * (1 - a)
    if oa <= 0:
        return
    buf[i] = int((r * a + buf[i] * ba * (1 - a)) / oa) & 255
    buf[i + 1] = int((g * a + buf[i + 1] * ba * (1 - a)) / oa) & 255
    buf[i + 2] = int((b * a + buf[i + 2] * ba * (1 - a)) / oa) & 255
    buf[i + 3] = int(oa * 255) & 255


def sc(v):
    return int(v * SS)


def clear_all():
    for i in range(0, len(buf), 4):
        buf[i] = 0
        buf[i + 1] = 0
        buf[i + 2] = 0
        buf[i + 3] = 0


def rounded_rect(x0, y0, x1, y1, radius, fill, outline, ow):
    cx0, cy0, cx1, cy1 = sc(x0), sc(y0), sc(x1), sc(y1)
    rr = sc(radius)
    inner_x0, inner_x1 = cx0 + rr, cx1 - rr
    inner_y0, inner_y1 = cy0 + rr, cy1 - rr
    for y in range(cy0, cy1):
        for x in range(cx0, cx1):
            qx = max(inner_x0 - x, 0, x - inner_x1)
            qy = max(inner_y0 - y, 0, y - inner_y1)
            d = (qx * qx + qy * qy) ** 0.5 - rr
            if d <= 0:
                blend(x, y, *fill)
            elif d <= ow * SS:
                blend(x, y, *outline)


def disk(cx, cy, r, color, a=1.0):
    ccx, ccy, cr = sc(cx), sc(cy), sc(r)
    y0, y1 = max(0, int(ccy - cr - 1)), min(H, int(ccy + cr + 2))
    x0, x1 = max(0, int(ccx - cr - 1)), min(W, int(ccx + cr + 2))
    r2 = cr * cr
    for y in range(y0, y1):
        dy = y - ccy
        for x in range(x0, x1):
            dx = x - ccx
            if dx * dx + dy * dy <= r2:
                blend(x, y, *color, a)


def ring(cx, cy, r, thickness, color, a=1.0):
    ccx, ccy, cr = sc(cx), sc(cy), sc(r)
    hw = sc(thickness) / 2.0
    y0, y1 = max(0, int(ccy - cr - hw - 1)), min(H, int(ccy + cr + hw + 2))
    x0, x1 = max(0, int(ccx - cr - hw - 1)), min(W, int(ccx + cr + hw + 2))
    ro2, ri2 = (cr + hw) ** 2, max(0.0, cr - hw) ** 2
    for y in range(y0, y1):
        dy = y - ccy
        for x in range(x0, x1):
            dx = x - ccx
            d2 = dx * dx + dy * dy
            if ri2 <= d2 <= ro2:
                blend(x, y, *color, a)


def segment(x1, y1, x2, y2, width, color, a=1.0):
    ax, ay, bx, by = sc(x1), sc(y1), sc(x2), sc(y2)
    hw = sc(width) / 2.0
    dx, dy = bx - ax, by - ay
    ln2 = dx * dx + dy * dy
    x0 = max(0, int(min(ax, bx) - hw - 1))
    x1 = max(0, int(max(ax, bx) + hw + 2))
    y0 = max(0, int(min(ay, by) - hw - 1))
    y1 = max(0, int(max(ay, by) + hw + 2))
    x1, y1 = min(W, x1), min(H, y1)
    for y in range(y0, y1):
        for x in range(x0, x1):
            if ln2 == 0:
                d = ((x - ax) ** 2 + (y - ay) ** 2) ** 0.5
            else:
                t = clamp(((x - ax) * dx + (y - ay) * dy) / ln2, 0.0, 1.0)
                px, py = ax + t * dx, ay + t * dy
                d = ((x - px) ** 2 + (y - py) ** 2) ** 0.5
            if d <= hw:
                blend(x, y, *color, a)


def polyline(points, width, color, a=1.0):
    for p, q in zip(points, points[1:]):
        segment(p[0], p[1], q[0], q[1], width, color, a)
    for p in (points[0], points[-1]):
        disk(p[0], p[1], width / 2, color, a)


def build_master():
    clear_all()
    rounded_rect(10, 10, 246, 246, 50, BG, BORDER, 3)
    cx = cy = 128
    rad = 79
    nodes = []
    for k in range(8):
        import math
        ang = math.pi * 2 * k / 8
        nodes.append((cx + rad * math.cos(ang), cy + rad * math.sin(ang)))
    ring(cx, cy, rad, 3.2, RING, 0.75)
    for p in nodes:
        segment(cx, cy, p[0], p[1], 1.7, SPOKE, 0.5)
    for k, p in enumerate(nodes):
        disk(p[0], p[1], 9.5, GREEN if k in (0, 2, 5) else TEAL)
    wave = [(48.9, 128), (74.7, 128), (89.6, 102), (106.7, 158),
            (128, 85.3), (141.3, 160), (156.4, 128), (200, 128)]
    polyline(wave, 6.4, WAVE)
    disk(cx, cy, 11, TEAL)
    ring(cx, cy, 11, 2.5, BG)


def downsample(size):
    out = bytearray(size * size * 4)
    for oy in range(size):
        y0, y1 = oy * H // size, (oy + 1) * H // size
        for ox in range(size):
            x0, x1 = ox * W // size, (ox + 1) * W // size
            r = g = b = a = 0
            count = 0
            for y in range(y0, y1):
                base = y * W * 4
                for x in range(x0, x1):
                    i = base + x * 4
                    r += buf[i]
                    g += buf[i + 1]
                    b += buf[i + 2]
                    a += buf[i + 3]
                    count += 1
            j = (oy * size + ox) * 4
            out[j] = r // count
            out[j + 1] = g // count
            out[j + 2] = b // count
            out[j + 3] = a // count
    return out


def png_bytes(size, rgba):
    raw = bytearray()
    for y in range(size):
        raw.append(0)
        raw.extend(rgba[y * size * 4:(y + 1) * size * 4])

    def chunk(tag, data):
        return struct.pack('>I', len(data)) + tag + data + struct.pack('>I', zlib.crc32(tag + data) & 0xffffffff)

    ihdr = struct.pack('>IIBBBBB', size, size, 8, 6, 0, 0, 0)
    return (b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', ihdr) +
            chunk(b'IDAT', zlib.compress(bytes(raw), 9)) + chunk(b'IEND', b''))


def write_ico(path, sizes):
    images = [(s, png_bytes(s, downsample(s))) for s in sizes]
    header = struct.pack('<HHH', 0, 1, len(images))
    offset = 6 + 16 * len(images)
    entries = bytearray()
    for s, data in images:
        sb = 0 if s == 256 else s
        entries.extend(struct.pack('<BBBBHHII', sb, sb, 0, 0, 1, 32, len(data), offset))
        offset += len(data)
    with open(path, 'wb') as f:
        f.write(header + bytes(entries))
        for s, data in images:
            f.write(data)
    return [(s, len(d)) for s, d in images]


if __name__ == '__main__':
    build_master()
    sizes = [16, 24, 32, 48, 64, 128, 256]
    info = write_ico(r'E:\netwatch\dist\netwatch.ico', sizes)
    with open(r'E:\netwatch\dist\netwatch-logo-256.png', 'wb') as f:
        f.write(png_bytes(256, downsample(256)))
    print('ICO written:', info)
