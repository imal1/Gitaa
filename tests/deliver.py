"""Collect source and local acceptance evidence without bundling repositories or settings."""

import argparse
import hashlib
import json
import subprocess
import tempfile
import zipfile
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
require(tests and all(t["status"] == "passed" for t in tests), "Incomplete tests")
required_ui = {
    "history_and_diff",
    "menu_bar_and_window",
    "menu_bar_open_repositories",
    "menu_bar_untrusted_repository",
    "menu_bar_mixed_repositories",
    "horizontal_scroll_keeps_diff_columns_pinned",
    "fluid_staging_preserves_dragged_divider",
    "local_repository_views",
    "batch_branches_and_remote_lease",
    "git_flow_and_lfs",
    "merge_picker_live",
    "checkout_picker_live",
}
for name in sorted(required_ui):
    require(any(t["name"] == f"AppKit / {name}" for t in tests), f"Missing AppKit scenario: {name}")
require(
    launch.get("restoredFile") and launch.get("restoredWork"),
    "Failed to restore selected file or work row",
)
release_names = ["browser", "history", "finder", "restored", "dark", "status", "staged", "work"]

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
    "menuEntries": len(menus),
    "dialogTitles": len({d["title"] for d in dialogs}),
    "captures": len(screenshots),
    "archive_sha256": package["archive_sha256"],
    "launch": launch,
    "limits": [
        "截图供人工复核，自动化检查覆盖列出的 macOS 场景。",
        "外部托管服务未使用个人账户执行线上写入。",
        "本机临时签名，未公证，其他系统版本未逐台验证。",
    ],
}

source_names = [".gitignore", "Cargo.lock", "Cargo.toml", "LICENSE", "README.md", "rustfmt.toml"]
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
        for name in ["report.json", "external.json"]:
            bundle.write(dist / name, name)
        bundle.write(args.checks / "tests.json", "tests.json")
        bundle.write(args.launch / "launch.json", "launch.json")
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
