# A generator expression is an iterator. Monty computes its items eagerly,
# and the checks below hold for a lazy generator as well.
gen = (x * 2 for x in range(5))
assert iter(gen) is gen
assert next(gen) == 0
assert list(gen) == [2, 4, 6, 8]
assert list(gen) == []
assert next(gen, 'done') == 'done'

# The common use: the first item that satisfies a condition, or a default.
assert next(x for x in [1, 2, 3] if x > 1) == 2
assert next((x for x in [1, 2, 3] if x > 5), None) is None
rows = [[0, 1], [3, 0]]
assert next((r for r in range(2) if rows[r][0]), None) == 1

# Consumers that take an iterable take it.
data = b'\x01\x02\x03'
assert bytes(b ^ 0xFF for b in data) == b'\xfe\xfd\xfc'
assert ''.join(chr(c) for c in [104, 105]) == 'hi'
assert sum(x for x in range(4)) == 6
assert sorted((x for x in [3, 1, 2]), reverse=True) == [3, 2, 1]
assert dict((k, k * k) for k in range(3)) == {0: 0, 1: 1, 2: 4}
