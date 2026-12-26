"""Collect source and local acceptance evidence without bundling repositories or settings."""

import argparse
import hashlib
import json
import subprocess
import tempfile
import zipfile
from collections import Counter
from pathlib import Path

root = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument(
    "--rebuild", action="store_true", help="Also verify an offline build of the source ZIP"
)
parser.add_argument("--checks", type=Path, default=root / "target/checks")
parser.add_argument("--launch", type=Path, default=root / "target/launch")
args = parser.parse_args()
dist = root / "dist"
ui = args.checks / "appkit"
app = dist / "Gitaa.app"
archive = dist / "Gitaa-arm64.zip"


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def load(path):
    return json.loads(path.read_text())


def encode(data):
    return (json.dumps(data, indent=2, ensure_ascii=False) + "\n").encode()


def require(valid, message):
    if not valid:
        raise SystemExit(message)


subprocess.run(["codesign", "--verify", "--deep", "--strict", app], check=True)
package = load(dist / "report.json")
launch = load(args.launch / "launch.json")
require(package["verified"] and launch["verified"], "Run the signed release and launch checks")
require(digest(archive) == launch["archive_sha256"] == package["archive_sha256"], "Archive has changed")
require(digest(app / "Contents/MacOS/Gitaa") == package["binary_sha256"], "Application changed")
require(package["bytes"] <= 17_342_401 and package["rust_percent"] >= 60, "Release gates not satisfied")
require(
    all(
        launch[k]
        for k in ["openedRepository", "restored", "launchServices", "documentEvent", "status", "dark"]
    ),
    "Not all launch scenarios passed",
)
tests = load(args.checks / "tests.json")
visual = load(args.checks / "visual.json")
colors = load(args.checks / "dark-colors.json")
require(
    len(colors) == 10 and all(c["passed"] and c["actual"] == c["original"] for c in colors),
    "Dark palette mismatch",
)
require(tests and all(t["status"] == "passed" for t in tests), "Incomplete tests")
require(
    visual and all(v["passed"] and abs(v["original"] - v["actual"]) <= 2 for v in visual),
    "Visual check failed",
)
release_names = ["browser", "history", "finder", "restored", "dark", "status"]
if "geometry" in launch:
    signed_positions = load(args.launch / "visual.json")
    signed_colors = load(args.launch / "dark-colors.json")
    matching = [r for r in visual if r["screen"] in ("历史", "文件状态", "未提交")]
    require(
        launch["restoredFile"] and launch["restoredWork"], "Failed to restore selected file or work row"
    )
    require(
        len(signed_positions) == len(matching) == launch["geometry"], "Incomplete signed UI evidence"
    )
    require(signed_colors == colors and launch["swatches"] == len(colors), "Signed palette differs")
    for original, signed in zip(matching, signed_positions):
        require(
            all(original[k] == signed[k] for k in ("screen", "anchor", "original"))
            and signed["passed"]
            and abs(signed["original"] - signed["actual"]) <= 2,
            "Signed geometry failed",
        )
    release_names.extend(["staged", "work"])
scenes = Counter(row["screen"] for row in visual)
require(
    set(scenes)
    == {
        "本地",
        "克隆",
        "历史",
        "文件状态",
        "未提交",
        "推送",
        "创建分支",
        "删除分支",
        "Git Flow",
        "合并",
        "检出",
    },
    "Missing reference comparison",
)


# Record actual menu state in two different AppKit responder contexts.
# macOS also injects its own dynamic dictation and writing-tools entries.
menus = {}
for page in ("history", "status"):
    for item in load(ui / "accessibility" / (page + "-menu.json")):
        action = item["action"]
        if action.startswith("_") or action.endswith(":"):
            continue
        key = (item["menu"], item["name"], action)
        entry = menus.setdefault(key, {k: item[k] for k in ("menu", "name", "action", "shortcut")})
        entry[page] = item["enabled"]

