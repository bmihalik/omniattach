# SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
# SPDX-License-Identifier: Apache-2.0

import pathlib, sys, tempfile, unittest

sys.path.insert(0, str(pathlib.Path(__file__).parent))
import native_vs_source as nvs


class NativeVsSource(unittest.TestCase):
    def test_tokens_ignore_spacing_and_braces(self):
        self.assertEqual(nvs.tokens(r'\left( \frac{a}{b} \right) \,'), nvs.tokens(r'(\frac a b)'))
        self.assertEqual(nvs.score(r'\mathbf{x}_{t}', r'\boldsymbol x_t'), 1.0)

    def test_rows_split_outside_nested_environments(self):
        rows = nvs.top_rows(r'a &= \begin{cases} 1 \\ 2 \end{cases} \\ b &= c')
        self.assertEqual(len(rows), 2)
        self.assertIn(r'\end{cases}', rows[0])

    def test_numbered_rows_and_macros(self):
        tex = r'''\newcommand{\bx}{\mathbf{x}}
\begin{document}
\begin{equation} \bx = 1 \end{equation}
\begin{align} a &= b \\ c &= d \nonumber \\ e &= f \end{align}
\begin{align*} g = h \end{align*}
\end{document}'''
        with tempfile.TemporaryDirectory() as d:
            pathlib.Path(d, 'main.tex').write_text(tex)
            rows = nvs.numbered(nvs.read_tex(d))
        self.assertEqual(len(rows), 3)
        self.assertIn(r'\mathbf{x}', rows[0])


if __name__ == '__main__':
    unittest.main()
