#!/usr/bin/env python3
"""Record measured external files separately from the signed application."""

import argparse
import json
import platform
import shutil
import subprocess
from pathlib import Path

root = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--out", type=Path, default=root / "target/checks/external.json")
args = parser.parse_args()


def command(*args):
    result = subprocess.run(args, capture_output=True, text=True, timeout=15, check=False)
    return (result.stdout or result.stderr).splitlines()[0].strip() if result.returncode == 0 else None


def measure(path):
    if path.is_file():
        return path.stat().st_size
    return sum(p.stat().st_size for p in path.rglob("*") if not p.is_symlink() and p.is_file())


def record(name, path, version, extent="入口文件", exe=None):
    try:
        label = str(path.relative_to(root))
    except ValueError:
        label = str(path)
    return {
        "name": name,
        "path": label,
        "version": version,
        "bytes": measure(path),
        "extent": extent,
        "executable": exe,
    }


git = Path(command("xcrun", "--find", "git"))
version = command(git, "--version")
git_core = Path(command(git, "--exec-path"))
system = [
    record("Apple Git", git, version),
    record("Git 启动器", Path("/usr/bin/git"), "macOS"),
    record("git-subtree", git_core / "git-subtree", version),
]
for key in ["curl", "ssh", "ssh-add", "ssh-keygen", "opendiff", "qlmanage", "open"]:
    path = Path("/usr/bin") / key
    if path.is_file():
        system.append(
            record(
                key,
                path,
                command(path, "--version")
                if key == "curl"
                else command(path, "-V")
                if key == "ssh"
                else "macOS",
            )
        )

optional = []
for name, pattern, suffix, flags in [
    ("Git LFS", ".tools/deps/git-lfs/*", "bin/git-lfs", ["version"]),
    ("git-flow", ".tools/deps/git-flow/*", "libexec/bin/git-flow", ["version"]),
    ("GNU getopt", ".tools/deps/gnu-getopt/*", "bin/getopt", ["--version"]),
    ("Mercurial", ".tools/hgvenv", "bin/hg", ["--version", "--quiet"]),
    ("GnuPG", ".tools/gnupg", "bin/gpg", ["--version"]),
]:
    path = next((p for p in root.glob(pattern) if (p / suffix).is_file()), None)
    if path:
        optional.append(
            record(
                name,
                path,
                command(path / suffix, *flags),
                "隔离测试目录",
                str((path / suffix).relative_to(root)),
            )
        )
tools = {}
for key in ["git", "git-lfs", "git-flow", "hg", "gpg", "ssh", "curl"]:
    tools[key] = shutil.which(key)
info = {
    "macOS": platform.mac_ver()[0],
    "architecture": platform.machine(),
    "rustc": command("rustc", "--version"),
    "git": version,
    "system": system,
    "optional": optional,
    "detectedOnPath": tools,
    "optional_bytes": sum(i["bytes"] for i in optional),
    "system_entry_bytes": sum(i["bytes"] for i in system),
    "packaged": False,
    "notes": [
        "系统项只计每个入口指向的普通文件，未估算整个 Xcode、系统框架或磁盘增量。",
        "可选项按构建工作区的测试目录统计，不跟随符号链接，不含共享 Python 解释器、系统已安装的动态库和构建工具。",
        "这些外部文件均未放入 Gitaa.app 或应用 ZIP。系统 Git 可以独立执行 Git Flow 操作。",
    ],
}
baseline = Path("/Applications/Sourcetree.app")
if (baseline / "Contents/Info.plist").is_file():
    version = command(
        "/usr/bin/plutil",
        "-extract",
        "CFBundleShortVersionString",
        "raw",
        baseline / "Contents/Info.plist",
    )
    info["sourceTree"] = record("Sourcetree", baseline, version, "普通文件逻辑字节")
args.out.parent.mkdir(parents=True, exist_ok=True)
args.out.write_text(json.dumps(info, indent=2, ensure_ascii=False) + "\n")
