#!/usr/bin/env python3
"""Collect the license texts that have to go with a binary build of eight-rs.

    python3 scripts/third_party_licenses.py [output folder, default target/licenses]

Run it after the build: the Audio Unit's dependencies are only on disk once CMake has
fetched them. Writes LICENSE, NOTICE.md, SOURCE.txt and THIRD-PARTY-LICENSES.txt.
"""

import json
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LICENSE_NAME = re.compile(r"^(licen[sc]e|copying|copyright|notice|unlicense|ofl|ufl)", re.I)


def run(*cmd):
    return subprocess.check_output(cmd, cwd=ROOT, encoding="utf-8").strip()


def license_files(folder, recursive=False):
    found = folder.rglob("*") if recursive else folder.iterdir()
    return sorted(p for p in found if p.is_file() and LICENSE_NAME.match(p.name))


def shipped_crates():
    """Every crate eight-plugin links on this system, without build and dev dependencies."""
    host = re.search(r"^host: (.+)$", run("rustc", "-vV"), re.M).group(1)
    meta = json.loads(
        run("cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", host)
    )
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    todo = [i for i, p in packages.items() if p["name"] == "eight-plugin"]
    seen = set()
    while todo:
        node = todo.pop()
        if node in seen:
            continue
        seen.add(node)
        for dep in nodes[node]["deps"]:
            if any(kind["kind"] is None for kind in dep["dep_kinds"]):
                todo.append(dep["pkg"])
    own = set(meta["workspace_members"])
    return sorted((packages[i] for i in seen - own), key=lambda p: (p["name"], p["version"]))


def crate_licenses(package):
    folder = Path(package["manifest_path"]).parent
    files = license_files(folder, recursive=True)
    # A crate from a git workspace keeps its license at the top of the checkout.
    if not files and (package["source"] or "").startswith("git+"):
        files = license_files(folder.parent)
    return files


def main():
    out = Path(sys.argv[1] if len(sys.argv) > 1 else ROOT / "target/licenses")
    out.mkdir(parents=True, exist_ok=True)
    fsvr = ROOT / "vendor/FSVR"

    sections = [
        ("FSVR", "GPL-3.0, text in LICENSE", [fsvr / "NOTICE.md"]),
        ("synp", "MIT", [fsvr / "synp/LICENSE"]),
    ]
    deps = ROOT / "target/auv2/_deps"
    if deps.is_dir():
        for folder in sorted(deps.glob("*-src")):
            sections.append((folder.name.removesuffix("-src"), "see text", license_files(folder)))
    for package in shipped_crates():
        title = f"{package['name']} {package['version']}"
        sections.append((title, package["license"] or "see text", crate_licenses(package)))

    without_text = []
    with open(out / "THIRD-PARTY-LICENSES.txt", "w", encoding="utf-8") as f:
        for title, spdx, files in sections:
            f.write(f"{'=' * 80}\n{title}\nLicense: {spdx}\n{'=' * 80}\n\n")
            if not files:
                without_text.append(f"{title} ({spdx})")
                f.write("The package has no license file of its own.\n\n")
            for path in files:
                f.write(path.read_text(encoding="utf-8", errors="replace").strip() + "\n\n")

    shutil.copy(ROOT / "LICENSE", out / "LICENSE")
    shutil.copy(ROOT / "NOTICE.md", out / "NOTICE.md")
    commit = run("git", "rev-parse", "HEAD")
    (out / "SOURCE.txt").write_text(
        "eight-rs is free software under the GNU General Public License v3.0 (see LICENSE).\n"
        "The source of this build, with its submodules:\n\n"
        f"    https://github.com/zerosize-audio/eight-rs/tree/{commit}\n",
        encoding="utf-8",
    )
    print(f"{len(sections)} components written to {out}")
    if without_text:
        print("No license file in the package:", ", ".join(without_text))


if __name__ == "__main__":
    main()
