# `zlib` module

- `compress`, `decompress`, `crc32` and `adler32` are provided, with `MAX_WBITS`, `DEFLATED`, `DEF_MEM_LEVEL`,
    `DEF_BUF_SIZE`, `Z_NO_COMPRESSION`, `Z_BEST_SPEED`, `Z_BEST_COMPRESSION` and `Z_DEFAULT_COMPRESSION`.
    The streaming `compressobj` and `decompressobj` are not.
- `wbits` selects zlib (`9` to `15`, or `0` to decompress with the window the header names), raw deflate (`-9` to
    `-15`), gzip (`25` to `31`) or, to decompress, either zlib or gzip (`40` to `47`).
- `compress` produces a valid stream that can differ byte for byte from CPython's, whose zlib chooses other matches.
    Decompressing it gives the same data.
- `decompress` grows its output under the memory limit; a stream that expands past it raises `MemoryError`.
    `bufsize` is accepted and has no effect.
- Error messages name zlib's error codes as CPython does for the common cases (a bad header, a corrupt or truncated
    stream, a wrong check value); other wordings can differ.
