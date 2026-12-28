"""Collect the licence texts of the Rust standard library for the pinned toolchain.

Every release archive's THIRD-PARTY-LICENSES.txt also holds the licence texts
and copyright notices of the standard library that is linked into its programs,
and of the crates that library is built from (#2126). They are checked in, in
`pins/std-licences`, because no installed file has them all: the toolchain's own
COPYRIGHT-library.html leaves out the crates of the library's optional
`backtrace` feature, which the shipped library is built with. Making an archive
fails when the pinned compiler is not the one these texts were collected for.

After changing `rust-toolchain.toml`, run:

    rustup component add rust-src
    python3 tools/std-licences.py

It needs the network, for the crates and for the licence files at the root of
the Rust repository, which no toolchain component installs. It writes the
folder afresh: one folder of texts for each crate, and `index.json`, which names
the compiler, each crate, its licence and the targets it is built into. Review
the difference before you commit it.
"""

import argparse
import html
import json
import os
import re
import shutil
import subprocess
import sys
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
# What the archives are built for. Making one for another target fails until
# that is added here: xtask/src/licences.rs reads the targets from the index.
TARGETS = (
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "x86_64-pc-windows-msvc",
    "x86_64-unknown-linux-gnu",
)
# How the released library is built. `built` checks the outcome.
FEATURES = "backtrace,panic-unwind"
# Crates a target's folder holds beside those of `std`: what only the `test` and
# `proc_macro` libraries and coverage builds use, which no shipped program links.
UNLINKED = {
    "getopts",
    "proc_macro",
    "profiler_builtins",
    "rustc_literal_escaper",
    "rustc_std_workspace_std",
    "sysroot",
    "test",
}
# Source that `core`, `std` and `compiler_builtins` take in from folders that are not theirs.
INCLUDED = {
    Path("backtrace"),
    Path("compiler-builtins/libm"),
    Path("portable-simd/crates/core_simd"),
    Path("stdarch/crates/core_arch"),
}
UPSTREAM = "https://raw.githubusercontent.com/rust-lang/rust"
LICENCE = re.compile(r"(un)?licen[sc]e|copying|copyright|notice|authors", re.IGNORECASE)
COMMENT = re.compile(r"/\*[\s\S]*?\*/|(?:^[ \t]*//.*\n)+", re.MULTILINE)
SOURCE = {".rs", ".c", ".h", ".py", ".sh", ".js", ".ts", ".toml"}


def output(*command):
    environment = {**os.environ, "RUSTC_BOOTSTRAP": "1"}
    return subprocess.run(
        command, cwd=ROOT, env=environment, check=True, stdout=subprocess.PIPE, encoding="utf-8"
    ).stdout


def write(path, text):
    """Writes `text` with LF line endings, whatever its source or this system uses."""
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes((text.replace("\r\n", "\n").strip("\n") + "\n").encode())


def copy_licences(source, destination):
    """Copies the licence and notice files in `source` and below it."""
    for path in sorted(source.rglob("*")):
        if path.is_file() and LICENCE.match(path.name) and path.suffix not in SOURCE:
            write(destination / path.relative_to(source), path.read_text(encoding="utf-8"))


def built_into(library, target):
    """The packages of `library` that `std` is built from for `target`, by name and version."""
    lines = output(
        "cargo", "tree", "--locked", "--manifest-path", str(library / "Cargo.toml"),
        "--package", "std", "--features", FEATURES, "--target", target,
        "--edges", "normal,no-proc-macro", "--prefix", "none", "--format", "{p}",
    ).splitlines()  # fmt: skip
    return {(name, version.removeprefix("v")) for name, version, *_ in map(str.split, lines)}


def check_built(sysroot, target, packages):
    """Fails unless `packages` are the crates of the installed library for `target`."""
    folder = sysroot / "lib/rustlib" / target / "lib"
    if not folder.is_dir():
        sys.exit(f"run `rustup target add {target}` first: its library is checked too")
    shipped = {path.stem[3:].rsplit("-", 1)[0] for path in folder.glob("lib*.rlib")} - UNLINKED
    named = {name.replace("-", "_") for name, _ in packages}
    if shipped != named:
        sys.exit(f"for {target} the library holds {sorted(shipped)}, not {sorted(named)}")


def in_tree_notices(document):
    """The part of COPYRIGHT-library.html on the library's own source, as plain text."""
    part, end, _ = document.partition('<h2 id="out-of-tree-dependencies">')
    if not end:
        sys.exit("COPYRIGHT-library.html has a new layout: look at in_tree_notices")
    part = re.sub(r"<head>.*?</head>|<[^>]+>", "", part, flags=re.DOTALL)
    lines = (line.strip() for line in html.unescape(part).splitlines())
    return "\n".join(line for line in lines if line)


