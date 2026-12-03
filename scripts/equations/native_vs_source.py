# SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
# SPDX-License-Identifier: Apache-2.0

"""Score `omniattach pdf-equations` against a paper's LaTeX source.

Usage: native_vs_source.py PAPER.pdf SOURCE_DIR [--binary target/debug/omniattach] [-v]

SOURCE_DIR is an unpacked arXiv e-print (https://arxiv.org/e-print/<id>).
Numbered display rows (equation, align, eqnarray, gather, multline, and
starred environments with \\tag) are matched by equation number; both sides
are tokenized without spacing, \\left/\\right and braces, and compared with
difflib's ratio. Simple \\newcommand macros are expanded.
"""
import json, re, subprocess, sys, difflib, glob, os

def read_tex(d):
    # The main file has \begin{document}; e-prints may also ship templates
    # that do, so take the largest.
    main, size = None, -1
    for t in glob.glob(f'{d}/**/*.tex', recursive=True):
        s = open(t, errors='ignore').read()
        if r'\begin{document}' in s and len(s) > size:
            main, size = t, len(s)
    s = open(main, errors='ignore').read()
    def inc(m):
        name = m.group(1)
        for c in (f'{d}/{name}', f'{d}/{name}.tex'):
            if os.path.isfile(c): return open(c, errors='ignore').read()
        return ''
    for _ in range(3):
        s = re.sub(r'\\(?:input|include)\{([^}]*)\}', inc, s)
    s = re.sub(r'(?<!\\)%.*', '', s)
    return s

def macros(s):
    out = {}
    for m in re.finditer(r'\\(?:re)?newcommand\*?\{?\\([A-Za-z]+)\}?\s*(?:\[(\d)\])?\s*\{', s):
        name, nargs = m.group(1), int(m.group(2) or 0)
        i = m.end(); depth = 1; j = i
        while j < len(s) and depth:
            if s[j] == '{': depth += 1
            elif s[j] == '}': depth -= 1
            j += 1
        out[name] = (nargs, s[i:j-1])
    for m in re.finditer(r'\\def\\([A-Za-z]+)\{', s):
        i = m.end(); depth = 1; j = i
        while j < len(s) and depth:
            if s[j] == '{': depth += 1
            elif s[j] == '}': depth -= 1
            j += 1
        out.setdefault(m.group(1), (0, s[i:j-1]))
    for m in re.finditer(r'\\DeclareMathOperator\*?\{\\([A-Za-z]+)\}\{([^}]*)\}', s):
        out[m.group(1)] = (0, r'\mathrm{' + m.group(2) + '}')
    return out

def arg(s, i):
    while i < len(s) and s[i] == ' ': i += 1
    if i < len(s) and s[i] == '{':
        depth = 1; j = i + 1
        while j < len(s) and depth:
            if s[j] == '{': depth += 1
            elif s[j] == '}': depth -= 1
            j += 1
        return s[i+1:j-1], j
    return s[i:i+1], i + 1

def expand(s, ms):
    for _ in range(6):
        out = []; i = 0; changed = False
        while i < len(s):
            m = re.match(r'\\([A-Za-z]+)', s[i:])
            if m and m.group(1) in ms:
                n, body = ms[m.group(1)]; j = i + m.end(); args = []
                for _ in range(n):
                    a, j = arg(s, j); args.append(a)
                for k, a in enumerate(args): body = body.replace(f'#{k+1}', a)
                out.append(' ' + body + ' '); i = j; changed = True
            elif m:
                out.append(m.group(0)); i += m.end()
            else:
                out.append(s[i]); i += 1
        s = ''.join(out)
        if not changed: break
    return s

def top_rows(content):
    """Split align-like content at row breaks outside nested environments (cases, array)."""
    rows, depth, start = [], 0, 0
    for m in re.finditer(r'\\(begin|end)\{[^}]*\}|\\\\', content):
        if m.group(1) == 'begin':
            depth += 1
        elif m.group(1) == 'end':
            depth -= 1
        elif depth == 0:
            rows.append(content[start:m.start()])
            start = m.end()
    rows.append(content[start:])
    return rows


