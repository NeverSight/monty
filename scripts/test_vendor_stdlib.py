"""Regression tests for the vendored CPython test archive."""

import hashlib
import io
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from run_stdlib_suite import monty_sources
from vendor_stdlib import open_test_archive


class StdlibArchiveTests(unittest.TestCase):
    def test_archive_rejects_unverified_downloads_and_cache_hits(self) -> None:
        expected = hashlib.sha256(b'expected archive').hexdigest()
        error = f'has SHA-256 [0-9a-f]+, expected {expected}'
        with TemporaryDirectory() as temp, patch('vendor_stdlib.TEST_WORK', Path(temp)):
            cached = Path(temp) / 'cache' / 'example.tar.gz'
            with (
                patch('vendor_stdlib.urllib.request.urlopen', return_value=io.BytesIO(b'wrong download')),
                self.assertRaisesRegex(SystemExit, error),
                open_test_archive('example', expected),
            ):
                self.fail('unverified download opened')
            self.assertFalse(cached.exists())

            cached.write_bytes(b'wrong cache entry')
            with self.assertRaisesRegex(SystemExit, error), open_test_archive('example', expected):
                self.fail('unverified cache entry opened')


class StdlibBatchTests(unittest.TestCase):
    def test_batching_preserves_selected_methods_in_order(self) -> None:
        cases = [(f'suite.Case.test_{i}', 'Case', f'test_{i}') for i in range(6)]
        exclude = {'suite.Case.test_1': 'excluded'}
        with patch('run_stdlib_suite.discover', return_value=cases):
            batches = monty_sources('', '', 'suite', exclude, batch_size=2, report_excluded=False)
        self.assertEqual(len(batches), 3)
        calls = [line for batch in batches for line in batch.splitlines() if line.startswith('_monty_run_unittest(')]
        self.assertEqual(calls, [f"_monty_run_unittest(_monty_suite.Case, 'test_{i}')" for i in (0, 2, 3, 4, 5)])
