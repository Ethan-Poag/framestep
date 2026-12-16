#!/usr/bin/env python3
"""Generate the third-party notices for the Rust crates that end up in the Windows build.

Writes (into licenses/):
  THIRD_PARTY_CRATES.txt         one line per crate: name, version, SPDX license expression, repository   (also embedded in the app's About dialog)
  THIRD_PARTY_LICENSE_TEXTS.txt  the licence texts shipped by those crates (identical texts grouped), plus crates without a licence file
Usage: scripts/gen_third_party.py   (needs cargo and the registry sources that cargo already downloaded)
"""
import hashlib, json, os, re, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
os.chdir(ROOT)
TARGET = "x86_64-pc-windows-gnu"

meta = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--filter-platform", TARGET], text=True))
pkgs = {f'{p["name"]} {p["version"]}': p for p in meta["packages"]}
tree = subprocess.check_output(["cargo", "tree", "-e", "normal", "--target", TARGET, "--prefix", "none", "--format", "{p}"], text=True)
used = sorted({f"{t[0]} {t[1].lstrip('v')}" for t in (l.split() for l in tree.splitlines()) if len(t) >= 2})
rows = []
for u in used:
    name, ver = u.split(" ", 1)
    ver = ver.lstrip("v")
    p = pkgs.get(f"{name} {ver}")
    if not p or name == "framestep":
        continue
    rows.append(p)
rows.sort(key=lambda p: (p["name"], p["version"]))

LIC_RE = re.compile(r"^(licen[sc]e|copying|unlicense|notice|copyright)", re.I)
crates_txt = ["FrameStep third-party Rust crates (those linked into the Windows build)", "name version | license | repository", "=" * 78]
groups = {}   # text -> [crate ids]
missing = []
for p in rows:
    lic = p.get("license") or (f'see {p.get("license_file")}' if p.get("license_file") else "UNKNOWN")
    crates_txt.append(f'{p["name"]} {p["version"]} | {lic} | {p.get("repository") or p.get("homepage") or "-"}')
    d = os.path.dirname(p["manifest_path"])
    found = []
    for dirpath, dirnames, files in os.walk(d):
        depth = dirpath[len(d):].count(os.sep)
        if depth > 1:
            continue
        for f in sorted(files):
            low = f.lower()
            if (LIC_RE.match(f) or "licen" in low or os.path.basename(dirpath) == "fonts" and low.endswith(".txt")) and not f.endswith((".rs", ".toml")):
                found.append(os.path.join(dirpath, f))
    if not found:
        missing.append((p, lic))
        continue
    for f in found:
        try:
            t = open(f, encoding="utf-8", errors="replace").read().strip()
        except OSError:
            continue
        groups.setdefault(t, []).append(f'{p["name"]} {p["version"]}')
crates_txt += ["", f"{len(rows)} crates.", "Dual-licensed crates (for example MIT OR Apache-2.0, or Apache-2.0 OR GPL-2.0-only) are used under their permissive option."]
open("licenses/THIRD_PARTY_CRATES.txt", "w").write("\n".join(crates_txt) + "\n")

out = ["LICENSE TEXTS OF THIRD-PARTY RUST CRATES", "Each block lists the crates that ship exactly this text.", ""]
for text, names in sorted(groups.items(), key=lambda kv: (-len(kv[1]), kv[1][0])):
    names = sorted(set(names))
    out += ["=" * 78, "Used by: " + ", ".join(names), "-" * 78, text, ""]
if missing:
    out += ["=" * 78, "Crates that do not ship a licence file (licence given by their Cargo metadata):"]
    out += [f'  {p["name"]} {p["version"]}: {lic}  ({p.get("repository") or "-"})' for p, lic in missing]
open("licenses/THIRD_PARTY_LICENSE_TEXTS.txt", "w").write("\n".join(out) + "\n")
print(f"{len(rows)} crates, {len(groups)} distinct licence texts, {len(missing)} without a licence file")
lics = {}
for p in rows:
    lics[p.get("license") or "?"] = lics.get(p.get("license") or "?", 0) + 1
for k, v in sorted(lics.items(), key=lambda kv: -kv[1])[:12]:
    print(f"  {v:4d}  {k}")