def numbered(s):
    ms = macros(s)
    body = s[s.find(r'\begin{document}'):]
    body = re.sub(r'\\begin\{appendix\}|\\appendix', '', body)
    eqs = []
    env = re.compile(r'\\begin\{(equation|align|eqnarray|gather|multline|alignat)(\*?)\}(.*?)\\end\{\1\2\}', re.S)
    for m in env.finditer(body):
        content = m.group(3)
        starred = bool(m.group(2))
        if m.group(1) == 'equation' or re.search(r'\\begin\{(split|aligned)\}', content):
            rows = [content]
        else:
            rows = top_rows(content)
        pending = ''
        for r in rows:
            if not r.strip(): continue
            if re.search(r'\\(nonumber|notag)', r) or (starred and not re.search(r'\\(eqnr|tag)\b', r)):
                if starred: pending += ' ' + r
                continue
            r = re.sub(r'\\eqnr', '', pending + ' ' + r if starred else r)
            pending = ''
            r = re.sub(r'\\tag\{[^}]*\}', '', r)
            eqs.append(expand(r, ms))
    return eqs

SPACING = {r'\,', r'\;', r'\!', r'\:', r'\quad', r'\qquad', '~', r'\ ', r'\left', r'\right', r'\big', r'\Big', r'\bigg', r'\Bigg',
           r'\bigl', r'\bigr', r'\Bigl', r'\Bigr', r'\biggl', r'\biggr', r'\displaystyle', r'\textstyle', r'\limits', r'\nolimits',
           r'\nonumber', r'\notag', '&', r'\\', r'\mathrm', r'\text', r'\textrm', r'\operatorname', r'\operatorname*', r'\mathop', r'\rm',
           r'\mathit', r'\it', r'\textnormal', r'\mbox', r'\hbox', r'\begin', r'\end', r'\split', r'\aligned', r'\matrix'}
ALIAS = {r'\le': r'\leq', r'\ge': r'\geq', r'\ne': r'\neq', r'\rightarrow': r'\to', r'\bm': r'\B', r'\mathbf': r'\B',
         r'\boldsymbol': r'\B', r'\bf': r'\B', r'\lVert': r'\|', r'\rVert': r'\|', r'\Vert': r'\|', r'\vert': '|', r'\lvert': '|',
         r'\rvert': '|', r'\mid': '|', r'\dots': r'\ldots', r'\cdots': r'\ldots', r'\eqqcolon': '=:', r'\coloneqq': ':=',
         r'\epsilon': r'\epsilon', r'\varepsilon': r'\epsilon', r'\ast': '*', r'\widehat': r'\hat', r'\widetilde': r'\tilde',
         r'\overline': r'\bar', r'\lbrace': r'\{', r'\rbrace': r'\}', r'\dfrac': r'\frac', r'\tfrac': r'\frac', r'\surd': r'\sqrt',
         r'\mathbbm': r'\mathbb', r'\vphantom': '', r'\phantom': ''}

def tokens(s):
    s = re.sub(r'\\label\{[^}]*\}', '', s)
    s = re.sub(r'\\(begin|end)\{[a-z*]*\}', '', s)
    s = s.replace('...', r'\ldots')
    out = []
    for t in re.findall(r'\\[A-Za-z]+\*?|\\.|\S', s):
        t = ALIAS.get(t, t)
        if t in SPACING or t in '{}' or t == '': continue
        if t in (',', '.') and False: continue
        out.append(t)
    while out and out[-1] in (',', '.', ';'): out.pop()
    return out

def score(a, b):
    return difflib.SequenceMatcher(None, tokens(a), tokens(b), autojunk=False).ratio()

def main(argv):
    import argparse
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument('pdf'); p.add_argument('source')
    p.add_argument('--binary', default='target/debug/omniattach')
    p.add_argument('-v', action='store_true', help='print every equation')
    p.add_argument('extra', nargs='*', help='more pdf-equations arguments, after --')
    a = p.parse_args(argv)
    truth = numbered(read_tex(a.source))
    out = subprocess.run([a.binary, 'pdf-equations', a.pdf, *a.extra], capture_output=True, text=True, check=True)
    found = {e['number']: e for e in json.loads(out.stdout)['equations'] if e['number']}
    scores = []
    for k, t in enumerate(truth, 1):
        e = found.get(str(k))
        sc = score(e['latex'], t) if e else 0.0
        scores.append(sc)
        if a.v:
            print(f'({k}) {sc:.2f}\n   truth: {" ".join(tokens(t))[:220]}\n   ours:  {" ".join(tokens(e["latex"]))[:220] if e else "-"}')
    n = len(truth)
    print(f'{os.path.basename(a.pdf)}: numbered={n} found={sum(1 for k in range(1, n + 1) if str(k) in found)} '
          f'mean={sum(scores) / max(n, 1):.3f} >=0.9: {sum(s >= 0.9 for s in scores)} >=0.75: {sum(s >= 0.75 for s in scores)}')


if __name__ == '__main__':
    main(sys.argv[1:])
