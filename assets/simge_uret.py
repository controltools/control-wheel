"""assets/icon.ico dosyasını üretir (ek paket gerekmez)."""
import math, os, struct, zlib

def rrect(px, py, x, y, w, h, r):
    qx = abs(px - (x + w / 2)) - w / 2 + r
    qy = abs(py - (y + h / 2)) - h / 2 + r
    d = math.hypot(max(qx, 0), max(qy, 0)) + min(max(qx, qy), 0) - r
    return min(1, max(0, 0.5 - d))

def png(n):
    k = n / 64
    rows = []
    for j in range(n):
        row = bytearray([0])
        for i in range(n):
            x, y = i + 0.5, j + 0.5
            c = [0, 0, 0, 0.0]
            def over(rgb, a):
                out = a + c[3] * (1 - a)
                if out > 0:
                    for q in range(3):
                        c[q] = (rgb[q] * a + c[q] * c[3] * (1 - a)) / out
                c[3] = out
            over((30, 31, 36), rrect(x, y, 2 * k, 2 * k, 60 * k, 60 * k, 15 * k))
            over((150, 153, 166), rrect(x, y, 8 * k, 26 * k, 12 * k, 12 * k, 4 * k))
            over((150, 153, 166), rrect(x, y, 44 * k, 26 * k, 12 * k, 12 * k, 4 * k))
            over((92, 160, 255), rrect(x, y, 22 * k, 22 * k, 20 * k, 20 * k, 6 * k))
            row += bytes([round(c[0]), round(c[1]), round(c[2]), round(c[3] * 255)])
        rows.append(bytes(row))
    def chunk(t, d):
        return struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d))
    return (b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', n, n, 8, 6, 0, 0, 0))
            + chunk(b'IDAT', zlib.compress(b''.join(rows), 9)) + chunk(b'IEND', b''))

sizes = [16, 20, 24, 32, 48, 64, 256]
imgs = [png(s) for s in sizes]
out = struct.pack('<HHH', 0, 1, len(sizes))
off = 6 + 16 * len(sizes)
for s, d in zip(sizes, imgs):
    out += struct.pack('<BBBBHHII', s % 256, s % 256, 0, 0, 1, 32, len(d), off)
    off += len(d)
with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'icon.ico'), 'wb') as f:
    f.write(out + b''.join(imgs))
