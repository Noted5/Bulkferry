"""Writes THIRD_PARTY_LICENSES.txt: the licence texts of everything that is part of the programs and the website.

Run it before a release, after `cargo fetch` and `npm ci` in web: python scripts/licenses.py
"""

import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TEXT = re.compile(r"^(licen[cs]e|copying|copyright|notice|unlicense|ofl)", re.IGNORECASE)


def run(command, folder=ROOT):
    # npm is a script on Windows, which only the shell finds.
    done = subprocess.run(command, cwd=folder, capture_output=True, shell=True, encoding="utf-8", check=False)
    if not done.stdout:
        sys.exit(f"{command}: {done.stderr}")
    return done.stdout


def rust():
    """Only what ends up in the programs, on any system. Tools for tests and builds do not."""
    used = set()
    for line in run("cargo tree --workspace --locked --edges normal --target all --prefix none").splitlines():
        parts = line.split()
        if len(parts) >= 2:
            used.add((parts[0], parts[1].removeprefix("v")))
    for package in json.loads(run("cargo metadata --locked --format-version 1"))["packages"]:
        if package["source"] and (package["name"], package["version"]) in used:
            folder = Path(package["manifest_path"]).parent
            yield package["name"], package["version"], package["license"] or "see its text", package["authors"], folder


def web():
    folders = run("npm ls --all --omit=dev --parseable", ROOT / "web").splitlines()
    for folder in sorted({Path(line) for line in folders}):
        if "node_modules" in folder.parts and not folder.is_symlink():
            package = json.loads((folder / "package.json").read_text("utf-8"))
            author = package.get("author") or ""
            author = author.get("name", "") if isinstance(author, dict) else author
            yield package["name"], package["version"], package.get("license", "see its text"), [author], folder


def main():
    texts, missing = {}, []
    for name, version, licence, authors, folder in [*rust(), *web()]:
        files = sorted(path for path in folder.iterdir() if path.is_file() and TEXT.match(path.name))
        if not files:
            missing.append(f"{name} {version}: {licence}. {', '.join(filter(None, authors))}".rstrip(" ."))
        for path in files:
            text = "\n".join(line.rstrip() for line in path.read_text("utf-8", "replace").splitlines()).strip()
            texts.setdefault(text, set()).add(f"{name} {version}")
    with (ROOT / "THIRD_PARTY_LICENSES.txt").open("w", encoding="utf-8", newline="\n") as out:
        out.write("Licence texts of the software that is part of Bulkferry. THIRD_PARTY_NOTICES.md is the overview.\n")
        out.write("Made by scripts/licenses.py\n")
        for text, names in sorted(texts.items(), key=lambda item: sorted(item[1])):
            out.write(f"\n{'=' * 100}\n{', '.join(sorted(names))}\n{'=' * 100}\n\n{text}\n")
        out.write(f"\n{'=' * 100}\nThese name their licence, but come without its text\n{'=' * 100}\n\n")
        # Not from a package manager
        missing += ["Arc UI 2, https://uiarc.dev: MIT", "type2-runtime, only in the AppImage, https://github.com/AppImage/type2-runtime: MIT"]
        out.write("\n".join(sorted(missing)) + "\n")
    print(f"{len(texts)} texts, {len(missing)} without a text")


main()
