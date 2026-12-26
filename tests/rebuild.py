"""Rebuild the just-created source ZIP and compare both signed application bundles."""

import hashlib
import json
import os
import re
import subprocess
import tempfile
from pathlib import Path


def require(valid, reason):
    if not valid:
        raise SystemExit(reason)


def binary_layout(binary, data):
    """Locate the build identifier and its page's signed digest, without modifying either file."""
    metadata = subprocess.check_output(["otool", "-l", binary], text=True)
    uuid = re.search(r"\bcmd LC_UUID\s+cmdsize 24\s+uuid ([0-9a-fA-F-]{36})", metadata)
    signature = re.search(r"\bcmd LC_CODE_SIGNATURE\s+cmdsize 16\s+dataoff (\d+)", metadata)
    require(uuid and signature, "Expected an arm64 Mach-O with UUID and signature")
    signing = subprocess.run(
        ["codesign", "--display", "--verbose=4", binary], capture_output=True, text=True, check=True
    ).stderr
    page = re.search(r"Page size=(\d+)", signing)
    require(page and "Hash type=sha256 size=32" in signing, "Unexpected code signing format")
    n = int(page[1])
    value = bytes.fromhex(uuid[1].replace("-", ""))
    location = data[:n].index(value)
    digest = hashlib.sha256(data[:n]).digest()
    first_page = data.index(digest, int(signature[1]))
    return (location, first_page), uuid[1]


def compare(left, right):
    for bundle in (left, right):
        subprocess.run(["codesign", "--verify", "--deep", "--strict", bundle], check=True)

    def entries(path):
        return {p.relative_to(path) for p in path.rglob("*") if p.is_file()}

    binary = Path("Contents/MacOS/Gitaa")
    require(entries(left) == entries(right), "Rebuilt app has a different file list")
    for relative in entries(left) - {binary}:
        require((left / relative).read_bytes() == (right / relative).read_bytes(), str(relative))
    a, b = [(p / binary).read_bytes() for p in (left, right)]
    require(len(a) == len(b), "Rebuilt binary has a different size")
    (uuid, page), original = binary_layout(left / binary, a)
    layout, rebuilt = binary_layout(right / binary, b)
    require((uuid, page) == layout, "Rebuilt binary has a different Mach-O layout")
    for start, stop in [(0, uuid), (uuid + 16, page), (page + 32, len(a))]:
        require(a[start:stop] == b[start:stop], "Unexpected executable or signature differences")
    return {
        "verified": True,
        "identicalBinary": a == b,
        "resourcesIdentical": True,
        "buildUUID": original,
        "rebuiltUUID": rebuilt,
        "differentUUIDBytes": sum(x != y for x, y in zip(a[uuid : uuid + 16], b[uuid : uuid + 16])),
        "differentPageDigestBytes": sum(
            x != y for x, y in zip(a[page : page + 32], b[page : page + 32])
        ),
        "sha256": hashlib.sha256(a).hexdigest(),
        "rebuiltSha256": hashlib.sha256(b).hexdigest(),
    }


def rebuild(source, original):
    project = Path(__file__).resolve().parents[1]
    env = dict(os.environ, CARGO_NET_OFFLINE="true")
    if (project / ".tools/cargo/registry").is_dir():
        env.setdefault("CARGO_HOME", str(project / ".tools/cargo"))
    env.pop("CARGO_TARGET_DIR", None)
    env["PATH"] = str(project / ".tools/bin") + ":" + env["PATH"]
    with tempfile.TemporaryDirectory(prefix="gitaa-rebuild-") as tmp:
        work = Path(tmp) / "Gitaa"
        subprocess.run(["ditto", "-x", "-k", source, tmp], check=True)
        subprocess.run(["cargo", "fmt", "--check"], cwd=work, env=env, check=True)
        subprocess.run(["scripts/package.sh"], cwd=work, env=env, check=True)
        report = json.loads((work / "dist/report.json").read_text())
        expected = json.loads((original.parent / "report.json").read_text())
        for key in ("architecture", "identifier", "components", "libraries", "languages", "verified"):
            require(report[key] == expected[key], f"Source archive failed to reproduce {key}")
        result = compare(original, work / "dist/Gitaa.app")
        result["sourceSha256"] = hashlib.sha256(source.read_bytes()).hexdigest()
        return result
