#!/usr/bin/env python3
"""Run the macOS suite from clean fixtures. Network downloads are never implicit."""

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

project = Path(__file__).resolve().parents[1]
os.chdir(project)
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--full", action="store_true", help="Require all optional tools and visual tests")
parser.add_argument("--large", action="store_true", help="Generate a 100,000-commit test repository")
parser.add_argument("--source", type=Path, help="Existing local git-course clone, read-only")
parser.add_argument("--images", type=Path, help="Folder of original Windows reference PNGs")
parser.add_argument("--out", type=Path, default=Path("target/checks"))
args = parser.parse_args()
output = args.out.resolve()
output.mkdir(parents=True, exist_ok=True)
env = dict(
    {key: value for key, value in os.environ.items() if not key.startswith("GIT_")},
    GITAA_REPORT_DIR=str(output / "appkit"),
    GITAA_CASE="",
    GIT_CONFIG_NOSYSTEM="1",
    GIT_CONFIG_GLOBAL="/dev/null",
    HGRCPATH="/dev/null",
    GIT_ATTR_NOSYSTEM="1",
    GIT_TERMINAL_PROMPT="0",
    GIT_CONFIG_COUNT="0",
)
for name in (
    "GITAA_ASKPASS",
    "GITAA_CAPTURE",
    "GITAA_TEST_SCENARIO",
    "GITAA_CAPTURE_DIALOG",
    "GITAA_CAPTURE_VIEWS",
):
    env.pop(name, None)
if (project / ".tools/cargo/registry").is_dir():
    env.setdefault("CARGO_HOME", str(project / ".tools/cargo"))
tools = [
    ("HG", "hg", ".tools/hgvenv/bin/hg"),
    ("GPG", "gpg", ".tools/gnupg/bin/gpg"),
    ("LFS", "git-lfs", ".tools/deps/git-lfs/*/bin/git-lfs"),
    ("FLOW", "git-flow", ".tools/deps/git-flow/*/libexec/bin/git-flow"),
    ("GETOPT", "getopt", ".tools/deps/gnu-getopt/*/bin/getopt"),
]
for key, command, pattern in tools:
    key = "GITAA_TEST_" + key
    match = next(project.glob(pattern), None)
    if command == "getopt" and not match:
        match = next(
            (
                p
                for p in (
                    Path("/opt/homebrew/opt/gnu-getopt/bin/getopt"),
                    Path("/usr/local/opt/gnu-getopt/bin/getopt"),
                )
                if p.is_file()
            ),
            None,
        )
    value = env.get(key) or match or shutil.which(command)
    if value and os.access(value, os.X_OK):
        path = Path(value).absolute()
        env[key] = str(path)
        env["PATH"] = str(path.parent) + ":" + env["PATH"]
    elif args.full:
        parser.error(f"{command} is required. Supply an executable path via {key}.")
if args.full and (not args.source and not env.get("GITAA_TEST_REFERENCES") or not args.images):
    parser.error("--full requires --images and either --source or GITAA_TEST_REFERENCES")

if args.full:
    subprocess.run([sys.executable, "tests/fixtures/references.py", args.images], check=True)


def run(command, log):
    with (output / log).open("w") as f:
        p = subprocess.Popen(
            command, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT
        )
        for line in p.stdout:
            f.write(line)
            print(line, end="", flush=True)
        return p.wait()


def checks():
    rc = run(
        ["cargo", "test", "--all-targets", "--locked", "--message-format=short", "--no-fail-fast"],
        "cargo-test.log",
    )
    report = []
    for line in (output / "cargo-test.log").read_text().splitlines():
        test = re.fullmatch(r"test ([\w:]+) \.\.\. (ok|FAILED|ignored)", line)
        if not test:
            continue
        name, status = test.groups()
        result = {"ok": "passed", "FAILED": "failed", "ignored": "skipped"}[status]
        if name == "hg_changes_commit_history_and_diff" and not env.get("GITAA_TEST_HG"):
            result = "skipped"
        report.append({"name": name.replace("appkit::", "AppKit / "), "status": result})
    if rc and not any(item["status"] == "failed" for item in report):
        report.append({"name": "Cargo 测试进程", "status": "failed"})
    (output / "tests.json").write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n")
    if not report or rc or (args.full and any(t["status"] != "passed" for t in report)):
        return 1
    if args.images:
        if not env.get("GITAA_TEST_REFERENCES"):
            parser.error("--images requires --source or GITAA_TEST_REFERENCES")
        binary = output / "visual-check"
        subprocess.run(
            ["xcrun", "swiftc", "-O", "tests/visual/measure.swift", "-o", binary], env=env, check=True
        )
        return run([binary, args.images, output / "appkit", output / "visual.json"], "visual.log")
    return 0


with tempfile.TemporaryDirectory(prefix="gitaa-check-") as tmp:
    make_env = {**env, "TMPDIR": tmp}
    if args.source:
        env["GITAA_TEST_REFERENCES"] = subprocess.check_output(
            ["tests/fixtures/visual.sh", args.source.resolve()], env=make_env, text=True
        ).strip()
    if (args.large or args.full) and not env.get("GITAA_TEST_LARGE"):
        env["GITAA_TEST_LARGE"] = subprocess.check_output(
            [sys.executable, "tests/fixtures/history.py"], env=make_env, text=True
        ).strip()
    sys.exit(checks())