def notices_in(path):
    """The comments in the source file `path` that hold a copyright notice."""
    comments = COMMENT.findall(path.read_text(encoding="utf-8"))
    return [comment.strip() for comment in comments if "copyright" in comment.lower()]


def source_notices(library, folders):
    """Each comment with a copyright notice in the library's sources, under its files."""
    found = {}
    for path in sorted(path for folder in folders for path in (library / folder).rglob("*.rs")):
        name = path.relative_to(library).as_posix()
        if not re.search(r"/(tests|benches|examples)(/|\.rs)", name):
            for comment in notices_in(path):
                # A dictionary keeps the order, and a file named once.
                found.setdefault(comment, {})[f"{name}:"] = None
    return "\n\n".join("\n".join([*files, comment]) for comment, files in found.items())


def expression(licences):
    """One licence expression that asks for all of `licences`."""
    parts = {part.strip("()") for licence in licences for part in licence.split(" AND ")}
    parts = {" OR ".join(sorted(part.split(" OR "))) for part in parts}
    return " AND ".join(f"({part})" if " OR " in part else part for part in sorted(parts))


def installed(sysroot):
    """The folder of the library's source, which must be installed."""
    library = sysroot / "lib/rustlib/src/rust/library"
    if not library.is_dir():
        sys.exit("run `rustup component add rust-src` first")
    return library


def packages_built(sysroot, library):
    """Every package the library is built from, with the archives' targets it is built into."""
    targets = {}
    for target in TARGETS:
        built = built_into(library, target)
        check_built(sysroot, target, built)
        for package in built:
            targets.setdefault(package, []).append(target)
    metadata = json.loads(
        output(
            "cargo", "metadata", "--locked", "--all-features", "--format-version", "1",
            "--manifest-path", str(library / "Cargo.toml"),
        )  # fmt: skip
    )
    packages = sorted(metadata["packages"], key=lambda package: (package["name"], package["version"]))
    for package in packages:
        package["targets"] = targets.get((package["name"], package["version"]))
    return [package for package in packages if package["targets"]]


def entry(package):
    return {key: package[key] for key in ("name", "version", "license", "targets")}


def collect_own(own, sysroot, library, upstream, folder):
    """Collects the texts of the library's `own` source, and returns their licence."""
    commit = re.search(r"^commit-hash: (\w+)$", output("rustc", "-vV"), re.MULTILINE).group(1)
    for file in ("COPYRIGHT", "LICENSE-APACHE", "LICENSE-MIT"):
        with urllib.request.urlopen(f"{upstream}/{commit}/{file}") as response:
            write(folder / file, response.read().decode())
    copy_licences(library, folder / "library")
    documents = sysroot / "share/doc/rust"
    notices = in_tree_notices((documents / "COPYRIGHT-library.html").read_text(encoding="utf-8"))
    write(folder / "COPYRIGHT-library.txt", notices)
    sources = {Path(package["manifest_path"]).parent.relative_to(library) for package in own}
    write(folder / "COPYRIGHT-in-source.txt", source_notices(library, sorted(sources | INCLUDED)))
    licences = [package["license"] for package in own if package["license"]]
    licence = expression(licences + re.findall(r"^License: (.*)$", notices, re.MULTILINE))
    # Those two are at the root of the repository, with their copyright line.
    for name in sorted(set(re.split(r" AND | OR | WITH |[()]", licence)) - {"", "Apache-2.0", "MIT"}):
        text = (documents / f"licenses/{name}.txt").read_text(encoding="utf-8")
        write(folder / f"licenses/{name}.txt", text)
    return licence


def collect(upstream, destination):
    compiler = output("rustc", "--version").strip()
    sysroot = Path(output("rustc", "--print", "sysroot").strip())
    library = installed(sysroot)
    packages = packages_built(sysroot, library)
    shutil.rmtree(destination, ignore_errors=True)
    crates = [package for package in packages if package["source"]]
    for package in crates:
        folder = destination / f"{package['name']}-{package['version']}"
        copy_licences(Path(package["manifest_path"]).parent, folder)
    # The library's own source is one entry, `std` at the toolchain's version.
    version = compiler.split()[1]
    own = [package for package in packages if not package["source"]]
    licence = collect_own(own, sysroot, library, upstream, destination / f"std-{version}")
    std = {"name": "std", "version": version, "license": licence, "targets": list(TARGETS)}
    index = {"rustc": compiler, "crates": [*map(entry, crates), std]}
    write(destination / "index.json", json.dumps(index, indent=2))


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("--upstream", default=UPSTREAM, help="where the Rust repository's files are")
    parser.add_argument("--out", type=Path, default=ROOT / "pins/std-licences")
    args = parser.parse_args()
    collect(args.upstream, args.out)


if __name__ == "__main__":
    main()
