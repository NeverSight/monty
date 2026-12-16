import zlib

text = b'NeverD ' * 40 + b'flag{zlib}'

# === round trips in each framing ===
assert zlib.decompress(zlib.compress(text)) == text
assert zlib.decompress(zlib.compress(text, 9)) == text
assert zlib.decompress(zlib.compress(text, level=0)) == text
assert zlib.decompress(zlib.compress(text, wbits=-15), wbits=-15) == text
assert zlib.decompress(zlib.compress(text, wbits=31), wbits=31) == text
assert zlib.decompress(zlib.compress(text, wbits=31), wbits=47) == text
assert zlib.decompress(zlib.compress(text), wbits=47) == text
assert zlib.decompress(zlib.compress(b'')) == b''
assert len(zlib.compress(text)) < len(text)

# === streams written by CPython's zlib ===
assert zlib.decompress(bytes.fromhex('789c4b4c4a0600024d0127')) == b'abc'
assert zlib.decompress(bytes.fromhex('4b4c4a0600'), -15) == b'abc'
gz = bytes.fromhex('1f8b08000000000000034b4c4a0600c241243503000000')
assert zlib.decompress(gz, 31) == b'abc'
# bytes after the end of the stream are left
assert zlib.decompress(bytes.fromhex('789c4b4c4a0600024d0127') + b'tail') == b'abc'

# === checksums ===
assert zlib.crc32(b'hello') == 0x3610A686
assert zlib.crc32(b'lo', zlib.crc32(b'hel')) == zlib.crc32(b'hello')
assert zlib.adler32(b'Wikipedia') == 0x11E60398
assert zlib.adler32(b'') == 1
assert zlib.adler32(b'pedia', zlib.adler32(b'Wiki')) == zlib.adler32(b'Wikipedia')
assert zlib.adler32(bytes(100000)) == zlib.adler32(bytes(50000), zlib.adler32(bytes(50000)))

# === constants ===
assert zlib.MAX_WBITS == 15
assert zlib.DEFLATED == 8
assert zlib.Z_BEST_COMPRESSION == 9
assert zlib.Z_DEFAULT_COMPRESSION == -1

# === zlib.error ===
for data, wbits in [(b'not compressed', 15), (zlib.compress(text)[:20], 15), (gz[:-2], 31), (b'abc', 31)]:
    try:
        zlib.decompress(data, wbits)
    except zlib.error:
        pass
    else:
        assert False, 'expected zlib.error'
try:
    zlib.compress(b'x', 10)
except zlib.error:
    pass
else:
    assert False, 'expected zlib.error'
assert issubclass(zlib.error, Exception)