dialogs = []
for scenario in sorted(ui.glob("*/scenario.json")):
    for step in load(scenario):
        if not isinstance(step, dict):
            continue
        for response in step.get("dialogs", []):
            title = response.get("title", "")
            if not title:
                continue
            dialogs.append(
                {"case": scenario.parent.name, "title": title, "live": bool(response.get("live"))}
            )

screenshots = sorted(ui.glob("*/*.png"))
summary = {
    "tests": len(tests),
    "appkit": sum(t["name"].startswith("AppKit / ") for t in tests),
    "measurements": len(visual),
    "darkColors": colors,
    "screens": scenes,
    "deviations": Counter(str(v["deviation"]) for v in visual),
    "maxDeviation": max(v["deviation"] for v in visual),
    "menuEntries": len(menus),
    "dialogTitles": len({d["title"] for d in dialogs}),
    "captures": len(screenshots),
    "archive_sha256": package["archive_sha256"],
    "launch": launch,
    "limits": [
        "仅测量已列坐标，未做全界面像素等价判定。",
        "外部托管服务未使用个人账户执行线上写入。",
        "本机临时签名，未公证，其他系统版本未逐台验证。",
    ],
}

source_names = [".gitignore", "Cargo.lock", "Cargo.toml", "README.md", "rustfmt.toml"]
for directory in ["docs", "src", "tests", "resources", "scripts"]:
    for p in sorted((root / directory).rglob("*")):
        if (
            p.is_file()
            and not p.is_symlink()
            and p.suffix in {".md", ".rs", ".sh", ".py", ".json", ".swift", ".txt", ".plist"}
        ):
            source_names.append(str(p.relative_to(root)))

with tempfile.TemporaryDirectory(dir=dist, prefix=".evidence-") as temp:
    stage = Path(temp)
    source = stage / "Gitaa-source.zip"
    evidence = stage / "Gitaa-verification.zip"
    with zipfile.ZipFile(source, "w", compression=zipfile.ZIP_DEFLATED) as bundle:
        for name in source_names:
            bundle.write(root / name, arcname="Gitaa/" + name)
    summary["source_sha256"] = digest(source)
    if args.rebuild:
        from rebuild import rebuild

        summary["rebuild"] = rebuild(source, app)
    (stage / "verification.json").write_bytes(encode(summary))

    with zipfile.ZipFile(evidence, "w", compression=zipfile.ZIP_DEFLATED) as bundle:
        bundle.write(stage / "verification.json", "verification.json")
        bundle.write(root / "docs/verification.md", "README.md")
        bundle.write(root / "tests/fixtures/references.json", "references.json")
        for name in ["report.json", "external.json"]:
            bundle.write(dist / name, name)
        for name in ["tests.json", "visual.json", "dark-colors.json"]:
            bundle.write(args.checks / name, name)
        bundle.write(args.launch / "launch.json", "launch.json")
        if "geometry" in launch:
            for name in ["visual.json", "dark-colors.json"]:
                bundle.write(args.launch / name, "launch/" + name)
        for name in release_names:
            bundle.write(args.launch / (name + ".png"), "launch/" + name + ".png")
        bundle.writestr("menus.json", encode(list(menus.values())))
        bundle.writestr("dialogs.json", encode(dialogs))
        bundle.writestr(
            "source-files.json", encode({path: digest(root / path) for path in source_names})
        )
        for path in screenshots:
            bundle.write(path, arcname="appkit/" + str(path.relative_to(ui)))
    for path in [source, evidence]:
        with zipfile.ZipFile(path) as bundle:
            require(bundle.testzip() is None, "Archive CRC failure")
        path.replace(dist / path.name)
    (stage / "verification.json").replace(dist / "verification.json")
    paths = [
        archive,
        dist / source.name,
        dist / evidence.name,
        dist / "report.json",
        dist / "external.json",
        dist / "verification.json",
    ]
    (stage / "checksums.sha256").write_text("".join(f"{digest(path)}  {path.name}\n" for path in paths))
    (stage / "checksums.sha256").replace(dist / "checksums.sha256")
print("Verified application, source and acceptance evidence")
