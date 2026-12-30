"""No external data or compiler needed for the resource ingestion checks."""
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import zlib

from tools import versus_assets as assets


class LocalAssets(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.target = self.root / "build"
        self.source = self.root / "upstream"
        self.td = self.source / "kasugai/crates/engine/data/td_templates.json"
        self.zx = self.source / "zxcl/data/values.zlib"
        for path in (self.td, self.zx):
            path.parent.mkdir(parents=True)
        self.td.write_bytes(b"[]")
        self.zx.write_bytes(zlib.compress(b"body"))
        pins = {"td_templates.json": (2, assets.sha(b"[]")), "values.bin": (4, assets.sha(b"body"))}
        changes = patch.multiple(assets, INPUTS=pins, ZX_SIZE=4)
        changes.start()
        self.addCleanup(changes.stop)

    def test_source_data_and_cache_are_verified_independently(self):
        folder = assets.prepare(self.source, self.target)
        self.assertEqual((folder / "values.bin").read_bytes(), b"body")
        self.td.write_bytes(b"{}")
        with self.assertRaisesRegex(ValueError, "checksum"):
            assets.prepare(self.source, self.target)
        self.assertEqual(assets.prepare(None, self.target), folder)
        (folder / "values.bin").write_bytes(b"xxxx")
        with self.assertRaisesRegex(ValueError, "checksum"):
            assets.prepare(None, self.target)

    def test_bounded_single_stream_no_partial_import(self):
        for packed in (zlib.compress(b"large"), zlib.compress(b"body") + b"tail",
                       zlib.compress(b"body")[:-1], zlib.compress(b"fake")):
            with self.subTest(packed=packed):
                self.zx.write_bytes(packed)
                with self.assertRaises(ValueError):
                    assets.prepare(self.source, self.target)
                self.assertFalse((self.target / "inputs").exists())

    def test_does_not_replace_a_conflicting_cache(self):
        folder = assets.prepare(self.source, self.target)
        cached = folder / "td_templates.json"
        cached.write_bytes(b"{}")
        with self.assertRaises(ValueError):
            assets.prepare(self.source, self.target)
        self.assertEqual(cached.read_bytes(), b"{}")

    def test_does_not_follow_input_links(self):
        self.td.unlink()
        self.td.symlink_to(self.zx)
        with self.assertRaisesRegex(ValueError, "regular file"):
            assets.prepare(self.source, self.target)
