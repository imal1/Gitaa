"""Launch the packaged archive through Launch Services. Never uses the user's config."""

import argparse
import hashlib
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

for key in list(os.environ):
    if key.startswith("GIT_"):
        del os.environ[key]
os.environ.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL="/dev/null", GIT_ALLOW_PROTOCOL="file")
project = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("repo", type=Path, help="Path to a trusted disposable Git test repository")
parser.add_argument("--out", type=Path, default=project / "target/launch")
parser.add_argument(
    "--images", type=Path, help="Reference images, to verify the signed build with a git-course fixture"
)
args = parser.parse_args()
repo = args.repo.resolve()
out = args.out.resolve()
out.mkdir(parents=True, exist_ok=True)
archive = project / "dist/Gitaa-arm64.zip"
expected = json.loads((project / "dist/report.json").read_text())
assert hashlib.sha256(archive.read_bytes()).hexdigest() == expected["archive_sha256"]
with tempfile.TemporaryDirectory(prefix="gitaa-launch-") as tmp:
    tmp = Path(tmp)
    if args.images:
        subprocess.run(
            [sys.executable, project / "tests/fixtures/references.py", args.images], check=True
        )
        fixtures = Path(
            subprocess.check_output(
                [project / "tests/fixtures/visual.sh", repo],
                env=dict(os.environ, TMPDIR=str(tmp)),
                text=True,
            ).strip()
        ).resolve()
        repo = fixtures / "history/git-course"
    subprocess.run(["ditto", "-x", "-k", archive, tmp], check=True)
    app = tmp / "Gitaa.app"
    binary = app / "Contents/MacOS/Gitaa"
    assert hashlib.sha256(binary.read_bytes()).hexdigest() == expected["binary_sha256"]
    subprocess.run(["codesign", "--verify", "--strict", "--deep", "--verbose=2", app], check=True)
    data = tmp / "data"
    data.mkdir()
    settings = data / "settings.json"
    settings.write_text(json.dumps({"confirm_trust": False, "theme": "light"}))

    def launch(name, *arguments, document=None, view=None):
        shot = tmp / (name + ".png")
        cmd = ["/usr/bin/open", "-n", "-g", "-W"]
        cmd.extend(["-a", app, document] if document else [app])
        cmd.extend(
            [
                "--env",
                f"GITAA_DATA_DIR={data}",
                "--env",
                "GIT_CONFIG_NOSYSTEM=1",
                "--env",
                "GIT_CONFIG_GLOBAL=/dev/null",
                "--env",
                "GIT_ALLOW_PROTOCOL=file",
                "--env",
                f"GITAA_CAPTURE={shot}",
            ]
        )
        if view:
            cmd.extend(["--env", f"GITAA_CAPTURE_VIEWS={view}"])
        if arguments:
            cmd.extend(["--args", *arguments])
        subprocess.run(cmd, check=True, timeout=45)
        pixels = shot.read_bytes()
        assert pixels.startswith(b"\x89PNG")
        (out / shot.name).write_bytes(pixels)
        return pixels

    empty = launch("browser")
    opened = launch("finder", document=repo)
    files = json.loads(settings.read_text())
    assert Path(files["current"]).resolve() == repo
    assert opened != empty
    first = launch("history", repo)
    restored = launch("restored")
    cfg = json.loads(settings.read_text())
    assert Path(cfg["current"]).resolve() == repo
    oid = cfg["views"][cfg["current"]]["revision"][0]
    assert (
        oid
        == subprocess.check_output(["/usr/bin/git", "-C", repo, "rev-parse", "HEAD"], text=True).strip()
    )
    dark = launch("dark", view="theme:dark")
    assert dark != first and json.loads(settings.read_text())["theme"] == "dark"
    status = launch("status", view="theme:light,status")
    assert (
        status != dark and json.loads(settings.read_text())["views"][cfg["current"]]["page"] == "status"
    )
    result = {
        "verified": True,
        "archive_sha256": expected["archive_sha256"],
        "launchServices": True,
        "documentEvent": True,
        "dark": True,
        "status": True,
        "restored": True,
        "selected": oid,
        "sameCapture": first == restored,
        "openedRepository": first != empty,
    }
    assert result["openedRepository"]
    if args.images:
        # Restore normal saved selections with separate configs. The release
        # binary never receives test-only mouse or modal driver commands.
        session = cfg["views"][cfg["current"]]
        for state, name in [("staged", "staged"), ("uncommitted", "work")]:
            path = fixtures / state / "git-course"
            staged = state == "staged"
            view = {
                "page": "status" if staged else "history",
                "work": not staged,
                "paths": ["README.md"] if staged else [],
                "staged": staged,
                "collapsed": session["collapsed"],
            }
            settings.write_text(
                json.dumps({"theme": "light", "confirm_trust": False, "views": {str(path): view}})
            )
            launch(name, path)
            got = json.loads(settings.read_text())["views"][str(path)]
            assert all(got[k] == view[k] for k in ("page", "paths", "work", "staged"))
        measure = tmp / "measure"
        subprocess.run(
            ["xcrun", "swiftc", "-O", project / "tests/visual/measure.swift", "-o", measure], check=True
        )
        subprocess.run([measure, args.images, out, out / "visual.json", "--release"], check=True)
        visual = json.loads((out / "visual.json").read_text())
        colors = json.loads((out / "dark-colors.json").read_text())
        assert visual and colors and all(r["passed"] for r in visual + colors)
        result.update(geometry=len(visual), swatches=len(colors), restoredFile=True, restoredWork=True)
    (out / "launch.json").write_text(json.dumps(result, indent=2) + "\n")
    print("Archive launched, repository opened, and selected commit restored")
