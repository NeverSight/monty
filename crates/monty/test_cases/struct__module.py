import struct

# === standard layouts ===
assert struct.calcsize('<4I') == 16
assert struct.pack('<I', 0x41424344) == b'DCBA'
assert struct.pack('>I', 0x41424344) == b'ABCD'
assert struct.pack('!h', -2) == b'\xff\xfe'
assert struct.unpack('<4I', bytes(range(16))) == (0x03020100, 0x07060504, 0x0B0A0908, 0x0F0E0D0C)
assert struct.unpack('<q', b'\xff' * 8) == (-1,)
assert struct.unpack('<Q', b'\xff' * 8) == (2**64 - 1,)
assert struct.unpack('<?xB', b'\x02\x00\x07') == (True, 7)
assert struct.unpack('<d', struct.pack('<d', 1.5)) == (1.5,)
assert struct.unpack('<f', struct.pack('<f', 0.25)) == (0.25,)
assert struct.unpack('<e', struct.pack('<e', 1.5)) == (1.5,)
assert struct.pack('<e', 65504.0) == b'\xff\x7b'
assert struct.pack('<e', 2.0**-24) == b'\x01\x00'
assert struct.unpack('<c', b'z') == (b'z',)

# === byte strings ===
assert struct.pack('<4s', b'ab') == b'ab\x00\x00'
assert struct.pack('<2s', b'abcd') == b'ab'
assert struct.unpack('<3sI', b'abc\x01\x00\x00\x00') == (b'abc', 1)
assert struct.pack('<5p', b'abc') == b'\x03abc\x00'
assert struct.unpack('<5p', b'\x03abc\x00') == (b'abc',)
assert struct.pack('4s', bytearray(b'xy')) == b'xy\x00\x00'

# === native layouts align each field ===
assert struct.calcsize('@bi') == 8
assert struct.calcsize('@ib') == 5
assert struct.calcsize('=bi') == 5
assert struct.calcsize('bq') == 16
assert struct.unpack('@bi', struct.pack('@bi', 1, 2)) == (1, 2)

# === unpack_from, pack_into and iter_unpack ===
data = b'\x00\x01\x02\x03\x04\x05\x06\x07'
assert struct.unpack_from('<H', data, 2) == (0x0302,)
assert struct.unpack_from('<H', data, offset=-2) == (0x0706,)
buffer = bytearray(8)
assert struct.pack_into('<HI', buffer, 1, 0xBEEF, 7) is None
assert buffer == bytearray(b'\x00\xef\xbe\x07\x00\x00\x00\x00')
assert list(struct.iter_unpack('<H', data)) == [(0x0100,), (0x0302,), (0x0504,), (0x0706,)]
words = struct.iter_unpack('<I', data)
assert next(words) == (0x03020100,)
assert next(words) == (0x07060504,)

# === struct.error ===
for call in [
    lambda: struct.pack('<B', 256),
    lambda: struct.pack('<b', -129),
    lambda: struct.pack('<I', -1),
    lambda: struct.pack('<I', 'x'),
    lambda: struct.pack('<2I', 1),
    lambda: struct.unpack('<I', b'abc'),
    lambda: struct.unpack_from('<I', b'abcd', 1),
    lambda: struct.iter_unpack('<I', b'abcde'),
    lambda: struct.calcsize('<y'),
    lambda: struct.pack('<c', b'ab'),
]:
    try:
        call()
    except struct.error:
        pass
    else:
        assert False, 'expected struct.error'
assert issubclass(struct.error, Exception)
assert not issubclass(struct.error, ValueError)
