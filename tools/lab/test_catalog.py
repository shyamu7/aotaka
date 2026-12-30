"""Exercise the native batch resolver and inherited files with an isolated catalog."""
import json
import shutil
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tools.lab import Lab, ROOT, matches


class NativeCatalogTests(unittest.TestCase):
    def test_batch_matches_single_resolution_and_restores_optional_fields(self):
        lab = Lab()
        paths = sorted(lab.matches.glob("*.toml"))[:32]
        expected = [matches.resolve(lab, ["--match-config", str(path)]) for path in paths]
        with patch.object(lab, "invoke", wraps=lab.invoke) as invoke:
            rows = list(matches._catalog_batch(lab, paths))
        self.assertEqual(invoke.call_count, 1)
        self.assertEqual([json.loads(line) for _, line in rows], expected)
        for config in expected:
            view = matches.snapshot(config)
            for seat in ("left", "right"):
                self.assertTrue({"donation", "finisher"} <= view[seat]["campaign"].keys())

    def test_batch_isolates_errors_and_reloads_inherited_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "config"
            shutil.copytree(ROOT / "config", root)
            lab = Lab(match_dir=root / "matches")
            for i in range(33):
                shutil.copyfile(lab.matches / "s1-continuous.toml", lab.matches / f"extra-{i}.toml")
            (lab.matches / "invalid.toml").write_text("not a config")
            with patch.object(lab, "invoke", wraps=lab.invoke) as invoke:
                entries, errors = matches.profiles(lab, "test")
            total = len(list(lab.matches.glob("*.toml")))
            self.assertEqual(len(entries), total - 1)
            self.assertEqual(invoke.call_count, (total + 31) // 32)
            self.assertEqual(len(errors), 1)
            self.assertIn("invalid.toml", errors[0])
            self.assertNotIn(tmp, errors[0])
            parent = root / "styles" / "continuous.toml"
            parent.write_text(parent.read_text().replace("pc_samples = 16", "pc_samples = 17"))
            updated, _ = matches.profiles(lab, "test")
            self.assertNotEqual(entries, updated)
