from pathlib import Path
import struct
import zlib

size = 64
pixels = bytearray()
for row in range(size):
    pixels.append(0)
    for column in range(size):
        color = (0, 0, 0, 0)
        if (column - 31.5) ** 2 + (row - 31.5) ** 2 < 31 ** 2:
            color = (175, 183, 180, 255)
        if (column - 31.5) ** 2 + (row - 31.5) ** 2 < 27 ** 2:
            color = (238, 241, 233, 255)
        if 19 <= column <= 44 and 19 <= row <= 44:
            color = (43, 53, 56, 255)
        if 24 <= column <= 39 and 24 <= row <= 39:
            color = (135, 161, 155, 255)
        if (column in range(14, 50) and row in (23, 24, 31, 32, 39, 40)) or (row in range(14, 50) and column in (23, 24, 31, 32, 39, 40)):
            if not (19 <= column <= 44 and 19 <= row <= 44):
                color = (103, 113, 112, 255)
        pixels.extend(color)

def chunk(kind, payload):
    return struct.pack('>I', len(payload)) + kind + payload + struct.pack('>I', zlib.crc32(kind + payload))

png = b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', size, size, 8, 6, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(bytes(pixels))) + chunk(b'IEND', b'')
assets = Path(__file__).resolve().parents[1] / 'assets'
assets.mkdir(exist_ok=True)
(assets / 'icon.png').write_bytes(png)
(assets / 'icon.ico').write_bytes(struct.pack('<HHH', 0, 1, 1) + struct.pack('<BBBBHHII', size, size, 0, 0, 1, 32, len(png), 22) + png)
