"""Recompresses the PNG images inside app/icons/icon.ico without changing a pixel.

Run after scripts/generate_icon.ps1:  python scripts/compress_icon.py
Each image is decoded, encoded again with every PNG row filter and zlib's strongest
settings, checked to decode to the same pixels, and kept only if smaller. (Edge's PNGs
are about a quarter bigger; the icon is embedded in the exe.) Python 3, standard
library only.
"""
import struct, zlib, sys

def chunks(data):
    at = 8
    while at < len(data):
        n, = struct.unpack('>I', data[at:at+4]); kind = data[at+4:at+8]
        yield kind, data[at+8:at+8+n]; at += 12 + n

def decode(data):
    assert data[:8] == b'\x89PNG\r\n\x1a\n'
    idat = b''; plte = None; trns = None
    for kind, body in chunks(data):
        if kind == b'IHDR': w, h, depth, ctype, _, _, inter = struct.unpack('>IIBBBBB', body)
        elif kind == b'IDAT': idat += body
        elif kind == b'PLTE': plte = body
        elif kind == b'tRNS': trns = body
    assert depth == 8 and inter == 0, (depth, inter)
    ch = {6: 4, 2: 3, 0: 1, 4: 2, 3: 1}[ctype]
    raw = zlib.decompress(idat); stride = w * ch; rows = []; prev = bytearray(stride); at = 0
    for _ in range(h):
        f = raw[at]; line = bytearray(raw[at+1:at+1+stride]); at += 1 + stride
        for i in range(stride):
            a = line[i-ch] if i >= ch else 0; b = prev[i]; c = prev[i-ch] if i >= ch else 0
            if f == 1: line[i] = (line[i] + a) & 255
            elif f == 2: line[i] = (line[i] + b) & 255
            elif f == 3: line[i] = (line[i] + (a + b) // 2) & 255
            elif f == 4:
                p = a + b - c; pa, pb, pc = abs(p-a), abs(p-b), abs(p-c)
                line[i] = (line[i] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        rows.append(bytes(line)); prev = line
    px = []
    for r in rows:
        for x in range(w):
            v = r[x*ch:(x+1)*ch]
            if ctype == 6: px.append(tuple(v))
            elif ctype == 2: px.append(tuple(v) + (255,))
            elif ctype == 0: px.append((v[0],)*3 + (255,))
            elif ctype == 4: px.append((v[0],)*3 + (v[1],))
            else:
                i = v[0]; a = trns[i] if trns and i < len(trns) else 255
                px.append(tuple(plte[i*3:i*3+3]) + (a,))
    return w, h, px

def filtered(rows, ch, strategy):
    out = bytearray(); prev = bytes(len(rows[0]))
    for r in rows:
        cands = []
        for f in ([strategy] if strategy is not None else range(5)):
            line = bytearray(len(r))
            for i in range(len(r)):
                a = r[i-ch] if i >= ch else 0; b = prev[i]; c = prev[i-ch] if i >= ch else 0
                if f == 0: p = 0
                elif f == 1: p = a
                elif f == 2: p = b
                elif f == 3: p = (a + b) // 2
                else:
                    q = a + b - c; pa, pb, pc = abs(q-a), abs(q-b), abs(q-c)
                    p = a if pa <= pb and pa <= pc else b if pb <= pc else c
                line[i] = (r[i] - p) & 255
            cands.append((sum(v if v < 128 else 256 - v for v in line), f, line))
        _, f, line = min(cands)
        out.append(f); out += line; prev = r
    return bytes(out)

def chunk(kind, body):
    return struct.pack('>I', len(body)) + kind + body + struct.pack('>I', zlib.crc32(kind + body) & 0xffffffff)

def encode(w, h, px):
    best = None
    layouts = []
    layouts.append((6, 4, [bytes(v for p in px[y*w:(y+1)*w] for v in p) for y in range(h)], b''))
    for ctype, ch, rows, extra in layouts:
        for strategy in [None, 0, 1, 2, 3, 4]:
            raw = filtered(rows, ch, strategy)
            for level, zs in [(9, zlib.Z_DEFAULT_STRATEGY), (9, zlib.Z_FILTERED)]:
                for wbits in [15]:
                    c = zlib.compressobj(level, zlib.DEFLATED, wbits, 9, zs)
                    body = c.compress(raw) + c.flush()
                    png = b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, ctype, 0, 0, 0)) + extra + chunk(b'IDAT', body) + chunk(b'IEND', b'')
                    if best is None or len(png) < len(best[0]): best = (png, ctype)
    return best

def read_ico(data):
    n, = struct.unpack_from('<H', data, 4); out = []
    for i in range(n):
        w, h, _, _, planes, bpp, size, off = struct.unpack_from('<BBBBHHII', data, 6 + 16*i)
        out.append((w or 256, data[off:off+size]))
    return out

def write_ico(images):
    out = struct.pack('<HHH', 0, 1, len(images)); off = 6 + 16*len(images); body = b''
    for side, png in images:
        out += struct.pack('<BBBBHHII', 0 if side >= 256 else side, 0 if side >= 256 else side, 0, 0, 1, 32, len(png), off)
        off += len(png); body += png
    return out + body

if __name__ == '__main__':
    import os
    path = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'app', 'icons', 'icon.ico')
    images = []
    for side, png in read_ico(open(path, 'rb').read()):
        w, h, px = decode(png)
        new, _ = encode(w, h, px)
        assert decode(new)[2] == px, 'pixels changed'
        images.append((side, new if len(new) < len(png) else png))
    data = write_ico(images)
    open(path, 'wb').write(data)
    print(f'Wrote {path} ({len(data)} bytes)')
