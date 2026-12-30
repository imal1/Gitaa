"""Gate the signed app and first-party production source, excluding tests and dependencies."""

import hashlib
import json
import pathlib
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile

app, report = map(pathlib.Path, sys.argv[1:3])
tokei = shutil.which("tokei") or ".tools/bin/tokei"
if not pathlib.Path(tokei).is_file():
    raise SystemExit("Install Tokei with JSON support, e.g. cargo install tokei --locked")
sources = ["src", "scripts/icon.swift", "scripts/package.sh", "scripts/verify.py"]


def production_rust(text):
    # The tests live outside src. Also exclude their imports and the short
    # adapter hooks in the real AppKit event loop. Reject unfamiliar test
    # blocks instead of silently counting new test code as production.
    text = re.sub(r"#\[cfg\(test\)\]\s*testing::\w+\(\);?", "", text)
    # Test-only drawRect: coverage on the AppKit canvas.
    text = re.sub(r"#\[cfg\(test\)\]\s*last_draw: std::cell::Cell<Option<Rect>>,", "", text)
    text = re.sub(
        r"#\[cfg\(test\)\]\s*self\.ivars\(\)\.last_draw\.set\(Some\(_dirty\)\);", "", text
    )
    text = re.sub(
        r'(?m)^[ \t]*#\[cfg\((?:test|all\(test,\s*target_os\s*=\s*"macos"\))\)\]\s*'
        r'#\[path\s*=\s*"[^"]+/tests/[^"]+"\]\s*mod\s+\w+;',
        "",
        text,
    )
    text = re.sub(
        r"(?ms)^(?P<indent>[ \t]*)#\[cfg\(test\)\]\s*"
        r"(?:if\b[^{}]*?super::testing::[^{}]*|pub fn (?:count|take_last_draw)\([^{}]*)"
        r"\{[^{}]*\n(?P=indent)\}",
        "",
        text,
    )
    text = re.sub(r"#\[cfg\(test\)\]\s*use super::testing::keychain;", "", text)
    text = text.replace("#[cfg(not(test))]", "")
    if re.search(r"#\[cfg\([^\]]*\btest\b", text):
        raise SystemExit("Update the source gate to exclude the new #[cfg(test)] block")
    return text


with tempfile.TemporaryDirectory(prefix="gitaa-lines-") as tmp:
    tree = pathlib.Path(tmp) / "src"
    for path in sorted(pathlib.Path("src").rglob("*.rs")):
        target = tree / path.relative_to("src")
        target.parent.mkdir(exist_ok=True, parents=True)
        target.write_text(production_rust(path.read_text()))
    totals = json.loads(
        subprocess.check_output([tokei, str(tree), *sources[1:], "--no-ignore", "--output", "json"])
    )
counts = {k: v["code"] for k, v in totals.items() if k != "Total" and v["code"]}
percent = counts["Rust"] * 100 / sum(counts.values())

binary = app / "Contents/MacOS/Gitaa"
subprocess.run(["codesign", "--verify", "--deep", "--strict", app], check=True)
details = subprocess.run(["codesign", "-dv", app], capture_output=True, check=True, text=True).stderr
if "Signature=adhoc" not in details or "Identifier=local.gitaa.desktop" not in details:
    raise SystemExit("Expected the independent personal-use signature for local.gitaa.desktop")
with (app / "Contents/Info.plist").open("rb") as f:
    manifest = plistlib.load(f)
arch = subprocess.check_output(["lipo", "-archs", binary], text=True).strip()
linked = subprocess.check_output(["otool", "-L", binary], text=True).splitlines()[1:]
libraries = [line.strip().split(" (compatibility", 1)[0] for line in linked]
if not all(x.startswith(("/System/Library/", "/usr/lib/")) for x in libraries):
    raise SystemExit("The app references a non-system dynamic library")
if any(p.is_symlink() for p in app.rglob("*")):
    raise SystemExit("Unexpected symlink in the application")
components = {str(p.relative_to(app)): p.stat().st_size for p in sorted(app.rglob("*")) if p.is_file()}
size = sum(components.values())
baseline = 173_424_012
limit = baseline // 10
record = {
    "version": manifest["CFBundleShortVersionString"],
    "architecture": arch,
    "min_macos": manifest["LSMinimumSystemVersion"],
    "signature": "adhoc",
    "identifier": manifest["CFBundleIdentifier"],
    "verified": True,
    "libraries": libraries,
    "bytes": size,
    "max_bytes": limit,
    "baseline_bytes": baseline,
    "headroom": limit - size,
    "percent_of_baseline": round(100 * size / baseline, 3),
    "components": components,
    "rust_percent": round(percent, 3),
    "languages": counts,
    "production_sources": sources,
    "tokei": subprocess.check_output([tokei, "--version"], text=True).strip(),
    "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
}
if len(sys.argv) > 3:
    archive = pathlib.Path(sys.argv[3])
    record["archive_bytes"] = archive.stat().st_size
    record["archive_sha256"] = hashlib.sha256(archive.read_bytes()).hexdigest()
report.write_text(json.dumps(record, indent=2) + "\n")
print(f"{arch}, Rust {percent:.2f}%, signed bundle {size:,} bytes")
if arch != "arm64" or size > limit or percent < 60:
    raise SystemExit("Release requirements not met")
