"""Draws the app icon (a dark tile with an SWR dip) as a PNG, no dependencies."""
import math, struct, sys, zlib

def render(n):
    px = bytearray()
    for y in range(n):
        px.append(0)
        for x in range(n):
            u, v = x / n, y / n
            # rounded square mask
            cx, cy, r = abs(u - .5) - .38, abs(v - .5) - .38, .12
            d = math.hypot(max(cx, 0), max(cy, 0)) + min(max(cx, cy), 0) - r
            a = 255 if d < -0.004 else max(0, int(255 * (0.004 - d) / 0.008)) if d < 0.004 else 0
            col = (24 + int(14 * v), 28 + int(16 * v), 36 + int(20 * v))
            # curve: SWR with a dip
            cu = (u - .18) / .64
            if 0 <= cu <= 1:
                cyv = .80 - .48 * (1 - math.exp(-((cu - .42) / .22) ** 2))  # SWR curve with a dip
                dist = abs(v - cyv)
                if dist < .022:
                    col = (90, 200, 255)
                if abs(u - (.18 + .64 * .42)) < .006 and .22 < v < .78:
                    col = (255, 180, 0)
            if abs(v - .66) < .004 and .18 < u < .82:
                col = (110, 110, 118)
            px += bytes((*col, a))
    return bytes(px)

def png(n, path):
    raw = render(n)
    def chunk(t, d):
        c = struct.pack(">I", len(d)) + t + d
        return c + struct.pack(">I", zlib.crc32(t + d) & 0xffffffff)
    data = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", n, n, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")
    open(path, "wb").write(data)

png(int(sys.argv[2]), sys.argv[1])
