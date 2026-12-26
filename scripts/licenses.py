#!/usr/bin/env python3
"""Collects the licences of everything the game is built from.

Run it when Cargo.lock has changed. It writes src/licenses.tsv, which the
credits show, and assets/LICENSES.txt with the full texts.

Some libraries do not include their licence. Those texts are from their
repositories, and are kept in scripts/licenses/.
"""

import json
import os
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
KEPT = ROOT / "scripts" / "licenses"
# Which of the kept texts to use for the libraries of a repository.
REPOSITORIES = {
    "accesskit/accesskit": "accesskit-accesskit",
    "aclysma/profiling": "aclysma-profiling",
    "bluez-rs/bluez-async": "bluez-rs-bluez-async",
    "brendanzab/gl-rs": "brendanzab-gl-rs",
    "dioxuslabs/taffy": "dioxuslabs-taffy",
    "doumanash/clipboard-win": "doumanash-clipboard-win",
    "gfx-rs/rspirv": "gfx-rs-rspirv",
    "gilrs-project/gilrs": "gilrs",
    "madsmtm/objc2": "madsmtm-objc2",
    "rust-mobile/ndk": "rust-mobile-ndk",
    "rust-windowing/android-ndk-rs": "rust-windowing-android-ndk-rs",
    "rustaudio/sample": "rustaudio-sample",
    "sourcefrog/cargo-mutants": "sourcefrog-cargo-mutants",
    "tokio-rs/valuable": "tokio-rs-valuable",
    "webgpu-tools/wesl-rs": "webgpu-tools-wesl-rs",
}
# These have no text anywhere, but say that they use the MIT licence.
UNPUBLISHED = {"constgebra", "dispatch"}
OTHERS = [
    ("Fira Mono (the font)", "OFL-1.1", "fira-mono"),
    ("Rust standard library", "(MIT OR Apache-2.0) AND Unicode-3.0", "rust-standard-library"),
]
NAME = re.compile(r"(?<!oem)licen[sc]e|copying|copyright|notice|authors$", re.I)
NOT_TEXT = re.compile(r"\.(rs|py|sh|html|toml|json|yml|yaml|tmpl|a|lib)$", re.I)
# How to recognise the full texts.
SIGNS = {
    "MIT": "permission is hereby granted, free of charge, to any person obtaining",
    "MIT-0": "permission is hereby granted, free of charge, to any person obtaining",
    "Apache-2.0": "terms and conditions for use, reproduction, and distribution",
    "Apache-2.0 WITH LLVM-exception": "llvm exceptions to the apache 2.0 license",
    "Zlib": "in no event will the authors be held liable for any damages",
    "BSD-2-Clause": "redistributions in binary form must reproduce the above copyright",
    "BSD-3-Clause": "to endorse or promote products derived from this software",
    "BSL-1.0": "boost software license",
    "ISC": "permission to use, copy, modify, and/or distribute this software",
    "0BSD": "permission to use, copy, modify, and/or distribute this software",
    "Unlicense": "this is free and unencumbered software released into the public domain",
    "CC0-1.0": "cc0 1.0 universal",
    "MPL-2.0": "mozilla public license",
    "Unicode-3.0": "unicode license v3",
    "OFL-1.1": "sil open font license version 1.1",
}

INTRO = """\
VIRTUAL PAPER BOY: LICENCES

Virtual Paper Boy is free software under the GNU General Public License,
version 3 or later. Its source code, with that licence, is at
https://github.com/bofh69/vpb

It is built from the works below. The source code of each library is at
https://crates.io/crates/<name>/<version>

The graphics and sounds are in the public domain (CC0 1.0), by Kay Lousberg
(www.kaylousberg.com) and Kenney (www.kenney.nl).

The list says which licence each work has, as "OR" where there is a choice, and
which of the numbered texts further down belong to it. It also has libraries
that are only used while building, or on other systems than yours. The Rust
standard library includes a few more works, which are listed in the file
COPYRIGHT-library.html that comes with Rust.
"""


def decode(raw):
    """Decodes a file. Some are old, or from Windows."""
    encodings = ["utf-16"] if raw[:2] in (b"\xff\xfe", b"\xfe\xff") else ["utf-8-sig", "cp1252"]
    for encoding in encodings:
        try:
            return raw.decode(encoding)
        except UnicodeDecodeError:
            pass
    return raw.decode("latin-1")


