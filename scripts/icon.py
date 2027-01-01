#!/usr/bin/env python3
"""Draw the icon: icon.py icon | small | banner (the moving picture at the top of README.md) as SVG, or ico PNG... as one .ico; scripts/icon-macos.sh makes the rest.

One solid that is a square from the front, a circle from above and a triangle from the side, as in the three views of a
drawing: the hull of a circle and of a line as long as its diameter above it. The icon is the view from the front.
"""
import html, math, pathlib, re, struct, sys

HOLD = 0.34  # of each third of the turn, standing still
DARK = (14, 17, 22)
SHADES = [(0, (92, 72, 240)), (0.3, (47, 107, 255)), (0.62, (18, 181, 234)), (0.85, (79, 220, 140)), (1, (150, 245, 185))]

dot = lambda a, b: sum(x * y for x, y in zip(a, b))
sub = lambda a, b: [x - y for x, y in zip(a, b)]
turned = lambda m, p: [dot(r, p) for r in m]


def normal(a, b, c):
    u, v = sub(b, a), sub(c, a)
    n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
    k = math.copysign(math.hypot(*n), dot(n, sub(a, (0, 0, -0.4))))  # away from a point inside
    return [x / k for x in n]


def solid(sides):
    """The faces with their normals. A face of the cone has several points on the circle, so that the outline stays round."""
    fine, line = 64 // sides, [(-1, 0, 1), (1, 0, 1)]
    ring = [(math.cos(math.pi * k / 32), math.sin(math.pi * k / 32), -1) for k in range(65)]
    faces = [ring[:64], [*line, ring[16]], [*line, ring[48]]]
    faces += [[line[ring[k + fine // 2][0] > 0], *ring[k:k + fine + 1]] for k in range(0, 64, fine)]
    return [(f, normal(f[0], f[1], f[-1]) if len(f) < 60 else [0, 0, -1]) for f in faces]


# Rows: to the right, up and towards the eye. From one view to the next it turns about one axis: from, to, axis, degrees.
FRONT, ABOVE, SIDE = [[1, 0, 0], [0, 0, 1], [0, -1, 0]], [[1, 0, 0], [0, 1, 0], [0, 0, 1]], [[0, 1, 0], [0, 0, 1], [1, 0, 0]]
THIRD = 1 / math.sqrt(3)
STEPS = [(FRONT, (1, 0, 0), 90), (ABOVE, (-THIRD, -THIRD, -THIRD), 120), (SIDE, (0, 1, 0), 90)]


def view(t):
    m, (x, y, z), a = STEPS[int(t * 3) % 3]
    u = max(0, (t * 3 % 1 - HOLD) / (1 - HOLD))
    a = math.radians(a * u * u * u * (u * (6 * u - 15) + 10))
    c, s, d = math.cos(a), math.sin(a), 1 - math.cos(a)
    r = [[c + x * x * d, x * y * d - z * s, x * z * d + y * s], [y * x * d + z * s, c + y * y * d, y * z * d - x * s], [z * x * d - y * s, z * y * d + x * s, c + z * z * d]]
    return [[sum(r[i][k] * m[k][j] for k in range(3)) for j in range(3)] for i in range(3)]


def shade(n):
    t = min(1, max(0, 0.5 + 0.5 * dot(n, (0.881, 0.275, 0.385))))
    (a, p), (b, q) = next(s for s in zip(SHADES, SHADES[1:]) if t <= s[1][0])
    return tuple(round((x + (y - x) * (t - a) / (b - a)) * (0.86 + 0.14 * abs(n[2]))) for x, y in zip(p, q))


def svg(m, sides, margin, corner, radius, gap, rim):
    rgb = lambda c: '#%02x%02x%02x' % c
    o = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024"><!-- made by scripts/icon.py -->\n'
    size = 1024 - 2 * margin
    o += f'<rect x="{margin}" y="{margin}" width="{size}" height="{size}" rx="{corner}" fill="{rgb(DARK)}"{rim}/>\n'
    spot = lambda x, y: (512 + radius * x, 512 - radius * y)
    at = lambda points: 'M' + 'L'.join('%.1f %.1f' % spot(*turned(m, p)[:2]) for p in points)
    faces = sorted(((f, turned(m, n)) for f, n in solid(sides)), key=lambda x: x[1][2] > 1e-6)  # what faces away first
    for f, n in faces:  # each with an edge of its colour, which closes the hairlines between them
        c = rgb(shade(n))
        o += f'<path d="{at(f)}Z" fill="{c}" stroke="{c}" stroke-width="{3 if gap else 32}" stroke-linejoin="round"/>\n'
    # Lines only where two faces meet, not along the outline, and thinner towards the tips, where many come together.
    if gap:
        d = at([(-1, 0, 1), (1, 0, 1)])
        o += f'<path d="{d}" stroke="{rgb(DARK)}" stroke-width="{gap}"/>\n'
        for tip, end in sorted({(f[0], e) for f, n in faces if n[2] > 1e-6 and len(f) not in (3, 64) for e in (f[1], f[-1])}):
            (x, y, _), (u, v, _) = turned(m, tip), turned(m, end)
            k = 0.7 * gap / radius / (math.hypot(u - x, v - y) or 1)
            i, j = (y - v) * k, (u - x) * k
            o += '<path d="M%.1f %.1fL%.1f %.1fL%.1f %.1fZ" fill="%s"/>\n' % (*spot(x, y), *spot(u + i, v + j), *spot(u - i, v - j), rgb(DARK))
    return o + '</svg>\n'


def moving(turn, steps=12):
    """The solid, turning for ever. It has no hollows, so the faces towards the eye never cover each other: the others are
    hidden, and no order is needed. Between the pictures, which are close only while it turns, the browser fills in."""
    times = [(k + (0 if i < 0 else HOLD + (1 - HOLD) * i / steps)) / 3 for k in range(3) for i in range(-1, steps)] + [1]
    views, fine, o = [view(t % 1) for t in times], [i / 900 for i in range(900)], ''
    clock = f'dur="{turn}s" repeatCount="indefinite"'
    keys = ';'.join('%.4g' % t for t in times)
    for f, n in solid(16):
        seen = [turned(view(t), n)[2] > 1e-6 for t in fine]
        if not any(seen):
            continue
        d = ['M' + 'L'.join('%.0f %.0f' % (512 + 300 * x, 512 - 300 * y) for x, y, _ in (turned(m, p) for p in f)) + 'Z' for m in views]
        c = ['#%02x%02x%02x' % shade(turned(m, n)) for m in views]
        hidden = '' if seen[0] else ' visibility="hidden"'
        o += f'<path d="{d[0]}" fill="{c[0]}"{hidden}>'
        for name, v in ('d', ';'.join(d)), ('fill', ';'.join(c)):
            o += f'<animate attributeName="{name}" {clock} keyTimes="{keys}" values="{v}"/>'
        turns = [0] + [i for i in range(1, 900) if seen[i] != seen[i - 1]]
        if len(turns) > 1:
            at, v = ';'.join('%.4g' % fine[i] for i in turns), ';'.join('visible' if seen[i] else 'hidden' for i in turns)
            o += f'<animate attributeName="visibility" calcMode="discrete" {clock} keyTimes="{at}" values="{v}"/>'
        o += '</path>\n'
    return o


def banner():
    """The icon with the version beside it, and below the commands of an example as AI sends them, with the reply it gets."""
    root = pathlib.Path(__file__).resolve().parent.parent
    version = re.search(r'^version = "(.+)"', (root / 'Cargo.toml').read_text('utf-8'), re.M)[1]
    script = [l for l in (root / 'examples/motor-starter.txt').read_text('utf-8').splitlines() if l and l[0] != ';']
    rows, pitch, first, each, last = 9, 21, 0.8, 0.45, 5  # lines to see at once, their distance; seconds
    count = len(script) + 1
    whole = first + each * count + last
    at = lambda s: '%.2f%%' % (100 * s / whole)
    css, lines, roll = '', '', '0%{transform:none}'
    for i, l in enumerate(script + ['Check: no problems.']):
        t = first + each * i
        css += f'@keyframes l{i}{{0%,{at(t)}{{opacity:0}}{at(t + 0.1)},{at(whole - 0.6)}{{opacity:1}}{at(whole - 0.2)},to{{opacity:0}}}}#l{i}{{animation:l{i} {whole:g}s infinite}}\n'
        word, _, rest = html.escape(l, False).partition(' ')
        text = f'<tspan class="c">{word}</tspan> {rest}' if i < len(script) else f'<tspan class="g">✓ {word} {rest}</tspan>'
        lines += f'<text id="l{i}" x="52" y="{16 + i * pitch}">{text}</text>\n'
        if i >= rows:
            roll += f'{at(t - 0.15)}{{transform:translateY({-(i - rows) * pitch}px)}}{at(t)}{{transform:translateY({-(i - rows + 1) * pitch}px)}}'
    end = f'transform:translateY({-(count - rows) * pitch}px)'
    head = [('b', f'Shaku <tspan class="m">v{version}</tspan>'), ('t', 'A light and fast 2D CAD in Rust'), ('m', 'Reads and writes JWW and DXF, reads DWG'), ('m', 'AI draws through its MCP server, you watch and check')]
    side = ''.join(f'<text class="{c}" x="176" y="{y}">{t}</text>\n' for (c, t), y in zip(head, (52, 80, 104, 128)))
    still = re.sub(r'<animate.*?/>', '', moving(6))
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 880 400" font-family="ui-monospace,SFMono-Regular,Menlo,Consolas,monospace" font-size="14"><!-- made by scripts/icon.py -->
<style>text{{fill:#d5dae2;white-space:pre}}.b{{font-size:22px;font-weight:700;fill:#fff}}.m{{fill:#8b94a3;font-weight:400}}.c{{fill:#12b5ea}}.g{{fill:#4fdc8c}}path{{stroke:#0e1116;stroke-width:5;stroke-linejoin:round}}
#roll{{{end};animation:roll {whole:g}s infinite}}@keyframes roll{{{roll}{at(whole - 0.2)}{{{end}}}{at(whole - 0.19)},to{{transform:none}}}}
{css}.still{{display:none}}@media(prefers-reduced-motion:reduce){{.still{{display:inline}}.turn{{display:none}}#roll,#roll text{{animation:none!important}}}}</style>
<rect x="1" y="1" width="878" height="398" rx="12" fill="#0e1116" stroke="#3a3f48"/>
<g class="turn" transform="translate(8 8) scale(.15)">
{moving(6)}</g><g class="still" transform="translate(8 8) scale(.15)">
{still}</g>
{side}<path d="M24 156H856" style="stroke:#3a3f48;stroke-width:1"/>
<text x="28" y="184"><tspan class="g">❯</tspan> Draw a motor starter with a seal-in contact</text>
<clipPath id="list"><rect y="196" width="880" height="{rows * pitch}"/></clipPath>
<g clip-path="url(#list)"><g transform="translate(0 196)"><g id="roll">
{lines}</g></g></g>
</svg>
'''


what = sys.argv[1]
if what == 'icon':
    print(svg(FRONT, 16, 104, 181, 248, 8, ' stroke="#3a3f48" stroke-width="8"'), end='')
elif what == 'small':  # for 32 pixels and less: fewer faces, and larger
    print(svg(FRONT, 8, 64, 200, 304, 0, ''), end='')
elif what == 'ico':  # from pictures with the sizes as their names
    files = sorted((int(pathlib.Path(f).stem), pathlib.Path(f).read_bytes()) for f in sys.argv[2:])
    head, at = struct.pack('<3H', 0, 1, len(files)), 6 + 16 * len(files)
    for size, data in files:
        head += struct.pack('<4B2H2I', size % 256, size % 256, 0, 0, 1, 32, len(data), at)
        at += len(data)
    sys.stdout.buffer.write(head + b''.join(data for _, data in files))
else:
    print(banner(), end='')
