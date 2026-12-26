import os
import pathlib
import subprocess
import tempfile

root = pathlib.Path(tempfile.mkdtemp(prefix="gitaa-100k-"))
for key in list(os.environ):
    if key.startswith("GIT_"):
        del os.environ[key]
os.environ.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL="/dev/null", GIT_ALLOW_PROTOCOL="file")
subprocess.run(["git", "init", "-q", "-b", "main", root], check=True)
proc = subprocess.Popen(["git", "fast-import", "--quiet"], cwd=root, stdin=subprocess.PIPE)
for n in range(100000):
    msg = f"change {n:06d}"
    proc.stdin.write(
        f"commit refs/heads/main\ncommitter Gitaa Test <test@example.invalid> {1600000000 + n} +0000\ndata {len(msg)}\n{msg}\n\n".encode()
    )
proc.stdin.close()
assert proc.wait() == 0
assert subprocess.check_output(["git", "rev-list", "--count", "HEAD"], cwd=root).strip() == b"100000"
print(root)
