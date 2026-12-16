# `struct` module

- `calcsize`, `pack`, `pack_into`, `unpack`, `unpack_from` and `iter_unpack` are provided; the `Struct` class is not.
- The codes are `x c b B ? h H i I l L q Q n N e f d s p P`.
    Native layouts (`@` or no prefix) use this host's sizes and alignment, so `l` and `L` are 8 bytes on 64-bit Unix
    and 4 on Windows, as in CPython.
- `pack_into` writes into a `bytearray`; other writable buffers are not supported.
- `iter_unpack` builds every tuple when it is called, so a buffer too large for the memory limit fails there rather
    than partway through the iteration.
