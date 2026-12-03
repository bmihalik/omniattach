# SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
# SPDX-License-Identifier: Apache-2.0

"""Image-equation test document from real papers, and its scorer.

Usage:
  image_equations.py build SAMPLES SOURCES OUT_DIR [--binary target/debug/omniattach]
                           [--inspect target/debug/examples/pdf-inspect]
  image_equations.py score OUT_DIR RESULT.json [-v]

`build` crops numbered TeX display equations (bounds from `omniattach
pdf-equations`) out of arXiv PDFs at 300 dpi with pdftoppm and places the
crops as images between prose lines, with the `(n)` number as text, like a
Word document with equation images. A small inline icon and a figure are
added as non-equations. It writes OUT_DIR/image-equations.pdf and
OUT_DIR/items.json (crop, size, LaTeX truth from the arXiv source).

SAMPLES holds arxiv-2006.11239.pdf and arxiv-1312.6114.pdf
(https://arxiv.org/pdf/<id>); SOURCES/<id>/ the unpacked e-prints
(https://arxiv.org/e-print/<id>).

`score` compares the recognized image equations of
`omniattach pdf-equations OUT_DIR/image-equations.pdf --recognize-images`
with the truth, by equation number, using native_vs_source's tokens.
"""
import argparse
import json
import os
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from native_vs_source import numbered, read_tex, score, tokens  # noqa: E402

PAPERS = [
    ('2006.11239', ['1', '2', '3', '4', '8', '10', '11', '12', '14', '15', '16', '17']),
    ('1312.6114', ['1', '2', '3', '6', '7', '10', '11', '24']),
]
DPI = 300
PROSE = ('The model is trained by minimising the objective below, where each term is '
         'computed from the quantities introduced above.')


def crop_box(equation, elements):
    """Equation bounds in PDF points without its `(n)`: (x, top, width, height)."""
    b = equation['bounds']
    runs = [elements[s] for s in equation['source_sequences'] if s in elements and elements[s].get('bounds')]
    paren = [r['bounds']['left'] for r in runs
             if (r.get('text') or '').strip().startswith('(')
             and r['bounds']['left'] > b['left'] + 0.6 * (b['right'] - b['left'])]
    right = (max(paren) if paren else b['right']) - 1.5
    return b['left'] - 2, b['top'] + 1.5, right - b['left'] + 2, b['top'] - b['bottom'] + 3


def build(samples, sources, out, binary, inspect):
    from PIL import Image
    from reportlab import rl_config
    rl_config.useA85 = 0  # the image exporter reads single-filter streams only
    from reportlab.lib.utils import ImageReader
    from reportlab.pdfgen.canvas import Canvas
    os.makedirs(out, exist_ok=True)
    items = []
    for paper, wanted in PAPERS:
        pdf = os.path.join(samples, f'arxiv-{paper}.pdf')
        truth = numbered(read_tex(os.path.join(sources, paper)))
        scan = json.loads(subprocess.run([binary, 'pdf-equations', pdf], capture_output=True,
                                         text=True, check=True).stdout)['equations']
        inspection = subprocess.run([inspect, pdf], capture_output=True, text=True, check=True)
        elements = {e['sequence']: e for e in json.loads(inspection.stdout)['elements']}
        left = list(wanted)
        for e in scan:
            if e['number'] not in left:
                continue
            left.remove(e['number'])
            x, top, w, h = crop_box(e, elements)
            stem = os.path.join(out, f'{paper}-{e["number"]}')
            subprocess.run(['pdftoppm', '-r', str(DPI), '-png', '-singlefile', '-f', str(e['page']),
                            '-l', str(e['page']), '-x', str(int(x * DPI / 72)),
                            '-y', str(int((792 - top) * DPI / 72)), '-W', str(int(w * DPI / 72)),
                            '-H', str(int(h * DPI / 72)), pdf, stem], check=True)
            items.append({'id': f'{paper}-{e["number"]}', 'png': stem + '.png', 'w': w, 'h': h,
                          'truth': truth[int(e['number']) - 1]})
    canvas = Canvas(os.path.join(out, 'image-equations.pdf'), pagesize=(612, 792), invariant=1)
    y = 740
    for n, item in enumerate(items, 1):
        if y - item['h'] - 40 < 60:
            canvas.showPage()
            y = 740
        canvas.setFont('Times-Roman', 10)
        for _ in range(2):
            canvas.drawString(72, y, PROSE)
            y -= 13
        y -= 6
        canvas.drawImage(ImageReader(item['png']), 306 - item['w'] / 2, y - item['h'], item['w'], item['h'])
        canvas.setFont('Times-Roman', 10)
        canvas.drawRightString(540, y - item['h'] / 2 - 3, f'({n})')
        y -= item['h'] + 8
        if n == 4:
            canvas.drawString(72, y, 'Click the icon')
            canvas.drawImage(ImageReader(items[0]['png']), 140, y - 2, 14, 10)
            canvas.drawString(158, y, 'to show the settings panel of the viewer.')
            y -= 20
            figure = os.path.join(out, 'figure.png')
            Image.new('RGB', (600, 400), (200, 220, 240)).save(figure)
            canvas.drawImage(ImageReader(figure), 156, y - 200, 300, 200)
            y -= 215
            canvas.drawString(72, y, 'Figure 1: A figure that is not an equation.')
            y -= 20
    canvas.save()
    with open(os.path.join(out, 'items.json'), 'w') as f:
        json.dump(items, f, indent=1)
    print(f'{len(items)} equation images')


def score_result(out, result, verbose=False):
    items = json.load(open(os.path.join(out, 'items.json')))
    found = {e['number']: e for e in json.load(open(result))['equations'] if e.get('image_sequence') is not None}
    scores = []
    for k, item in enumerate(items, 1):
        e = found.get(str(k))
        s = score(e['latex'], item['truth']) if e else 0.0
        scores.append(s)
        if verbose:
            print(f'({k}) {item["id"]} {s:.2f}\n   truth: {" ".join(tokens(item["truth"]))[:200]}\n'
                  f'   model: {" ".join(tokens(e["latex"]))[:200] if e else "-"}')
    n = max(len(items), 1)
    line = (f'images={len(items)} detected={len(found)} mean={sum(scores) / n:.3f} '
            f'>=0.9: {sum(s >= 0.9 for s in scores)} >=0.75: {sum(s >= 0.75 for s in scores)}')
    print(line)
    return scores


def main(argv):
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = p.add_subparsers(dest='command', required=True)
    b = sub.add_parser('build')
    b.add_argument('samples'); b.add_argument('sources'); b.add_argument('out')
    b.add_argument('--binary', default='target/debug/omniattach')
    b.add_argument('--inspect', default='target/debug/examples/pdf-inspect',
                   help='cargo build -p omniattach-documents --features pdf --example pdf-inspect')
    s = sub.add_parser('score')
    s.add_argument('out'); s.add_argument('result'); s.add_argument('-v', action='store_true')
    a = p.parse_args(argv)
    if a.command == 'build':
        build(a.samples, a.sources, a.out, a.binary, a.inspect)
    else:
        score_result(a.out, a.result, a.v)


if __name__ == '__main__':
    main(sys.argv[1:])
