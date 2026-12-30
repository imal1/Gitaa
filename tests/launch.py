"""Launch the packaged archive through Launch Services. Never uses the user's config."""

import argparse
import hashlib
import json
import os
import subprocess
import tempfile
from pathlib import Path

for key in list(os.environ):
    if key.startswith("GIT_"):
        del os.environ[key]
os.environ.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL="/dev/null", GIT_ALLOW_PROTOCOL="file")
project = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("repo", nargs="?", type=Path, help="Optional trusted disposable Git repository")
parser.add_argument("--out", type=Path, default=project / "target/launch")
args = parser.parse_args()
out = args.out.resolve()
out.mkdir(parents=True, exist_ok=True)
archive = project / "dist/Gitaa-arm64.zip"
expected = json.loads((project / "dist/report.json").read_text())
assert hashlib.sha256(archive.read_bytes()).hexdigest() == expected["archive_sha256"]
with tempfile.TemporaryDirectory(prefix="gitaa-launch-") as tmp:
    tmp = Path(tmp).resolve()
    # The staged and unstaged changes always belong to this disposable repository.
    sample = tmp / "sample"
    subprocess.run(["/usr/bin/git", "init", "-q", "-b", "main", sample], check=True)
    readme = sample / "README.md"
    readme.write_text("Gitaa\n")
    subprocess.run(["/usr/bin/git", "add", readme.name], cwd=sample, check=True)
    subprocess.run(
        [
            "/usr/bin/git",
            "-c",
            "user.name=Gitaa Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-qm",
            "Initial commit",
        ],
        cwd=sample,
        check=True,
    )
    repo = args.repo.resolve() if args.repo else sample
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
    # Restore selections using the normal saved session format, without the AppKit test driver.
    readme.write_text("modified\n")
    session = cfg["views"][cfg["current"]]
    for staged, name in [(True, "staged"), (False, "work")]:
        action = ["add"] if staged else ["restore", "--staged"]
        subprocess.run(["/usr/bin/git", *action, readme.name], cwd=sample, check=True)
        view = {
            "page": "status" if staged else "history",
            "work": not staged,
            "paths": [readme.name] if staged else [],
            "staged": staged,
            "collapsed": session["collapsed"],
        }
        settings.write_text(
            json.dumps({"theme": "light", "confirm_trust": False, "views": {str(sample): view}})
        )
        launch(name, sample)
        saved = json.loads(settings.read_text())
        assert Path(saved["current"]).resolve() == sample
        got = saved["views"][str(sample)]
        assert all(got[k] == view[k] for k in ("page", "paths", "work", "staged"))
    result.update(restoredFile=True, restoredWork=True)
    (out / "launch.json").write_text(json.dumps(result, indent=2) + "\n")
    print("Archive launched, repository opened, and selected commit restored")
