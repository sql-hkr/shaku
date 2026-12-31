#!/usr/bin/env python3
"""Write the licences of everything that is linked into Shaku. Usage: scripts/licenses.py OUT.txt [--target TRIPLE]

Runs when a package is made, so that the list is never old. Fails if a crate has no licence, or one that nobody has
found to go with GPL-3.0 yet.
"""
import json
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# Where there is a choice, the first one here is taken. The two at the end are only for fonts.
GOOD = ["Apache-2.0", "MIT", "Apache-2.0 WITH LLVM-exception", "Zlib", "ISC", "BSD-2-Clause", "BSD-3-Clause", "0BSD", "Unlicense", "BSL-1.0",
        "Unicode-3.0", "CC0-1.0", "OFL-1.1", "Ubuntu-font-1.0"]
# What only the repositories of crates without licence files say.
MORE = {
    "https://github.com/AccessKit/accesskit": open(os.path.join(ROOT, "scripts", "accesskit-chromium.txt"), encoding="utf-8").read().strip(),
    "https://github.com/madsmtm/objc2": "Copyright (c) Steven Sheldon",
}
NAME = re.compile(r"(un)?licen[cs]e|copying|notice|copyright|authors", re.I)


def run(*args):
    return subprocess.run(args, cwd=ROOT, check=True, stdout=subprocess.PIPE).stdout.decode("utf-8")


def read(*path):
    with open(os.path.join(*path), encoding="utf-8", errors="replace") as f:
        return f.read().lstrip("\ufeff").strip("\n")


def choose(expression):
    """The licences to follow, or None if there is no way to use it. `/` is the old way to write OR."""
    words = re.findall(r"[()]|[^\s()]+", expression.replace("/", " OR ").replace(" WITH ", "+WITH+"))

    def one():
        w = words.pop(0)
        if w == "(":
            r = either()
            words.pop(0)
            return r
        w = w.replace("+WITH+", " WITH ")
        return [w] if w in GOOD else None

    def both():
        r = one()
        while words and words[0] == "AND":
            words.pop(0)
            s = one()
            r = None if r is None or s is None else r + s
        return r

    def either():
        r = [both()]
        while words and words[0] == "OR":
            words.pop(0)
            r.append(both())
        r = [x for x in r if x is not None]
        return min(r, key=lambda x: [GOOD.index(i) for i in x]) if r else None

    return either()


def linked(target):
    """What the program contains: no tools that only build it, no macros."""
    d = json.loads(run("cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target))
    package = {p["id"]: p for p in d["packages"]}
    needs = {n["id"]: n["deps"] for n in d["resolve"]["nodes"]}
    todo, seen = [p["id"] for p in d["packages"] if p["name"] == "shaku"], set()
    while todo:
        i = todo.pop()
        if i in seen or any("proc-macro" in t["kind"] for t in package[i]["targets"]):
            continue
        seen.add(i)
        todo += [n["pkg"] for n in needs[i] if any(k["kind"] is None for k in n["dep_kinds"])]
    found = sorted((package[i] for i in seen), key=lambda p: (p["name"], p["version"]))
    return [p for p in found if p["source"]], next(p for p in found if p["name"] == "shaku")


def texts(folder):
    """The licence files of a crate, also of what it took from others and of its fonts."""
    out = []
    for at, dirs, files in os.walk(folder):
        dirs[:] = sorted(d for d in dirs if d not in ("tests", "examples", "benches", "assets", "target"))
        fonts = any(f.endswith((".ttf", ".otf")) for f in files)
        for f in sorted(files):
            # GPL-2.0 alone would not go with GPL-3.0. Such crates leave a choice.
            if (NAME.match(f) and not f.endswith(".rs") or fonts and f.endswith(".txt")) and "gplv2" not in f.lower():
                out.append(read(at, f))
    return out


def main():
    args = sys.argv[1:]
    target = args.pop(args.index("--target") + 1) if "--target" in args else re.search(r"host: (\S+)", run("rustc", "-vV")).group(1)
    args = [a for a in args if a != "--target"]
    if len(args) != 1:
        sys.exit(__doc__)
    crates, shaku = linked(target)
    wrong = ["%s %s: %s" % (p["name"], p["version"], p["license"] or "no licence") for p in crates if not choose(p["license"] or "?")]
    if wrong:
        sys.exit("These have no licence known to go with GPL-3.0. Look at them, then see GOOD in scripts/licenses.py:\n" + "\n".join(wrong))

    # Rust comes with the notices of its standard library, which is in every program, and with the usual texts.
    docs = os.path.join(run("rustc", "--print", "sysroot").strip(), "share", "doc")
    std = next((os.path.join(at, "COPYRIGHT-library.html") for at, _, files in os.walk(docs) if "COPYRIGHT-library.html" in files), None)
    if not std:
        sys.exit("This Rust has no COPYRIGHT-library.html in " + docs)
    usual = os.path.join(os.path.dirname(std), "licenses")
    notices = re.sub(r"<head>.*?</head>|<[^>]+>", "", read(std), flags=re.S).replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")

    names, parts, index = {}, {}, []

    def add(who, text):
        key = " ".join(text.split())
        parts.setdefault(key, text)
        names.setdefault(key, []).append(who)

    rust = "Rust standard library " + run("rustc", "-V").split()[1]
    index.append(rust + "  Apache-2.0 AND Unicode-3.0  https://github.com/rust-lang/rust")
    add(rust, re.sub(r"\n\s*\n+", "\n", notices))
    add(rust, read(usual, "Apache-2.0.txt"))
    add(rust, read(usual, "Unicode-3.0.txt"))
    for p in crates:
        who = p["name"] + " " + p["version"]
        found = texts(os.path.dirname(p["manifest_path"]))
        index.append("  ".join([who, p["license"], p["repository"] or ""]).rstrip())
        if not found:
            # Nothing is made up here: the authors as the crate names them, and the usual text.
            index[-1] += "\n    Has no licence file. Authors: " + (", ".join(re.sub(r"\s*<.*?>", "", a) for a in p["authors"]) or "see there")
            for i in choose(p["license"]):
                f = os.path.join(usual, i + ".txt")
                same = [t for q in crates if q["license"] == i for t in texts(os.path.dirname(q["manifest_path"]))]
                if not os.path.exists(f) and not same:
                    sys.exit("No text of %s for %s" % (i, who))
                add(who, re.sub(r"Copyright \(c\) <year>.*\n+", "", read(f)) if os.path.exists(f) else same[0])
            found = [MORE[p["repository"]]] if p["repository"] in MORE else []
        for t in dict.fromkeys(found):
            add(who, t)

    line = "\n\n" + "=" * 100 + "\n"
    out = "Shaku %s\n\nFree software under the GNU General Public License, version 3 only. Its text is at the end.\nSource code: %s\n" % (shaku["version"], shaku["repository"])
    out += "\nShaku contains the following works of others. Their licences come after the list.\n\n" + "\n".join(index)
    for key, text in parts.items():
        out += line + ", ".join(dict.fromkeys(names[key])) + "\n\n" + text
    out += line + "Shaku\n\n" + read(ROOT, "LICENSE") + "\n"
    # With a mark for editors that would otherwise guess the encoding.
    with open(args[0], "w", encoding="utf-8-sig", newline="\n") as f:
        f.write(out)
    print("%s: %d crates, %d texts" % (args[0], len(crates), len(parts)))


if __name__ == "__main__":
    main()
