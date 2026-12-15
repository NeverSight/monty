# === Modular inverse: a negative exponent with a modulus ===
assert pow(7, -1, 256) == 183, 'inverse modulo a power of two'
assert 7 * pow(7, -1, 256) % 256 == 1, 'inverse times base'
assert pow(3, -1, 7) == 5, 'inverse modulo a prime'
assert pow(3, -2, 7) == 4, 'an exponent other than -1'
assert pow(3, -1, -7) == -2, 'a negative modulus keeps its sign'
assert pow(-3, -1, 7) == 2, 'a negative base'
assert pow(10, -1, 1) == 0, 'modulus one'
assert pow(10, -1, -1) == 0, 'modulus minus one'
assert pow(1, -5, 9) == 1, 'one is its own inverse'
assert pow(True, -1, 5) == 1, 'bool base'
assert pow(8, -1, 1) == 0 and pow(0, -1, 1) == 0, 'zero modulo one'

# === The affine and linear-congruential inversions a checker is undone with ===
m = 2**32
a, c = 1664525, 1013904223
state = 0x1234ABCD
following = (a * state + c) % m
assert (following - c) * pow(a, -1, m) % m == state, 'linear congruential step undone'
assert [(5 * x + 8) % 26 for x in range(26)] != list(range(26))
assert all(pow(5, -1, 26) * ((5 * x + 8) % 26 - 8) % 26 == x for x in range(26)), 'affine cipher undone'

# === Arbitrary precision ===
mersenne = 2**127 - 1
assert pow(3, -1, mersenne) * 3 % mersenne == 1, 'inverse modulo a 127-bit prime'
field = 2**255 - 19
value = 2**200 + 1
assert pow(value, -1, field) * value % field == 1, 'inverse modulo a 255-bit prime'
assert pow(value, -3, field) == pow(pow(value, -1, field), 3, field), 'negative power is a power of the inverse'
e, phi = 65537, (2**31 - 2) * (2**61 - 2)
d = pow(e, -1, phi)
assert 0 < d < phi and d * e % phi == 1, 'private exponent of a small key'
assert pow(2**64 + 13, -1, 2**64) == pow(13, -1, 2**64), 'the base is reduced first'
