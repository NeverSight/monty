# randrange and randint take bounds and steps of any size, and a seeded
# generator draws what CPython 3.14's does.
import random

random.seed(1234)
assert [random.randrange(1 << 63) for _ in range(3)] == [
    2155511622373988895,
    1672079305790387732,
    644274044980223449,
]
assert [random.randrange(-(1 << 63), 1 << 63) for _ in range(2)] == [3561834231341225362, 4915705613904916461]
assert random.randrange(0, 1 << 200, 1 << 100) == 1467919393363821236885973073827298464333085857975819139284992
assert random.randrange(1 << 130) == 242760884389105508826950025568984739167
assert random.randint(-(1 << 70), 1 << 70) == 1031400168005977817436
assert random.randrange(10, -(1 << 80), -(1 << 64)) == -165780888990427740372982

r = random.Random(7)
assert r.randrange(1 << 64) == 17485029721327973432
assert r.randint(1 << 65, 1 << 66) == 48901109844119070478

# Small and large ranges draw from one stream.
random.seed(5)
assert (random.randrange(1000), random.randrange(1 << 63), random.randrange(1000)) == (637, 535051974151811365, 860)

try:
    random.randrange(1 << 70, 5)
    assert False, 'expected ValueError'
except ValueError as e:
    assert str(e) == 'empty range in randrange(1180591620717411303424, 5)', str(e)
try:
    random.randrange(5, 1 << 70, 0)
    assert False, 'expected ValueError'
except ValueError as e:
    assert str(e) == 'zero step for randrange()', str(e)
try:
    random.randrange(2.5, 1 << 70)
    assert False, 'expected TypeError'
except TypeError as e:
    assert str(e) == "'float' object cannot be interpreted as an integer", str(e)
try:
    random.randint(1 << 70, 1)
    assert False, 'expected ValueError'
except ValueError as e:
    assert str(e) == 'empty range in randint(1180591620717411303424, 1)', str(e)
