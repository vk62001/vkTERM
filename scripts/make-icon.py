#!/usr/bin/env python3
"""Dibuja el icono de vkTERM 2 (1024×1024, PNG) sin dependencias: un cuadrado redondeado
oscuro con un «❯» morado y un cursor. Uso: python3 -I scripts/make-icon.py salida.png"""
import math
import struct
import sys
import zlib

N = 1024
SS = 2  # supermuestreo por eje


def rounded(x, y, x0, y0, x1, y1, r):
    cx = min(max(x, x0 + r), x1 - r)
    cy = min(max(y, y0 + r), y1 - r)
    return (x - cx) ** 2 + (y - cy) ** 2 <= r * r and x0 <= x <= x1 and y0 <= y <= y1


def seg_dist(px, py, ax, ay, bx, by):
    dx, dy = bx - ax, by - ay
    t = max(0.0, min(1.0, ((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy)))
    return math.hypot(px - (ax + t * dx), py - (ay + t * dy))


BG_TOP, BG_BOTTOM = (0x31, 0x32, 0x44), (0x18, 0x18, 0x25)
PURPLE, PINK, CURSOR = (0xcb, 0xa6, 0xf7), (0xf5, 0xc2, 0xe7), (0xcd, 0xd6, 0xf4)


def sample(x, y):
    if not rounded(x, y, 100, 100, 924, 924, 185):
        return None
    t = (y - 100) / 824
    c = tuple(round(a + (b - a) * t) for a, b in zip(BG_TOP, BG_BOTTOM))
    # «❯»: dos trazos gruesos.
    if seg_dist(x, y, 300, 330, 520, 512) < 52 or seg_dist(x, y, 520, 512, 300, 694) < 52:
        k = (x - 250) / 320
        return tuple(round(a + (b - a) * max(0, min(1, k))) for a, b in zip(PURPLE, PINK))
    # Cursor.
    if 590 <= x <= 760 and 640 <= y <= 712:
        return CURSOR
    return c


rows = []
for py in range(N):
    row = bytearray([0])
    for px in range(N):
        acc = [0, 0, 0, 0]
        for sy in range(SS):
            for sx in range(SS):
                s = sample(px + (sx + 0.5) / SS, py + (sy + 0.5) / SS)
                if s is not None:
                    acc[0] += s[0]
                    acc[1] += s[1]
                    acc[2] += s[2]
                    acc[3] += 255
        n = SS * SS
        a = acc[3] // n
        if a:
            k = acc[3] / 255
            row += bytes([round(acc[0] / k), round(acc[1] / k), round(acc[2] / k), a])
        else:
            row += bytes(4)
    rows.append(bytes(row))


def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)


png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", N, N, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(b"".join(rows), 9)) + chunk(b"IEND", b"")
open(sys.argv[1], "wb").write(png)
