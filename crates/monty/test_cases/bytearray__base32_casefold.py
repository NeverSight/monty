# The casefold truth test rewrites the input; the results show when the input
# is read relative to that test, as in CPython.
import base64


class Casefold:
    def __bool__(self):
        encoded[:] = b'MI======'
        return False


encoded = bytearray(b'ME======')
assert base64.b32decode(encoded, casefold=Casefold()) == b'b'
encoded[:] = b'ME======'
assert base64.b32decode(encoded, casefold=Casefold(), map01=b'I') == b'a'
