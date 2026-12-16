"""Writes NOTICE and licenses/ for the third-party crates built into the
Windows programs. Run from the repository root after changing dependencies:

    python tools/notices.py
"""

import collections
import json
import pathlib
import shutil
import subprocess

ROOT = pathlib.Path(__file__).resolve().parent.parent
LICENSE_NAMES = ("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE")


def crates():
    out = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--filter-platform", "x86_64-pc-windows-msvc"],
        cwd=ROOT, capture_output=True, text=True, encoding="utf-8", check=True,
    ).stdout
    meta = json.loads(out)
    members = set(meta["workspace_members"])
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    seen, stack = set(), list(members)
    while stack:
        node = nodes[stack.pop()]
        for dep in node["deps"]:
            kinds = {k["kind"] for k in dep["dep_kinds"]}
            if kinds == {"dev"}:
                continue  # test-only crates are not shipped
            if dep["pkg"] not in seen:
                seen.add(dep["pkg"])
                stack.append(dep["pkg"])
    return sorted((packages[i] for i in seen - members), key=lambda p: (p["name"], p["version"]))


def license_files(package):
    folder = pathlib.Path(package["manifest_path"]).parent
    found = [f for f in folder.iterdir() if f.is_file() and f.name.upper().startswith(LICENSE_NAMES)]
    if package.get("license_file"):
        extra = folder / package["license_file"]
        if extra.is_file() and extra not in found:
            found.append(extra)
    return sorted(found)


MIT_TEXT = """Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
"""

# Where the standard texts come from: crates that ship them unchanged.
STANDARD = {"Apache-2.0": ("serde", "LICENSE-APACHE"), "BSL-1.0": ("error-code", "LICENSE")}


def standard_texts(packages, out_dir):
    """Writes licenses/standard/ and returns the names written."""
    folder = out_dir / "standard"
    folder.mkdir()
    (folder / "MIT.txt").write_text(MIT_TEXT, encoding="utf-8", newline="\n")
    for spdx, (crate, file) in STANDARD.items():
        src = next((pathlib.Path(p["manifest_path"]).parent / file for p in packages if p["name"] == crate), None)
        if src is None or not any(spdx in (p.get("license") or "") for p in packages):
            continue
        (folder / f"{spdx}.txt").write_text(src.read_text(encoding="utf-8").replace("\r\n", "\n"), encoding="utf-8", newline="\n")


def stub(p):
    """For a crate that ships no licence file: its licence, authors and source."""
    lic = p.get("license") or "unknown"
    authors = ", ".join(a.split(" <")[0] for a in p.get("authors") or []) or "the authors"
    text = [f"{p['name']} {p['version']}", f"Licence: {lic}", f"Source: {p.get('repository') or 'crates.io'}", ""]
    if lic.startswith("GPL-3.0"):
        text.append("Used here under GPL-3.0. The full text is in LICENSE at the top of this package.")
    else:
        if "MIT" in lic:
            text += [f"Copyright (c) {authors}", "", MIT_TEXT]
        text.append("Standard licence texts are in licenses/standard/.")
    return "\n".join(text) + "\n"


def main():
    out_dir = ROOT / "licenses"
    if out_dir.exists():
        shutil.rmtree(out_dir)
    out_dir.mkdir()
    packages = crates()
    missing = []
    by_license = collections.defaultdict(list)
    for p in packages:
        by_license[p.get("license") or "see licenses/"].append(p)
        files = license_files(p)
        if not files:
            missing.append(p["name"])
            (out_dir / f"LICENSE-{p['name']}").write_text(stub(p), encoding="utf-8", newline="\n")
            continue
        if len(files) == 1:
            shutil.copyfile(files[0], out_dir / f"LICENSE-{p['name']}")
        else:
            with open(out_dir / f"LICENSE-{p['name']}", "w", encoding="utf-8", newline="\n") as f:
                for path in files:
                    f.write(f"==> {path.name} <==\n\n")
                    f.write(path.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n").rstrip() + "\n\n")

    standard_texts(packages, out_dir)
    lines = [
        "Link Router",
        "Copyright (C) 2026 Youssef M.",
        "",
        "Link Router is free software under the GNU General Public License,",
        "version 3 or later. See LICENSE.",
        "",
        "The drawing, controls and setup window in crates/linkrouter-ui come from",
        "Hookshot (https://github.com/Sirye8/hookshot), by the same author, who",
        "licenses them here under the GNU General Public License, version 3 or later.",
        "",
        "The programs include the Rust crates below. Each crate's licence text,",
        "with its copyright notices, is in licenses/LICENSE-<crate>.",
        "",
    ]
    for lic in sorted(by_license):
        lines.append(f"{lic}:")
        for p in by_license[lic]:
            lines.append(f"  {p['name']} {p['version']}")
        lines.append("")
    (ROOT / "NOTICE").write_text("\n".join(lines), encoding="utf-8", newline="\n")
    print(f"{len(packages)} crates, {len(by_license)} licence kinds")
    if missing:
        print(f"{len(missing)} crates ship no licence file; their licence and source are recorded instead.")


if __name__ == "__main__":
    main()
