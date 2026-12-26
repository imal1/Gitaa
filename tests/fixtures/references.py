"""Verify the original Windows screenshots and theme GIF. Download only with --fetch."""

import argparse
import hashlib
import json
import subprocess
import tempfile
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("directory", type=Path)
parser.add_argument(
    "--fetch", action="store_true", help="Download missing images from the published references"
)
args = parser.parse_args()
manifest = json.loads(Path(__file__).with_suffix(".json").read_text())
if args.fetch:
    args.directory.mkdir(parents=True, exist_ok=True)
for name, meta in manifest.items():
    target = args.directory / name
    if not target.exists() and args.fetch:
        with tempfile.TemporaryDirectory(prefix="gitaa-original-") as temp:
            path = Path(temp) / name
            subprocess.run(
                [
                    "/usr/bin/curl",
                    "-qfsSL",
                    "--proto",
                    "=https",
                    "--retry",
                    "2",
                    "--max-time",
                    "150",
                    "--output",
                    str(path),
                    "--",
                    meta["url"],
                ],
                check=True,
            )
            data = path.read_bytes()
        if hashlib.sha256(data).hexdigest() != meta["sha256"]:
            raise SystemExit(f"Source changed: {name}")
        with target.open("xb") as f:
            f.write(data)
    if not target.is_file() or hashlib.sha256(target.read_bytes()).hexdigest() != meta["sha256"]:
        raise SystemExit(f"Missing or different reference: {target}")
print(f"Originals verified: {len(manifest)}")
