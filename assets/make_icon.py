"""Draws the RustyPlayer icon and writes icon.ico, icon.res (linked into the exe), icon_64.rgba (window icon)."""
import io
import struct
from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter

OUT = Path(__file__).parent
S = 1024  # draw big, downsample for smooth edges


def lerp(a, b, t):
    return tuple(round(a[i] + (b[i] - a[i]) * t) for i in range(3))


def glow(size, paint, blur, alpha=255):
    """Draw shapes with `paint(draw)` on a transparent layer and blur it into a soft glow."""
    layer = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    paint(ImageDraw.Draw(layer))
    layer = layer.filter(ImageFilter.GaussianBlur(blur))
    if alpha < 255:
        layer.putalpha(layer.getchannel("A").point(lambda v: v * alpha // 255))
    return layer


def draw():
    # dark tile: deep navy gradient
    top, bottom = (22, 30, 52), (6, 8, 16)
    grad = Image.new("RGB", (S, S))
    px = grad.load()
    for y in range(S):
        c = lerp(top, bottom, y / S)
        for x in range(S):
            px[x, y] = c
    img = grad.convert("RGBA")

    cx = cy = S // 2
    cyan, blue = (0, 229, 255), (40, 120, 255)
    ring_r, ring_w = 300, 26
    ring_box = [cx - ring_r, cy - ring_r, cx + ring_r, cy + ring_r]
    ox = 28  # optical centre: a triangle looks left-heavy when centred exactly
    tri = [(cx - 130 + ox, cy - 190), (cx - 130 + ox, cy + 190), (cx + 190 + ox, cy)]

    # wide blue haze behind everything
    img = Image.alpha_composite(img, glow(S, lambda d: d.ellipse([cx - 360, cy - 360, cx + 360, cy + 360], fill=blue + (150,)), 110))
    # glowing ring + triangle bloom (two passes: wide and tight)
    for blur, a in [(46, 255), (16, 255)]:
        img = Image.alpha_composite(img, glow(S, lambda d: (d.ellipse(ring_box, outline=cyan + (255,), width=ring_w + 20),
                                                              d.polygon(tri, fill=cyan + (255,))), blur, a))
    d = ImageDraw.Draw(img)
    d.ellipse(ring_box, outline=(140, 245, 255, 255), width=ring_w)
    d.polygon(tri, fill=(120, 240, 255, 255))
    d.line(tri + [tri[0]], fill=(120, 240, 255, 255), width=40, joint="curve")
    for p in tri:
        d.ellipse([p[0] - 20, p[1] - 20, p[0] + 20, p[1] + 20], fill=(120, 240, 255, 255))
    # white-hot core of the triangle
    core = [(tri[0][0] + 45, tri[0][1] + 85), (tri[1][0] + 45, tri[1][1] - 85), (tri[2][0] - 95, tri[2][1])]
    img = Image.alpha_composite(img, glow(S, lambda dd: dd.polygon(core, fill=(255, 255, 255, 255)), 22, 230))

    # rounded tile mask + hairline border
    mask = Image.new("L", (S, S), 0)
    m = 56
    ImageDraw.Draw(mask).rounded_rectangle([m, m, S - m, S - m], radius=230, fill=255)
    ImageDraw.Draw(img).rounded_rectangle([m, m, S - m, S - m], radius=230, outline=(70, 110, 170, 255), width=6)
    out = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    out.paste(img, (0, 0), mask)
    return out


def rsrc_coff(resources):
    """COFF object with a .rsrc section (what windres/cvtres would make). resources: {type: {id: bytes}}"""
    # layout: type dir, name dirs, lang dirs, data entries, then data
    types = sorted(resources)
    dirs, relocs = bytearray(), []
    n_names = sum(len(resources[t]) for t in types)
    type_dir_size = 16 + 8 * len(types)
    name_dirs_size = sum(16 + 8 * len(resources[t]) for t in types)
    lang_dirs_size = n_names * (16 + 8)
    data_entries_off = type_dir_size + name_dirs_size + lang_dirs_size
    data_off = data_entries_off + 16 * n_names
    hdr = lambda n: struct.pack("<IIHHHH", 0, 0, 0, 0, 0, n)
    dirs += hdr(len(types))
    off = type_dir_size
    for t in types:
        dirs += struct.pack("<II", t, 0x80000000 | off)
        off += 16 + 8 * len(resources[t])
    lang_off, entry_i, blobs = type_dir_size + name_dirs_size, 0, bytearray()
    for t in types:
        dirs += hdr(len(resources[t]))
        for rid in sorted(resources[t]):
            dirs += struct.pack("<II", rid, 0x80000000 | (lang_off + 24 * entry_i))
            entry_i += 1
    for i in range(n_names):
        dirs += hdr(1) + struct.pack("<II", 0x0409, data_entries_off + 16 * i)
    datas = [resources[t][rid] for t in types for rid in sorted(resources[t])]
    pos = data_off
    for d in datas:
        relocs.append(len(dirs))
        dirs += struct.pack("<IIII", pos, len(d), 0, 0)
        blobs += d + b"\0" * (-len(d) % 8)
        pos += len(d) + (-len(d) % 8)
    sec = bytes(dirs + blobs)
    reloc_ptr = 20 + 40 + len(sec)
    sym_ptr = reloc_ptr + 10 * len(relocs)
    out = struct.pack("<HHIIIHH", 0x8664, 1, 0, sym_ptr, 1, 0, 0)
    out += b".rsrc\0\0\0" + struct.pack("<IIIIIIHHI", 0, 0, len(sec), 60, reloc_ptr, 0, len(relocs), 0, 0x40000040)
    out += sec
    for r in relocs:
        out += struct.pack("<IIH", r, 0, 3)  # IMAGE_REL_AMD64_ADDR32NB against .rsrc
    out += b".rsrc\0\0\0" + struct.pack("<IhHBB", 0, 1, 0, 3, 0) + struct.pack("<I", 4)
    return out


def main():
    big = draw()
    sizes = [16, 24, 32, 48, 64, 128, 256]
    pngs = []
    for s in sizes:
        im = big.resize((s, s), Image.LANCZOS)
        b = io.BytesIO()
        im.save(b, "PNG")
        pngs.append(b.getvalue())
    big.resize((256, 256), Image.LANCZOS).save(OUT / "icon_256.png")
    big.resize((256, 256), Image.LANCZOS).save(OUT / "icon.ico", sizes=[(s, s) for s in sizes])
    (OUT / "icon_64.rgba").write_bytes(big.resize((64, 64), Image.LANCZOS).tobytes())

    # RT_ICON (3) per size + RT_GROUP_ICON (14), linked into the exe so Explorer shows the icon
    group = struct.pack("<HHH", 0, 1, len(sizes))
    for i, (sz, png) in enumerate(zip(sizes, pngs), start=1):
        group += struct.pack("<BBBBHHIH", sz % 256, sz % 256, 0, 0, 1, 32, len(png), i)
    obj = rsrc_coff({3: {i: p for i, p in enumerate(pngs, start=1)}, 14: {1: group}})
    (OUT / "icon.o").write_bytes(obj)
    print("ok", len(obj))


main()
