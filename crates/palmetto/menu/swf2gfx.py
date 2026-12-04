import sys

def main(src, dst):
    d = open(src, "rb").read()
    if d[:3] != b"FWS":
        sys.exit("expected an uncompressed SWF (FWS)")
    nbits = d[8] >> 3
    header_end = 8 + (5 + 4 * nbits + 7) // 8 + 4
    exporter = (1000 << 6 | 10).to_bytes(2, "little") + bytes([0x0A, 0x01, 0, 0, 0, 0, 0, 0, 0, 0])
    tags, o = [], header_end
    while o < len(d):
        start = o
        h = int.from_bytes(d[o:o + 2], "little")
        code, length = h >> 6, h & 63
        o += 2
        if length == 63:
            length = int.from_bytes(d[o:o + 4], "little")
            o += 4
        o += length
        if code != 9:
            tags.append(d[start:o])
        if code == 0:
            break
    body = d[8:header_end] + exporter + b"".join(tags)
    out = b"GFX" + d[3:4] + (8 + len(body)).to_bytes(4, "little") + body
    open(dst, "wb").write(out)

if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
