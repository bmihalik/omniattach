# SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
# SPDX-License-Identifier: Apache-2.0

import json, pathlib, sys, tempfile, unittest

sys.path.insert(0, str(pathlib.Path(__file__).parent))
import image_equations as ie


class ImageEquations(unittest.TestCase):
    def test_crop_leaves_out_the_number(self):
        eq = {'bounds': {'left': 100, 'bottom': 500, 'right': 400, 'top': 520}, 'source_sequences': [1, 2]}
        elements = {1: {'text': 'x', 'bounds': {'left': 100}}, 2: {'text': '(3)', 'bounds': {'left': 380}}}
        x, top, w, h = ie.crop_box(eq, elements)
        self.assertEqual((x, top, h), (98, 521.5, 23))
        self.assertAlmostEqual(x + w, 378.5)

    def test_score_by_number(self):
        with tempfile.TemporaryDirectory() as d:
            pathlib.Path(d, 'items.json').write_text(json.dumps([{'id': 'a', 'truth': r'x^{2}'}, {'id': 'b', 'truth': 'y'}]))
            result = pathlib.Path(d, 'r.json')
            result.write_text(json.dumps({'equations': [
                {'number': '1', 'latex': 'x^2', 'image_sequence': 4},
                {'number': '2', 'latex': 'y', 'image_sequence': None}]}))
            self.assertEqual(ie.score_result(d, result), [1.0, 0.0])


if __name__ == '__main__':
    unittest.main()