def flat(text):
    return " ".join(text.split())


def covered(expression, texts):
    """Whether the texts have what the licence expression asks for."""
    words = flat(" ".join(texts)).lower()

    def known(match):
        return str(SIGNS[match.group(0)] in words)

    names = sorted(SIGNS, key=len, reverse=True)
    pattern = "|".join(re.escape(name) for name in names) + "|LGPL-2.1-or-later"
    SIGNS.setdefault("LGPL-2.1-or-later", "gnu lesser general public license version 2.1 february")
    logic = re.sub(pattern, known, expression)
    logic = logic.replace("AND", "and").replace("OR", "or")
    assert re.fullmatch(r"(True|False|and|or|[() ])+", logic), expression
    return eval(logic)


def files(folder):
    found = []
    for at, folders, names in os.walk(folder):
        folders[:] = sorted(f for f in folders if f not in ("target", ".git"))
        for name in sorted(names):
            if NAME.search(name) and not NOT_TEXT.search(name):
                found.append(Path(at) / name)
    return found


def repository(package):
    url = (package["repository"] or "").lower()
    match = re.match(r"https?://[^/]+/([^/]+/[^/]+)", url)
    return match and match.group(1).removesuffix(".git")


def main():
    metadata = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--locked"], cwd=ROOT
        )
    )
    packages = [p for p in metadata["packages"] if p["source"]]
    packages.sort(key=lambda p: (p["name"], p["version"]))
    read = lambda paths: [decode(p.read_bytes()).strip("\n") for p in paths]
    own = {p["id"]: read(files(Path(p["manifest_path"]).parent)) for p in packages}

    works = []
    missing = []
    for package in packages:
        name = package["name"]
        license = re.sub(r" */ *", " OR ", package["license"])
        texts = own[package["id"]]
        if (KEPT / name).is_dir():
            # The rest is only in the code.
            texts = texts + read(files(KEPT / name))
        if not covered(license, texts):
            kept = REPOSITORIES.get(repository(package))
            texts = texts + (read(files(KEPT / kept)) if kept else [])
        if not covered(license, texts):
            # Another library from the same place may have them.
            for other in packages:
                if repository(other) == repository(package) and covered(license, own[other["id"]]):
                    texts = texts + own[other["id"]]
                    break
        if not covered(license, texts) and name in UNPUBLISHED:
            by = ", ".join(re.sub(r" *<.*>", "", a) for a in package["authors"])
            standard = (KEPT / "standard-mit").read_text()
            texts = texts + [f"Copyright (c) {by or f'the {name} authors'}\n\n{standard}".strip()]
        if not covered(license, texts):
            missing.append(f"{name} {package['version']}: {license}")
        works.append((f"{name} {package['version']}", license, texts))

    if missing:
        raise SystemExit("no full text for:\n" + "\n".join(missing))

    rows = [f"{name}\t{license}\n" for name, license, _ in works]
    (ROOT / "src/licenses.tsv").write_text("".join(rows))

    numbers = {}
    unique = []
    listed = []
    for name, license, folder in reversed(OTHERS):
        texts = read(files(KEPT / folder))
        assert covered(license, texts), name
        works.insert(0, (name, license, texts))
    for name, license, texts in works:
        mine = set()
        for text in texts:
            if flat(text) not in numbers:
                unique.append(text)
                numbers[flat(text)] = len(unique)
            mine.add(numbers[flat(text)])
        listed.append(f"{name} | {license} | {', '.join(map(str, sorted(mine)))}\n")
    line = "=" * 78 + "\n"
    out = INTRO + "\n" + line + "WORKS\n" + line + "\n" + "".join(listed)
    for number, text in enumerate(unique, 1):
        lines = [l.rstrip() for l in text.replace("\r\n", "\n").split("\n")]
        out += f"\n{line}TEXT {number}\n{line}\n" + "\n".join(lines) + "\n"
    (ROOT / "assets/LICENSES.txt").write_text(out)
    print(f"{len(packages)} libraries, {len(unique)} texts, {len(out)} letters")


if __name__ == "__main__":
    main()
