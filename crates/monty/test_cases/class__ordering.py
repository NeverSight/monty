# User ordering methods, their reflection and their results.


class Version:
    def __init__(self, major, minor):
        self.key = (major, minor)

    def __lt__(self, other):
        if isinstance(other, Version):
            return self.key < other.key
        return NotImplemented

    def __gt__(self, other):
        if isinstance(other, Version):
            return self.key > other.key
        if isinstance(other, int):
            return self.key[0] > other
        return NotImplemented

    def __le__(self, other):
        return 'le-result'


a, b = Version(1, 2), Version(1, 10)
assert a < b
assert not (b < a)
assert b > a
assert sorted([b, a]) == [a, b]
assert max([a, b]) is b
# int < Version declines; Version.__gt__ answers the reflected question.
assert 0 < a
assert not (5 < a)
# A result that is not a bool is kept as returned.
assert (a <= b) == 'le-result'

# Without an ordering method the comparison still raises.
class Plain:
    pass


try:
    Plain() < Plain()
except TypeError as error:
    assert "'<' not supported between instances of 'Plain' and 'Plain'" in str(error)
else:
    assert False, 'expected TypeError'

# min and max ask `<` and `>` with the candidate on the left, so the user
# methods answer and ties keep the first item.
assert min([b, a]) is a
assert min(a, b) is a
assert max([a, Version(1, 10), b], key=lambda v: v.key[1]).key == (1, 10)
assert min([b, a], key=lambda v: v.key) is a
first, second = Version(2, 0), Version(2, 0)
assert max([first, second]) is first
assert min([first, second]) is first
nan = float('nan')
assert max([1.0, nan, 2.0]) == 2.0
assert max([nan, 1.0]) is nan
try:
    max(1, 'a')
except TypeError as error:
    assert str(error) == "'>' not supported between instances of 'str' and 'int'", str(error)
else:
    assert False, 'expected TypeError'
try:
    min([1, 'a'])
except TypeError as error:
    assert str(error) == "'<' not supported between instances of 'str' and 'int'", str(error)
else:
    assert False, 'expected TypeError'
try:
    max([Plain(), Plain()])
except TypeError as error:
    assert str(error) == "'>' not supported between instances of 'Plain' and 'Plain'", str(error)
else:
    assert False, 'expected TypeError'
