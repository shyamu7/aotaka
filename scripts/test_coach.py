"""No games are launched. Check paired tournament isolation and promotion."""
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import evolve


class LeagueTests(unittest.TestCase):
    def test_same_training_supplies_and_disjoint_validation(self):
        runs = []
        def fake(root, folder, child, rival, start, pairs, jobs, styles):
            runs.append((start, styles, child.name))
            return dict(W=6, L=1, side1=dict(sent=30), side2=dict(sent=25))
        with tempfile.TemporaryDirectory() as folder, patch.object(evolve,'batch',fake):
            root = Path(folder)
            evolve.save(root/'v0.json', {})
            evolve.save(root/'space.json', {k: [10, 0, 20] for k in evolve.STEP})
            evolve.league(root, 2, 5, 100, 1, ['bag','pc'])
            self.assertEqual([r[0] for r in runs], [100,100,105,105,110,115,115,120,120,125,130])
            self.assertEqual(runs[-1][1], ('coach','coach'))
            self.assertTrue(evolve.load(root/'r01/decision.json')['promoted'])
            self.assertNotEqual(evolve.load(root/'r01/plus.json'), evolve.load(root/'r01/minus.json'))

    def test_gate_rejects_net_loss_and_narrow_wins(self):
        for wins, sent in [(8,10), (3,20)]:
            self.assertFalse(evolve.promote(dict(W=wins,L=0,side1=dict(sent=sent),side2=dict(sent=10))))
