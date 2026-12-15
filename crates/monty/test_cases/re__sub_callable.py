# re.sub and Pattern.sub call a callable repl with each match, as CPython does.
import re

assert re.sub(r'\d+', lambda m: str(int(m.group(0)) * 2), 'a1b22') == 'a2b44'
assert re.compile(r'\d+').sub(lambda m: str(int(m.group()) * 2), 'x1y22z', 1) == 'x2y22z'
assert re.compile(r'\d+').sub(lambda m: '#', 'x1y22z', count=0) == 'x#y#z'

# The match carries its groups; None from repl adds nothing.
assert re.sub('(a)(n)?', lambda m: m.group(2) or '-', 'banana', count=2) == 'bnna'
assert re.sub('a', lambda m: None, 'banana') == 'bnn'
assert re.sub(r'(?P<word>\w+)', lambda m: m.group('word').upper(), 'ab cd') == 'AB CD'
assert re.sub(r'(\d)', lambda m: '<%s>' % (m.span(),), 'a1') == 'a<(1, 2)>'

# Empty matches follow the template path's positions.
assert re.sub('x*', lambda m: '<' + m.group() + '>', 'abxd') == re.sub('x*', r'<\g<0>>', 'abxd')

# A negative count calls nothing.
calls = []
assert re.sub('a', lambda m: calls.append(m) or 'b', 'aaa', count=-1) == 'aaa'
assert calls == []

# A function defined in the script works as well as a lambda, also one that
# keeps state between calls.
seen = []


def number(m):
    seen.append(m.group(0))
    return '%s%d' % (m.group(0), len(seen))


assert re.sub(r'[a-z]', number, 'a-b-c') == 'a1-b2-c3'
assert seen == ['a', 'b', 'c']

# A deref pattern rewritten into an index, as in decompiled code.
expr = '*(u8 *)((uptr)(arg0) + 0x1f) ^ *(u8 *)((uptr)(arg0) + 3)'
rewritten = re.sub(
    r'\*\(u8 \*\)\(\(uptr\)\(arg0\) \+ (0x[0-9A-Fa-f]+|\d+)\)',
    lambda m: 'b[%d]' % int(m.group(1), 0),
    expr,
)
assert rewritten == 'b[31] ^ b[3]', rewritten

# A non-str result fails the join, as in CPython.
try:
    re.sub('a', lambda m: 5, 'banana')
    assert False, 'expected TypeError'
except TypeError as e:
    assert str(e) == 'sequence item 1: expected str instance, int found', str(e)

# An exception in repl propagates.
try:
    re.sub('a', lambda m: 1 / 0, 'banana')
    assert False, 'expected ZeroDivisionError'
except ZeroDivisionError:
    pass
