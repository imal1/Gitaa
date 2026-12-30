"""End-to-end tests with real AppKit panels, Git processes, and temporary repositories."""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import traceback
from pathlib import Path

tmp = tempfile.TemporaryDirectory(prefix="gitaa-appkit-")
root = Path(tmp.name).resolve()
# All helper processes need the same signed executable even when Cargo relinks the test target.
exe = root / "Gitaa-test"
shutil.copy2(Path(sys.argv[1]).resolve(), exe)
home = root / "home"
home.mkdir()
out = Path(os.environ.get("GITAA_REPORT_DIR", root / "reports")).resolve()
out.mkdir(exist_ok=True, parents=True)
env = {
    **{key: value for key, value in os.environ.items() if not key.startswith("GIT_")},
    "HOME": str(home),
    "GITAA_TEST_ROOT": str(root),
    "GIT_CONFIG_NOSYSTEM": "1",
    "GIT_CONFIG_GLOBAL": "/dev/null",
    "GIT_ATTR_NOSYSTEM": "1",
    "GIT_TERMINAL_PROMPT": "0",
    "GIT_AUTHOR_NAME": "Gitaa Test",
    "GIT_AUTHOR_EMAIL": "test@example.invalid",
    "GIT_COMMITTER_NAME": "Gitaa Test",
    "GIT_COMMITTER_EMAIL": "test@example.invalid",
    "GIT_EDITOR": "true",
    "HGRCPATH": "/dev/null",
    "HGUSER": "Gitaa Test <test@example.invalid>",
    "GIT_ALLOW_PROTOCOL": "file",
    "LC_ALL": "en_US.UTF-8",
}
for key in (
    "GITAA_CAPTURE_DIALOG",
    "GITAA_CAPTURE_VIEWS",
    "GITAA_ASKPASS",
):
    env.pop(key, None)
results = []


def git(p, *args):
    return subprocess.check_output(
        ["/usr/bin/git", *args], cwd=p, env=env, text=True, stderr=subprocess.STDOUT
    ).rstrip("\n")


def init(name, branch="main"):
    p = root / name
    p.mkdir()
    git(p, "init", "-q", "-b", branch)
    git(p, "config", "user.name", "Gitaa Test")
    git(p, "config", "user.email", "test@example.invalid")
    (p / "README.md").write_text("# Gitaa\nalpha\nbeta\ngamma\n")
    commit(p, "初始提交")
    return p


def commit(p, msg):
    git(p, "add", "-A")
    git(p, "commit", "-qm", msg)


def show(name):
    return {"inspect": name}


def shot(name):
    return {"capture": name}


def act(cmd, *responses, **extra):
    return {"cmd": cmd, "dialogs": responses, **extra}


def panel(title="", /, **fields):
    return {"title": title, "fields": fields}


def select(key, *ids):
    return {"select": key, "ids": ids}


def run(
    suite, repo, steps, settings=None, config=None, editors=None, global_config=None, extra_env=None
):
    dest = out / suite
    dest.mkdir(exist_ok=True)
    (dest / "links.jsonl").unlink(missing_ok=True)
    scenario = dest / "scenario.json"
    scenario.write_text(json.dumps(steps, ensure_ascii=False, indent=2))
    cfg = root / ("config-" + (config or suite))
    cfg.mkdir(exist_ok=True)
    if not (cfg / "settings.json").exists():
        paths = {
            k: env[val]
            for k, val in [
                ("hg", "GITAA_TEST_HG"),
                ("git-flow", "GITAA_TEST_FLOW"),
                ("git-lfs", "GITAA_TEST_LFS"),
                ("getopt", "GITAA_TEST_GETOPT"),
            ]
            if val in env
        }
        (cfg / "settings.json").write_text(
            json.dumps({"paths": paths, "confirm_trust": False, "theme": "light", **(settings or {})})
        )
    cmd = [exe] + ([str(repo)] if repo else [])
    with (dest / "run.log").open("wb") as log:
        r = subprocess.run(
            cmd,
            env={
                **env,
                **(extra_env or {}),
                "GIT_CONFIG_GLOBAL": str(global_config or "/dev/null"),
                "GITAA_TEST_SCENARIO": str(scenario),
                "GITAA_TEST_OUTPUT": str(dest),
                "GITAA_EDITOR_INPUT": json.dumps(editors or {}),
                "GITAA_CAPTURE": str(dest / "test.png"),
                "GITAA_DATA_DIR": str(cfg),
            },
            timeout=90,
            stdout=log,
            stderr=subprocess.STDOUT,
            check=False,
        )
    if r.returncode:
        raise RuntimeError((dest / "run.log").read_text()[-2000:])
    return {r["name"]: r for r in json.loads((dest / "inspect.json").read_text())}


class Skip(Exception):
    pass


def test(f):
    if os.environ.get("GITAA_CASE") and f.__name__ not in os.environ["GITAA_CASE"].split(","):
        return f
    record = {"name": "AppKit / " + f.__name__}
    try:
        f()
        record["status"] = "passed"
    except Skip as e:
        record.update(status="skipped", message=str(e))
    except Exception:  # noqa: BLE001 -- collect all independent scenario failures in one report
        record.update(status="failed", message=traceback.format_exc())
        print(record["message"], file=sys.stderr)
    results.append(record)
    print(
        "test appkit::{} ... {}".format(
            f.__name__, {"passed": "ok", "skipped": "ignored", "failed": "FAILED"}[record["status"]]
        ),
        flush=True,
    )
    (out / "appkit.json").write_text(json.dumps(results, ensure_ascii=False, indent=2))
    return f


@test
def history_and_diff():
    p = init("history-sample")
    git(p, "branch", "docs")
    git(p, "switch", "-qc", "feature/search")
    (p / "分支 文档.md").write_text("中文内容\n")
    commit(p, "添加按作者搜索")
    git(p, "switch", "-q", "main")
    (p / "README.md").write_text("# Gitaa\nOne\nbeta\ngamma\n")
    commit(p, "更新仓库说明")
    git(p, "merge", "--no-ff", "-qm", "合并搜索分支", "feature/search")
    head = git(p, "rev-parse", "HEAD")
    (p / "README.md").write_text("# Gitaa\nchanged\nbeta\ngamma\n")
    r = run(
        "history",
        p,
        [
            {**shot("history"), "rounded": ["log", "revisionFiles"]},
            select("log", 0),
            shot("work"),
            select("pending", 0),
            show("preview"),
            select("log", 1, 2),
            show("compare"),
            {"press": "status"},
            {**shot("status"), "rounded": ["pending"]},
            select("diff", 2),
            {"rounded": ["diff"]},
            "history",
            "search",
            {"fields": {"findQuery": "添加"}, "cmd": "findQuery"},
            shot("search"),
            "theme:dark",
            {**shot("dark"), "rounded": ["log"]},
            "history",
            act("jump", {"title": "跳转到提交", "values": ["HEAD~1"]}),
            show("jump"),
        ],
    )
    assert r["history"]["rows"] == 4 and r["history"]["detail"] == head
    assert r["work"]["work"] and r["work"]["file"] is None and r["preview"]["diff"] == 2
    assert len(r["compare"]["revision"]) == 2
    assert r["status"]["page"] == "Status" and r["status"]["file"] == "README.md"
    assert r["search"]["rows"] == 1 and r["search"]["page"] == "Search" and r["dark"]["theme"] == "dark"
    assert r["jump"]["detail"] == git(p, "rev-parse", "HEAD~1")


@test
def stage_and_commit():
    p = init("partial")
    (p / "README.md").write_text("# Gitaa\nalpha\nbeta\ngamma\nfirst\nsecond\n")
    r = run(
        "partial",
        p,
        [
            "status",
            select("pending", 0),
            select("diff", 4),
            "applyLines",
            show("partial"),
            select("staged", 0),
            shot("index"),
            {"fields": {"draft": "部分提交"}, "cmd": "commit"},
            show("committed"),
        ],
    )
    assert r["partial"]["staged"] == r["partial"]["pending"] == 1
    assert r["index"]["diff"] == 1 and r["index"]["source"] == "Index"
    assert not r["committed"]["draft"] and r["committed"]["pending"] == 1
    assert git(p, "log", "-1", "--format=%s") == "部分提交"
    assert git(p, "show", "HEAD:README.md").endswith("first")
    assert (p / "README.md").read_text().endswith("second\n")


@test
def cancel_commit_and_repository_forms():
    p = init("cancel-actions")
    first = git(p, "rev-parse", "HEAD")
    file = p / "README.md"
    file.write_text("second\n")
    commit(p, "第二次提交")
    head = git(p, "rev-parse", "HEAD")
    file.write_text("staged\n")
    git(p, "add", "README.md")
    file.write_text("pending\n")
    draft = "还没写完的说明"
    dest = root / "not-created"
    r = run(
        "cancel-actions",
        p,
        [
            {"popup": "branchFilter", "choose": "当前分支"},
            {"popup": "branchFilter", "choose": "所有分支"},
            select("log", 2),
            show("prior"),
            {"shortcut": "k"},
            {"editDraft": "insert", "text": draft},
            shot("commit"),
            {"press": "cancelCommit"},
            show("back"),
            "search",
            {"fields": {"findQuery": "初始"}, "cmd": "findQuery"},
            "status",
            {"shortcut": "k"},
            {"shortcut": "escape"},
            show("results"),
            {"press": "cancelSearch"},
            show("original"),
            "status",
            show("draft"),
            "search",
            {"shortcut": "escape"},
            show("previous"),
            "create",
            {"fields": {"dir": str(dest)}, "press": "cancelForm"},
            show("returned"),
            "home",
            "add",
            {"fields": {"dir": str(p)}, "shortcut": "escape"},
            show("local"),
            "clone",
            shot("clone"),
            {"press": "cancelForm"},
            show("cancelled"),
            "remote",
            "clone",
            {"shortcut": "escape"},
            show("remote"),
        ],
    )
    assert r["prior"]["detail"] == r["back"]["detail"] == first
    assert r["back"]["page"] == "History" and r["back"]["draft"] == draft
    assert r["results"]["page"] == "Search" and r["results"]["rows"] == 1
    assert r["results"]["detail"] == first and r["draft"]["draft"] == draft
    assert r["original"]["page"] == "History" and r["original"]["detail"] == first
    assert r["original"]["rows"] == 2 and r["previous"]["page"] == "Status"
    assert r["returned"]["page"] == "Status" and r["returned"]["draft"] == draft
    assert r["local"]["page"] == r["cancelled"]["page"] == "Local" and not dest.exists()
    assert r["remote"]["page"] == "Remote"
    assert git(p, "rev-parse", "HEAD") == head
    assert git(p, "show", ":README.md") == "staged" and file.read_text() == "pending\n"


@test
def cancel_running_clone():
    source = init("slow-source")
    target = root / "cancelled-checkout"
    (source / ".gitattributes").write_text("README.md filter=slow\n")
    commit(source, "模拟慢速检出")
    config = root / "clone.gitconfig"
    config.write_text('[filter "slow"]\n\tsmudge = "sleep 5; cat"\n')
    result = run(
        "cancel-clone",
        None,
        [
            "clone",
            {"fields": {"url": str(source), "dir": str(target)}, "cmd": "submitForm"},
            {"enabled": {"submitForm": False}, "press": "cancelFormJob"},
            show("stopped"),
            {"enabled": {"submitForm": True}, "press": "cancelForm"},
            show("back"),
        ],
        global_config=config,
    )
    assert result["stopped"]["page"] == "Clone" and "已取消" in result["stopped"]["notice"]
    assert result["back"]["page"] == "Local" and not result["back"]["bookmarks"]


@test
def branch_tag_merge_and_reset():
    p = init("branches")
    original = git(p, "rev-parse", "HEAD")
    (p / "feature.txt").write_text("topic\n")
    r = run(
        "branch",
        p,
        [
            act("branch", panel("创建分支", name="topic")),
            show("topic"),
            "status",
            "stageAll",
            {"fields": {"draft": "topic change"}, "cmd": "commit"},
            act("tag", panel("创建标签", name="v1", at="HEAD", message="release")),
            act("checkout", panel("检出", ref=0, commit="main")),
            show("main"),
            act("merge", panel("合并", target=0, custom="topic", mode=1)),
            show("merge"),
            act("reset", panel("重置", target="HEAD~1", kind=2), {"title": "重置分支", "answer": 1}),
            show("cancel"),
        ],
    )
    assert r["topic"]["branch"] == "topic" and r["main"]["branch"] == "main"
    assert git(p, "rev-parse", "HEAD^1") == original
    assert git(p, "rev-parse", "HEAD^2") == git(p, "rev-parse", "v1^{commit}")
    assert git(p, "status", "--porcelain") == ""


@test
def watch_and_tabs():
    p = init("tabs")
    q = init("tab2")
    r = run(
        "tabs",
        p,
        [
            "status",
            {"fields": {"draft": "暂存的说明"}, "cmd": "open_path:" + str(q)},
            show("second"),
            "prevTab",
            show("first"),
            {"write": "外部修改.md"},
            {"wait": 14},
            show("watched"),
            {"split": "sidebar", "at": 260},
            "refresh",
            show("layout"),
        ],
        config="tabs",
    )
    assert r["second"]["tabs"] == 2 and r["first"]["draft"] == "暂存的说明"
    assert r["watched"]["pending"] == 1 and r["watched"]["draft"] == "暂存的说明"
    assert abs(r["layout"]["frames"]["staged"][0] - 261) <= 2
    reopened = run("reopen", None, [show("restore")], config="tabs")["restore"]
    assert reopened["tabs"] == 2 and reopened["draft"] == "暂存的说明" and reopened["page"] == "Status"
    assert abs(reopened["frames"]["staged"][0] - 261) <= 2


@test
def menu_bar_and_window():
    p = init("menu-work")
    git(p, "switch", "-qc", "peer")
    git(p, "commit", "--allow-empty", "-qm", "upstream")
    git(p, "switch", "-q", "main")
    git(p, "commit", "--allow-empty", "-qm", "local")
    git(p, "branch", "--set-upstream-to=peer")
    (p / ".git/info/exclude").write_text("ignored.txt\n")
    (p / "ignored.txt").write_text("ignored\n")
    (p / "README.md").write_text("staged\n")
    git(p, "add", "README.md")
    (p / "README.md").write_text("also unstaged\n")
    settings = panel("Gitaa 设置", iconPlacement=1, menuBarSummary=True, fileFilter=4)
    r = run(
        "menu-bar",
        None,
        [
            show("empty"),
            {"menuBar": "打开仓库…", "dialogs": [{"title": "打开本地仓库", "path": str(p)}]},
            act("settings", dict(settings, cancel=True)),
            show("default"),
            {"captureMenuBar": "icon"},
            {"menuBar": "设置…", "dialogs": [dict(settings, capture="general")]},
            show("summary"),
            {"captureMenuBar": "summary"},
            {"menuBar": "查看文件状态"},
            {"fields": {"draft": "关窗保留草稿"}, "closeWindow": True},
            show("closed"),
            {"write": "new.txt"},
            {"wait": 14},
            show("watched"),
            {"menuBar": "刷新仓库"},
            show("refreshed"),
            {"menuBar": "显示主窗口"},
            show("restored"),
        ],
    )
    assert "未打开仓库" in r["empty"]["menuBar"]["tip"]
    assert "refresh" not in r["empty"]["menuBar"]["actions"]
    assert r["default"]["dock"] and r["default"]["menuBar"]["template"]
    assert not r["default"]["menuBar"]["title"] and not r["summary"]["dock"]
    assert r["summary"]["menuBar"]["title"] == "main ±1 ↑1 ↓1"
    assert "已暂存 1 个" in r["summary"]["menuBar"]["tip"] and r["summary"]["files"] == 2
    assert not r["closed"]["windowVisible"] and not r["refreshed"]["windowVisible"]
    assert r["watched"]["menuBar"]["title"] == "main ±2 ↑1 ↓1"
    assert r["restored"]["page"] == "Status" and r["restored"]["windowVisible"]
    assert r["restored"]["draft"] == "关窗保留草稿"
    r = run(
        "menu-reopen",
        None,
        [
            show("saved"),
            act("settings", panel("Gitaa 设置", iconPlacement=2)),
            show("dockOnly"),
            act("settings", panel("Gitaa 设置", iconPlacement=0, menuBarSummary=False)),
            show("both"),
            {"closeWindow": True},
            "open_path:" + str(p),
            show("external"),
        ],
        config="menu-bar",
    )
    assert not r["saved"]["dock"] and r["saved"]["menuBar"]["title"] == "main ±2 ↑1 ↓1"
    assert r["dockOnly"]["dock"] and "menuBar" not in r["dockOnly"]
    assert r["both"]["dock"] and not r["both"]["menuBar"]["title"]
    assert r["external"]["windowVisible"]
    failed = run(
        "menu-error",
        p,
        [show("failed")],
        settings={"paths": {"git": "/usr/bin/false"}, "menu_bar_summary": True},
    )["failed"]["menuBar"]
    assert failed["title"] == "!" and "无法读取仓库状态" in failed["tip"]
    assert "refresh" in failed["actions"]


@test
def menu_bar_open_repositories():
    p = init("overview-front")
    git(p, "switch", "-qc", "peer")
    git(p, "commit", "--allow-empty", "-qm", "upstream")
    git(p, "switch", "-q", "main")
    git(p, "branch", "--set-upstream-to=peer")
    q = init("overview:lib", "dev")
    git(q, "branch", "peer")
    git(q, "commit", "--allow-empty", "-qm", "local")
    git(q, "branch", "--set-upstream-to=peer")
    conflict = init("overview-conflict")
    git(conflict, "switch", "-qc", "topic")
    (conflict / "README.md").write_text("topic\n")
    commit(conflict, "topic")
    git(conflict, "switch", "-q", "main")
    (conflict / "README.md").write_text("main\n")
    commit(conflict, "main")
    try:
        git(conflict, "merge", "topic")
    except subprocess.CalledProcessError as error:
        assert "CONFLICT" in error.output
    closed = init("overview-closed")
    (closed / "untracked").touch()
    r = run(
        "menu-overview",
        p,
        [
            "status",
            {"wait": 6},
            show("all"),
            {"fields": {"draft": "保留说明"}, "closeWindow": True},
            {"writeTab": 1, "write": "external.txt"},
            {"wait": 14},
            show("watched"),
            {"menuBar": "刷新全部仓库"},
            {"wait": 5},
            show("refreshed"),
            {"menuBar": "共享库  ·  dev ±1 ↑1"},
            {"wait": 5},
            show("switched"),
            "home",
            {"wait": 5},
            show("home"),
            {"menuBar": "主项目  ·  main ✓ ↓1"},
            show("restored"),
            "close:2",
            show("two"),
            act("settings", panel("Gitaa 设置", menuBarScope=1)),
            show("current"),
        ],
        settings={
            "open": [str(p), str(q), str(conflict)],
            "menu_bar_summary": True,
            "bookmarks": [
                {"root": str(p), "label": "主项目"},
                {"root": str(q), "label": "共享库"},
                {"root": str(conflict), "label": "有冲突"},
                {"root": str(closed), "label": "未打开"},
            ],
        },
    )
    first = r["all"]["menuBar"]
    assert first["title"] == "!1 · 1 个有改动 ↑1 ↓1"
    assert "已打开 3 个仓库" in first["tip"] and "未打开" not in first["tip"]
    assert [v["title"] for v in first["repositories"]] == [
        "有冲突  ·  main !1",
        "主项目  ·  main ✓ ↓1",
        "共享库  ·  dev ✓ ↑1",
    ]
    assert [v["selected"] for v in first["repositories"]] == [False, True, False]
    for name in ("watched", "refreshed", "switched", "home"):
        assert r[name]["menuBar"]["title"] == "!1 · 2 个有改动 ↑1 ↓1"
    assert not r["refreshed"]["windowVisible"]
    assert r["switched"]["windowVisible"] and r["switched"]["branch"] == "dev"
    assert r["switched"]["menuBar"]["repositories"][2]["selected"]
    assert not any(v["selected"] for v in r["home"]["menuBar"]["repositories"])
    assert r["restored"]["draft"] == "保留说明" and r["restored"]["page"] == "Status"
    assert r["two"]["menuBar"]["title"] == "1 个有改动 ↑1 ↓1"
    assert len(r["two"]["menuBar"]["repositories"]) == 2
    assert r["current"]["menuBar"]["title"] == "main ✓ ↓1"
    assert not r["current"]["menuBar"]["repositories"]
    saved = run(
        "menu-overview-reopen",
        None,
        [
            show("saved"),
            act("settings", panel("Gitaa 设置", menuBarScope=0, menuBarSummary=False)),
            {"wait": 5},
            show("icon"),
            "close:1",
            show("single"),
        ],
        config="menu-overview",
    )
    assert saved["saved"]["menuBar"]["title"] == "main ✓ ↓1"
    assert "refresh" in saved["saved"]["menuBar"]["actions"]
    assert not saved["icon"]["menuBar"]["title"]
    assert len(saved["icon"]["menuBar"]["repositories"]) == 2
    assert "工作区干净" in saved["single"]["menuBar"]["tip"]


@test
def menu_bar_untrusted_repository():
    p = init("untrusted-tab")
    marker = root / "unexpected-read"
    hook = root / "git-probe"
    hook.write_text(f"#!/bin/sh\ntouch '{marker}'\nexec /usr/bin/git \"$@\"\n")
    hook.chmod(0o755)
    settings = {
        "open": [str(p)],
        "confirm_trust": True,
        "menu_bar_summary": True,
        "paths": {"git": str(hook)},
    }
    r = run(
        "menu-untrusted",
        None,
        [{"menuBar": "刷新全部仓库"}, {"wait": 4}, show("blocked")],
        settings=settings,
    )["blocked"]["menuBar"]
    assert "待确认信任" in r["tip"] and r["title"] == "1 个仓库 ?1"
    assert not marker.exists()
    r = run(
        "menu-current-only",
        None,
        [
            {"wait": 4},
            show("home"),
            act("settings", panel("Gitaa 设置", menuBarScope=0, iconPlacement=2)),
            {"wait": 4},
            show("dock"),
        ],
        settings=dict(settings, confirm_trust=False, menu_bar_scope="current"),
    )
    assert not r["home"]["menuBar"]["repositories"] and "menuBar" not in r["dock"]
    assert not marker.exists()


@test
def menu_bar_mixed_repositories():
    if not env.get("GITAA_TEST_HG"):
        raise Skip("需要 Mercurial")
    p = init("mixed-front")
    q = init("mixed-detached")
    head = git(q, "rev-parse", "HEAD")
    git(q, "switch", "--detach", "-q")
    (q / "README.md").write_text("staged\n")
    git(q, "add", "README.md")
    (q / "README.md").write_text("unstaged\n")
    bare = root / "mixed.git"
    git(root, "clone", "-q", "--bare", str(p), str(bare))
    hg = root / "mixed-hg"
    subprocess.run([env["GITAA_TEST_HG"], "init", hg], env=env, check=True)
    (hg / "new.txt").touch()
    invalid = root / "mixed-invalid"
    invalid.mkdir()
    r = run(
        "menu-mixed",
        p,
        [{"wait": 24}, show("mixed"), "close:4", "close:3", "close:1", show("clean")],
        settings={"open": list(map(str, (p, q, bare, hg, invalid))), "menu_bar_summary": True},
    )
    mixed = r["mixed"]["menuBar"]
    assert mixed["title"] == "2 个有改动 ?1"
    rows = mixed["repositories"]
    assert f"HEAD @ {head[:7]} ±1" in rows[1]["title"] and "已暂存 1 个" in rows[1]["tip"]
    assert "裸仓库" in rows[2]["title"] and "default ±1" in rows[3]["title"]
    assert "无法读取" in rows[4]["title"]
    assert r["clean"]["menuBar"]["title"] == "2 个仓库 ✓"


@test
def bookmark_create_clone_group():
    p = init("source")
    q = root / "本地 副本"
    b = root / "empty"
    r = run(
        "bookmarks",
        None,
        [
            shot("local"),
            act("newGroup", {"title": "新建文件夹", "values": ["开发"]}),
            {"press": "clone"},
            {"fields": {"url": str(p)}, "cmd": "cloneSource"},
            {"fields": {"dir": str(q), "name": "file clone"}},
            shot("clone"),
            "submitForm",
            show("cloned"),
            "home",
            act("groupEdit", panel("管理分组", name="开发组")),
            show("renamed"),
            "create",
            {"fields": {"dir": str(b), "name": "new repo"}, "cmd": "submitForm"},
            show("created"),
            "home",
            "add",
            {"fields": {"dir": str(p), "name": "original", "openCreated": False}, "cmd": "submitForm"},
            shot("library"),
            act("groupEdit", panel("管理分组", act=1), {"title": "移除分组"}),
            show("ungrouped"),
        ],
    )
    assert r["cloned"]["rows"] == 1 and git(q, "rev-parse", "HEAD") == git(p, "rev-parse", "HEAD")
    assert r["renamed"]["groups"] == ["开发组"]
    assert (b / ".git").exists() and r["created"]["tabs"] == 2
    assert r["library"]["bookmarks"] == 3 and r["ungrouped"]["groups"] == []


def sourcetree_archive(items):
    """Model the keyed archive, including references back to parent groups."""
    from plistlib import FMT_BINARY, UID, dumps

    objects = ["$null"]

    def ref(value):
        objects.append(value)
        return UID(len(objects) - 1)

    array = ref({"$classname": "NSMutableArray", "$classes": ["NSMutableArray", "NSArray", "NSObject"]})
    node = ref({"$classname": "STBrowserNode", "$classes": ["STBrowserNode", "NSObject"]})

    def children(items, parent):
        rows = []
        for name, value in items:
            folder = isinstance(value, list)
            row = {"$class": node, "isLeaf": ref(not folder), "name": ref(name), "parent": parent}
            key = ref(row)
            row["children"] = children(value, key) if folder else UID(0)
            row["path"] = UID(0) if folder else ref(str(value))
            rows.append(key)
        return ref({"$class": array, "NS.objects": rows})

    archive = {
        "$archiver": "NSKeyedArchiver",
        "$version": 100000,
        "$top": {"root": children(items, UID(0))},
        "$objects": objects,
    }
    return dumps(archive, fmt=FMT_BINARY)


@test
def sourcetree_import_bookmarks():
    source = root / "sourcetree-home"
    file = source / "Library/Application Support/SourceTree/browser.plist"
    file.parent.mkdir(parents=True)
    p, q, other = (init(source / name) for name in ("网站 前台", "移动端", "existing"))
    alias = source / "link"
    alias.symlink_to(p, target_is_directory=True)
    content = sourcetree_archive([
        ("团队", [("应用", [("前台", p), ("重复", alias)]), ("已有", other)]),
        ("前台", q),
        ("已移动", source / "missing"),
    ])
    file.write_bytes(content)
    title = "从 Sourcetree 导入仓库"
    config = "sourcetree"
    environment = {"HOME": str(source)}
    original = {"label": "保留原名", "root": str(other), "group": "个人", "account": "keep"}
    data = run(
        config,
        None,
        [
            {"enabled": {"importSourcetree": True}},
            {"press": "importSourcetree", "dialogs": [{"title": title, "cancel": True}]},
            show("cancel"),
            {"fields": {"homeSearch": "no matches"}, "cmd": "homeSearch"},
            act("importSourcetree", {
                "title": title,
                "capture": "preview",
                "interactions": [
                    {"event": "none", "expect": {"repo0": False, "repo1": False}},
                    {"event": "all", "expect": {"repo0": True, "repo1": True}},
                    {"set": {"repo1": False}, "event": "picked"},
                ],
            }),
            show("partial"),
            act("importSourcetree", {"title": title}),
            show("all"),
            act("importSourcetree", {"title": "没有可导入的仓库"}),
            shot("library"),
            show("again"),
            {"popup": "group", "choose": "团队"},
            show("parent"),
            {"popup": "group", "choose": "团队/应用"},
            show("child"),
            {"popup": "group", "choose": "未分组"},
            show("ungrouped"),
            {"popup": "group", "choose": "个人"},
            "add",
            {"popup": "dstGroup", "choose": "团队"},
            {"press": "cancelForm"},
            show("personal"),
            {"popup": "group", "choose": "全部分组"},
            {"popup": "bookmarkSort", "choose": "自定义顺序"},
            show("unfiltered"),
        ],
        settings={"bookmarks": [original], "groups": ["个人"], "confirm_trust": True},
        extra_env=environment,
    )
    assert data["cancel"]["bookmarks"] == 1 and data["cancel"]["groups"] == ["个人"]
    partial = data["partial"]
    assert partial["bookmarks"] == len(partial["filtered"]) == 2
    assert set(partial["groups"]) == {"个人", "团队", "团队/应用"}
    existing, added = partial["allBookmarks"]
    assert existing == data["cancel"]["allBookmarks"][0] and existing["account"] == "keep"
    assert added["root"] == str(p) and added["label"] == "前台" and added["group"] == "团队/应用"
    assert added["vcs"] == "Git" and not added["account"] and not added["trusted"]
    assert added["trusted_identity"] is None
    all_repos = data["all"]["allBookmarks"]
    assert len(all_repos) == 3 and all_repos[-1]["root"] == str(q)
    assert all_repos[-1]["label"] == "前台" and not all_repos[-1]["group"]
    assert data["again"]["allBookmarks"] == all_repos and not data["again"]["tabs"]
    assert data["parent"]["filtered"] == data["child"]["filtered"] == [1]
    assert data["ungrouped"]["filtered"] == [2] and data["personal"]["filtered"] == [0]
    assert data["unfiltered"]["filtered"] == [0, 1, 2]
    reopened = run(
        "sourcetree-after",
        None,
        [
            show("restored"),
            act(f"open_path:{p}", {"title": "信任此仓库", "answer": 1}),
            show("declined"),
        ],
        config=config,
        extra_env=environment,
    )
    assert reopened["restored"]["allBookmarks"] == all_repos
    assert reopened["declined"]["tabs"] == 0
    assert file.read_bytes() == content and not git(p, "status", "--porcelain")


@test
def sourcetree_import_backup():
    source = root / "backup-home"
    source.mkdir()
    file = source / "browser.plist"
    bad = source / "damaged.plist"
    bad.write_bytes(b"bplist00broken")
    current = init(source / "current")
    repo = init(source / "import backup")
    file.write_bytes(sourcetree_archive([("", repo)]))
    choose = "选择 Sourcetree 的 browser.plist"
    results = run(
        "sourcetree-backup",
        current,
        [
            "status",
            act("importSourcetree", {"title": choose}, fields={"draft": "未完成的提交"}),
            show("cancel"),
            act(
                "importSourcetree",
                {"title": choose, "path": str(bad)},
                {"title": "无法读取 Sourcetree 书签"},
                {"title": choose, "path": str(file)},
                {"title": "从 Sourcetree 导入仓库"},
            ),
            show("import"),
            f"open_path:{current}",
            show("return"),
        ],
        extra_env={"HOME": str(source)},
    )
    assert results["cancel"]["page"] == "Status" and results["cancel"]["bookmarks"] == 1
    assert results["import"]["page"] == "Local" and results["import"]["bookmarks"] == 2
    assert results["import"]["allBookmarks"][1]["label"] == repo.name
    assert results["import"]["tabPaths"] == [str(current)]
    assert results["return"]["draft"] == "未完成的提交"


@test
def remote_push_fetch_pull():
    p = init("pushing")
    bare = root / "local.git"
    git(root, "init", "--bare", "-q", "-b", "main", str(bare))
    git(p, "remote", "add", "origin", str(bare))
    r = run("push", p, [act("push", {"title": "推送", "capture": "push"}), show("pushed")])
    assert git(p, "rev-parse", "HEAD") == git(bare, "rev-parse", "main")
    assert git(p, "rev-parse", "--abbrev-ref", "@{upstream}") == "origin/main"
    peer = root / "peer"
    git(root, "clone", "-q", str(bare), str(peer))
    (peer / "new.txt").write_text("new\n")
    commit(peer, "push from peer")
    git(peer, "push", "-q")
    r = run(
        "pull",
        p,
        [
            act("fetch", panel("抓取")),
            show("fetched"),
            act("pull", panel("拉取", strategy=2)),
            show("pulled"),
        ],
    )
    assert (p / "new.txt").read_text() == "new\n"
    assert r["pulled"]["rows"] == 2


@test
def resolve_and_abort_conflicts():
    p = init("conflict")
    git(p, "switch", "-qc", "topic")
    (p / "README.md").write_text("theirs\n")
    commit(p, "theirs")
    git(p, "switch", "-q", "main")
    (p / "README.md").write_text("ours\n")
    commit(p, "ours")

    def conflict():
        try:
            git(p, "merge", "topic")
        except subprocess.CalledProcessError as e:
            assert "CONFLICT" in e.output
        else:
            raise AssertionError("expected conflict")

    conflict()
    r = run("abort", p, ["status", shot("conflict"), act("abort", {"title": "终止"}), show("after")])
    assert r["conflict"]["operation"] == "merge" and not r["after"]["operation"]
    assert "冲突 1 个" in r["conflict"]["menuBar"]["tip"]
    assert "工作区干净" in r["after"]["menuBar"]["tip"]
    assert "topic" in r["conflict"]["draft"] and not r["after"]["draft"]
    assert (p / "README.md").read_text() == "ours\n"
    conflict()
    r = run(
        "resolved",
        p,
        [
            "status",
            {"fields": {"draft": "merge topic"}, "cmd": "refresh"},
            act("resolve", panel("解决冲突", mode=3), {"title": "覆盖冲突文件"}),
            show("edited"),
            "commit",
            show("merged"),
        ],
    )
    assert r["edited"]["draft"] == "merge topic" and not r["merged"]["draft"]
    assert len(git(p, "rev-list", "--parents", "-1", "HEAD").split()) == 3
    assert git(p, "show", "HEAD:README.md") == "theirs" and not git(p, "status", "--porcelain")


@test
def patch_archive_export():
    import zipfile

    p = init("exports")
    patch = root / "changes.patch"
    archive = root / "snapshot.zip"
    copied = root / "exported.md"
    (p / "README.md").write_text("# Gitaa\none change\n")
    r = run(
        "exports",
        p,
        [
            act("exportFile", {"title": "导出文件", "path": str(copied)}),
            act(
                "archive",
                {"title": "归档", "values": ["HEAD"]},
                {"title": "保存归档", "path": str(archive)},
            ),
            "status",
            act("createPatch", panel("创建补丁", kind=0), {"title": "导出补丁", "path": str(patch)}),
            act("discard", {"title": "丢弃文件更改"}),
            show("discarded"),
            act("applyPatch", {"title": "应用补丁", "path": str(patch)}, panel("应用补丁", dry=False)),
            show("applied"),
        ],
    )
    assert "one change" in patch.read_text()
    assert copied.read_text() == zipfile.ZipFile(archive).read("README.md").decode()
    assert r["discarded"]["files"] == 0 and r["applied"]["files"] == 1


@test
def stash_paths_revert_and_amend():
    p = init("stashes")
    (p / "README.md").write_text("change\n")
    (p / "new.md").write_text("untracked\n")
    r = run(
        "stashes", p, ["status", act("stash", panel("贮藏", msg="save", new=True)), show("stashed")]
    )
    assert r["stashed"]["files"] == 0
    assert "save" in git(p, "stash", "list")
    git(p, "stash", "pop", "-q")
    r = run(
        "amend",
        p,
        [
            "status",
            "stageAll",
            {"fields": {"draft": "change"}, "cmd": "commit"},
            "amend",
            show("amend"),
            act("commit", {"title": "修改上次提交"}, fields={"draft": "amended"}),
            "history",
            act("revert", panel("反向提交", target="HEAD")),
            show("reverted"),
        ],
    )
    assert r["amend"]["draft"] == "change" and git(p, "log", "-1", "--format=%s", "HEAD~1") == "amended"
    assert git(p, "rev-parse", "HEAD^{tree}") == git(p, "rev-parse", "HEAD~2^{tree}")


@test
def modules_subtree_worktree_bisect():
    p = init("advanced")
    a = init("library")
    b = root / "other checkout"
    r = run(
        "advanced",
        p,
        [
            act("submodule", panel("子模块", action=0, url=str(a), path="libs/core")),
            "status",
            {"fields": {"draft": "add module"}, "cmd": "commit"},
            show("module"),
            act("submodule", panel("子模块", action=1, path="libs/core")),
            act("subtree", panel("子树", action=0, remote=str(a), prefix="nested", rev="main")),
            show("subtree"),
            act("worktree", panel("工作树", action=2, branch="other", dir=str(b))),
            act("worktree", panel("工作树", action=4, dir=str(b))),
            act("worktree", panel("工作树", action=5, dir=str(b))),
            act("worktree", panel("工作树", action=3, dir=str(b)), {"title": "删除工作树"}),
            act("bisect", panel("二分", action=0, good="HEAD~2", bad="HEAD")),
            show("bisect"),
            act("bisect", panel("二分", action=4)),
            show("reset"),
        ],
    )
    assert "子模块" in r["module"]["nav"] and "子树" in r["subtree"]["nav"]
    assert (p / "libs/core/README.md").is_file() and (p / "nested/README.md").is_file()
    assert not b.exists()
    assert r["bisect"]["operation"] == "bisect" and r["reset"]["branch"] == "main"


@test
def rebase_interactive_and_cherry_pick():
    p = init("rebases")
    git(p, "switch", "-qc", "topic")
    (p / "one").write_text("a")
    commit(p, "first topic")
    (p / "two").write_text("b")
    commit(p, "second topic")
    git(p, "switch", "-q", "main")
    (p / "three").write_text("c")
    commit(p, "main advances")
    git(p, "switch", "-q", "topic")
    r = run(
        "rebase",
        p,
        [
            act("rebase", panel("变基", target=0, custom="main")),
            show("rebased"),
            act("interactive", panel("交互式变基", custom="main")),
            show("squashed"),
            act("checkout", panel("检出", ref=0, commit="main")),
            act("cherry", panel("拣选", target="topic")),
            show("cherry"),
        ],
        editors={"--edit-rebase": dict(panel("交互式变基", action1=4), capture="sequence")},
    )
    assert (
        r["rebased"]["branch"] == r["squashed"]["branch"] == "topic" and r["cherry"]["branch"] == "main"
    )
    assert git(p, "rev-list", "--count", "topic") == "3"
    assert git(p, "rev-parse", "HEAD^{tree}") == git(p, "rev-parse", "topic^{tree}")
    assert git(p, "branch", "--show-current") == "main" and (p / "three").is_file()
    assert "cherry picked" in git(p, "log", "-1", "--format=%B")


@test
def git_flow_and_lfs():
    if not env.get("GITAA_TEST_FLOW") or not env.get("GITAA_TEST_LFS"):
        raise Skip("需要 git-flow 和 git-lfs")
    p = init("flow", "master")
    r = run(
        "flow",
        p,
        [
            act(
                "flow",
                dict(
                    panel("初始化 Git Flow", **{"prefix.feature": "custom/"}),
                    interactions=[
                        {"event": "flowMore", "set": {"prefix.bugfix": "repair/"}},
                        {
                            "event": "defaults",
                            "expect": {
                                "prefix.bugfix": "bugfix/",
                                "prefix.feature": "feature/",
                                "branch.master": "master",
                            },
                        },
                        {"event": "flowMore", "set": {"prefix.versiontag": "v"}},
                    ],
                    capture="initialise",
                ),
            ),
            act("flow", panel("Git Flow", action=1, name="demo", engine=1)),
            show("feature"),
            act("lfs", panel("Git LFS", action=0)),
            act("lfs", panel("Git LFS", action=1, file="*.psd")),
            {"write": "design.psd"},
            "refresh",
            "status",
            "stageAll",
            {"fields": {"draft": "LFS asset"}, "cmd": "commit"},
            act("flow", panel("Git Flow", action=2, name="demo", engine=1), {"title": "完成工作流"}),
            show("done"),
        ],
    )
    assert git(p, "config", "gitflow.prefix.versiontag") == "v"
    assert r["feature"]["branch"] == "feature/demo" and r["done"]["branch"] == "develop"
    assert not git(p, "branch", "--list", "feature/demo")
    assert "filter=lfs" in (p / ".gitattributes").read_text()
    assert "https://git-lfs.github.com/spec/v1" in git(p, "show", "HEAD:design.psd")


@test
def mercurial_workflow():
    if not env.get("GITAA_TEST_HG"):
        raise Skip("需要 Mercurial")
    p = root / "hg"
    hg = env["GITAA_TEST_HG"]
    subprocess.run([hg, "init", p], env=env, check=True)
    (p / "中文.md").write_text("before\n")
    r = run(
        "mercurial",
        p,
        [
            "status",
            "stageAll",
            {"fields": {"draft": "初始提交"}, "cmd": "commit"},
            "history",
            shot("hg"),
            act("hg", panel("Mercurial", action=2, name="feature", rev=".")),
            show("bookmarked"),
            "status",
            {"write": "second.txt"},
            "refresh",
            "stageAll",
            {"fields": {"draft": "二次提交"}, "cmd": "commit"},
            "history",
            show("second"),
        ],
    )
    assert r["hg"]["rows"] == 1 and r["second"]["rows"] == 2
    assert "default" in r["hg"]["menuBar"]["tip"] and "上游" not in r["hg"]["menuBar"]["tip"]
    assert "feature" in r["bookmarked"]["nav"]
    assert not subprocess.check_output([hg, "status"], cwd=p, env=env)


@test
def grouped_settings_and_shortcuts():
    p = init("grouped-settings")
    shared = "grouped-settings"
    title = "Gitaa 设置"

    def tab(number, capture):
        return {
            "title": title,
            "interactions": [{"set": {"section": number}, "event": "section"}],
            "capture": capture,
            "cancel": True,
        }

    run(
        "settings-home",
        None,
        [
            act("settings", tab(4, "services")),
            act("settings:diff", {
                "title": title,
                "interactions": [{"expect": {"section": 2, "diffChoice": 0, "diffMode": 0}}],
                "capture": "diff-settings",
                "cancel": True,
            }),
            act("tools", {
                "title": "外部工具",
                "interactions": [
                    {"expect": {"section": 3}},
                    {"event": "goDiff", "expect": {"section": 2}},
                ],
                "cancel": True,
            }),
            act("settings", panel(title, theme=2, bookmarkSort=2, font="8"), error="字号"),
            act("settings", panel(title, theme=2, diffChoice=6, diff="bad --arg"), error="请勿输入命令"),
            act("settings", panel(title, diffChoice=6, diff="/nonexistent/gitaa"), error="路径无效"),
            act("settings", {
                "title": title,
                "interactions": [{"expect": {"theme": 1, "bookmarkSort": 0, "diffChoice": 0}}],
                "cancel": True,
            }),
        ],
        config=shared,
        settings={"skipped_version": "0.1.0", "merge_tool": "legacy", "check_updates": False},
    )
    run(
        "settings-tabs",
        p,
        [
            {
                "press": "settings",
                "dialogs": [
                    {"title": title, "interactions": [{"event": "repoSettings"}], "cancel": True},
                    {"title": "仓库设置", "cancel": True},
                ],
            },
            act("settings", tab(1, "files")),
            act("settings", tab(4, "services")),
            act(
                "settings",
                {
                    "title": title,
                    "interactions": [
                        {"set": {"section": 4, "fetch": "11", "theme": 2}, "event": "section"},
                        {"event": "networkSettings"},
                    ],
                    "cancel": True,
                },
                panel("网络设置", mode=2),
                {
                    "title": title,
                    "interactions": [
                        {"expect": {"fetch": "11", "theme": 2, "section": 4}},
                        {"event": "columnSettings"},
                    ],
                    "cancel": True,
                },
                {"title": "历史记录列宽", "cancel": True},
                {
                    "title": title,
                    "interactions": [
                        {"expect": {"fetch": "11", "theme": 2, "section": 4}},
                        {"set": {"section": 1}, "event": "section"},
                        {"set": {"fileSort": 2, "fileFilter": 6, "bookmarkSort": 1,
                                 "resetSkip": True, "sidebar": False, "double": 1}},
                        {"set": {"section": 2}, "event": "section"},
                        {"set": {"diffChoice": 1, "diffMode": 1, "ghUpdates": False, "wrap": True},
                         "event": "diffChoice"},
                    ],
                },
            ),
            act("settings:diff", dict(panel(title, diffChoice=5, theme=1), cancel=True)),
        ],
        config=shared,
    )
    saved = json.loads((root / ("config-" + shared) / "settings.json").read_text())
    assert saved["auto_fetch_minutes"] == 11 and saved["theme"] == "dark"
    assert saved["diff_tool"] == "vscode" and saved["merge_tool"] == "legacy"
    assert saved["side_by_side"] and saved["wrap_diff"] and not saved["use_gh_updates"]
    assert not saved["skipped_version"] and not saved["check_updates"]
    assert saved["bookmark_sort"] == 1 and saved["splits"]["hide-sidebar"] == 1
    assert saved["file_double_click"] == "open"
    assert saved["network"]["mode"].lower() == "direct"
    other = init("settings-other")
    run(
        "settings-reopen",
        p,
        [
            act("settings", {
                "title": title,
                "interactions": [
                    {"expect": {"fileFilter": 6, "fileSort": 2, "theme": 2, "sidebar": False}},
                    {"set": {"section": 2}, "event": "section",
                     "expect": {"diffChoice": 1, "diffMode": 1, "wrap": True, "merge": "legacy"}},
                ],
                "capture": "diff-dark",
                "cancel": True,
            }),
            "open_path:" + str(other),
            act("settings", {
                "title": title,
                "interactions": [{"expect": {"fileFilter": 0, "fileSort": 0, "diffMode": 1}}],
                "cancel": True,
            }),
            "open_path:" + str(p),
            act("settings", {
                "title": title,
                "interactions": [{"expect": {"fileFilter": 6, "fileSort": 2, "diffMode": 1}}],
                "cancel": True,
            }),
        ],
        config=shared,
    )


def diff_recorder(name):
    # Include characters that would break an unquoted shell command.
    tool = root / ("外部 比较 ' & $ " + name)
    tool.write_text(
        "#!/bin/sh\nset -eu\n"
        'test "$#" -eq 2\n'
        '{ printf "<"; cat "$1"; printf "|"; cat "$2"; printf ">"; } >> "$GITAA_COMPARE_LOG"\n'
    )
    tool.chmod(0o700)
    return tool


@test
def configured_external_diff():
    p = init("external-diff")
    tool = diff_recorder("Git")
    logfile = root / "git-diffs"
    original = (p / "README.md").read_text()
    (p / "README.md").write_text("second\n")
    commit(p, "second")
    (p / "README.md").write_text("index\n")
    git(p, "add", "README.md")
    (p / "README.md").write_text("work\n")
    before = git(p, "status", "--porcelain")
    run(
        "external-diff",
        p,
        [
            act("settings:diff", {
                "title": "Gitaa 设置",
                "interactions": [
                    {"set": {"diffChoice": 6}, "event": "diffChoice"},
                    {"event": "pickDiffTool", "expect": {"diff": str(tool)}},
                ],
                "capture": "custom-diff",
            }, {"title": "选择差异工具", "path": str(tool)}),
            "status",
            select("pending", 0),
            "externalDiff",
            select("staged", 0),
            "externalDiff",
            "history",
            select("log", 1),
            select("revisionFiles", 0),
            "externalDiff",
            select("log", 2),
            select("revisionFiles", 0),
            "externalDiff",
        ],
        extra_env={"GITAA_COMPARE_LOG": str(logfile)},
    )
    assert logfile.read_text() == f"<index\n|work\n><second\n|index\n><{original}|second\n><|{original}>"
    assert git(p, "status", "--porcelain") == before
    assert (p / "README.md").read_text() == "work\n" and git(p, "show", ":README.md") == "index"
    tool.write_text("#!/bin/sh\nexit 7\n")
    run(
        "failed-diff",
        p,
        ["status", select("pending", 0), act("externalDiff", error="检查外部差异工具")],
        config="external-diff",
    )
    tool.unlink()
    run(
        "missing-diff",
        p,
        ["status", select("pending", 0), act("externalDiff", error="找不到外部差异工具")],
        config="external-diff",
    )


@test
def legacy_named_and_untracked_diff():
    p = init("named-diff")
    tool = diff_recorder("named")
    logfile = root / "named-diffs"
    git(p, "config", "difftool.example.cmd", '"$GITAA_TEST_VIEWER" "$LOCAL" "$REMOTE"')
    (p / "new & $file").write_text("untracked\n")
    run(
        "named-diff",
        p,
        [
            act("settings", {
                "title": "Gitaa 设置",
                "interactions": [{"expect": {"diffChoice": 6, "diff": "example"}}],
            }),
            "status",
            select("pending", 0),
            "externalDiff",
            act("settings:diff", panel("设置", diffChoice=0)),
        ],
        settings={"diff_tool": "example"},
        extra_env={"GITAA_COMPARE_LOG": str(logfile), "GITAA_TEST_VIEWER": str(tool)},
    )
    assert logfile.read_text() == "<|untracked\n>"
    saved = json.loads((root / "config-named-diff" / "settings.json").read_text())
    assert saved["diff_tool"] == ""
    assert not git(p, "diff", "--cached", "--name-only")


@test
def mercurial_external_diff():
    if not env.get("GITAA_TEST_HG"):
        raise Skip("需要 Mercurial")
    p = root / "hg-diff"
    tool = diff_recorder("Hg")
    logfile = root / "hg-diffs"
    hg = env["GITAA_TEST_HG"]
    subprocess.run([hg, "init", p], env=env, check=True)
    (p / "中文 空格.md").write_text("before\n")
    subprocess.run([hg, "commit", "-A", "-m", "initial"], cwd=p, env=env, check=True)
    (p / "中文 空格.md").write_text("after\n")
    subprocess.run([hg, "commit", "-m", "changed"], cwd=p, env=env, check=True)
    (p / "中文 空格.md").write_text("work\n")
    run(
        "hg-diff",
        p,
        [
            "status", select("pending", 0), "externalDiff",
            "history", select("log", 1), select("revisionFiles", 0), "externalDiff",
        ],
        settings={"diff_tool": str(tool)},
        extra_env={"GITAA_COMPARE_LOG": str(logfile)},
    )
    assert logfile.read_text() == "<after\n|work\n><before\n|after\n>"


@test
def repository_settings_and_custom_action():
    p = init("settings")
    template = root / "template.txt"
    template.write_text("模板内容\n\n")
    r = run(
        "settings",
        p,
        [
            act(
                "repoSettings",
                dict(
                    panel(
                        "仓库设置",
                        user="改名",
                        mail="test2@example.invalid",
                        template=str(template),
                        push=1,
                    ),
                    capture="repository-settings",
                ),
            ),
            "status",
            "template",
            show("template"),
            act("settings", dict(panel("设置", theme=2, lines="5", tree=True), capture="settings")),
            act(
                "custom",
                panel(
                    "自定义操作",
                    name="检查分支",
                    bin="/usr/bin/git",
                    args="rev-parse\n--verify\n$BRANCH",
                ),
            ),
            act("run:0", {"title": "执行 检查分支"}, {"title": "检查分支"}),
            show("custom"),
        ],
    )
    assert git(p, "config", "--local", "user.name") == "改名"
    assert git(p, "config", "--local", "push.default") == "current"
    assert r["template"]["draft"].strip() == "模板内容" and r["custom"]["theme"] == "dark"


@test
def hundred_thousand_commits():
    large = env.get("GITAA_TEST_LARGE")
    if not large:
        raise Skip("设置 GITAA_TEST_LARGE，以测试含十万次提交的独立仓库")
    p = Path(large)
    assert int(git(p, "rev-list", "--count", "HEAD")) >= 100000
    oid = git(p, "rev-parse", "HEAD~98500")
    r = run(
        "large",
        p,
        [
            show("page"),
            "more",
            "more",
            show("paged"),
            "refresh",
            show("refreshed"),
            act("jump", {"title": "跳转", "values": [oid]}),
            shot("located"),
            {"resize": [925, 595]},
            {"split": "sidebar", "at": 420},
            "refresh",
            shot("compact"),
            {"resize": [1368, 856]},
            show("expanded"),
            "previousPage",
            show("previous"),
            "latest",
            show("latest"),
        ],
    )
    assert r["page"]["rows"] == 500 and r["page"]["more"]
    assert r["paged"]["rows"] == 1500 and r["refreshed"]["rows"] == 1500
    assert r["located"]["detail"] == oid and r["located"]["offset"] == 98250

    def separated(frame, keys):
        controls = [frame["frames"][key] for key in keys]
        assert all(
            controls[i][0] + controls[i][2] <= controls[i + 1][0] + 1 for i in range(len(controls) - 1)
        ), controls

    item = r["compact"]
    assert item["scrollY"] <= item["row"] * 29 < item["scrollY"] + item["frames"]["log"][3]
    expanded = r["expanded"]
    assert expanded["detail"] == oid
    assert expanded["scrollY"] <= expanded["row"] * 33 < expanded["scrollY"] + expanded["frames"]["log"][3]
    separated(
        r["compact"], ["branchFilter", "withRemote", "order", "latest", "previousPage", "more", "jump"]
    )
    assert r["previous"]["offset"] == 97750
    assert r["latest"]["offset"] == 0 and r["latest"]["first"] == git(p, "rev-parse", "HEAD")


@test
def context_and_directory_selection():
    p = init("context")
    first = git(p, "rev-parse", "HEAD")
    (p / "second.md").write_text("second")
    commit(p, "第二次提交")
    middle = git(p, "rev-parse", "HEAD")
    (p / "third.md").write_text("third")
    commit(p, "第三次提交")
    git(p, "branch", "other", first)
    r = run(
        "log-menu",
        p,
        [
            select("log", 1),
            {"menu": "log", "includes": ["log.branch", "log.checkout"]},
            act("log.branch", panel("创建分支", name="from-selected", switch=False)),
            act("log.checkout", panel("检出")),
            show("detached"),
            "search",
            {"fields": {"findQuery": "第二次"}, "cmd": "findQuery"},
            {"menu": "log", "includes": ["showInLog"]},
            "showInLog",
            show("all"),
        ],
    )
    assert git(p, "rev-parse", "from-selected") == middle == git(p, "rev-parse", "HEAD")
    assert f"HEAD @ {middle[:7]}" in r["detached"]["menuBar"]["tip"]
    assert r["all"]["rows"] == 3 and r["all"]["detail"] == middle and r["all"]["page"] == "History"
    (p / "docs").mkdir()
    for f in ["docs/file1.md", "docs/file2.md", "top.txt"]:
        (p / f).write_text("test")
    r = run(
        "tree",
        p,
        [
            "status",
            select("pending", 0),
            show("folder"),
            select("pending"),
            act("discard", error="请选择要丢弃"),
            show("clear"),
            select("pending", 0),
            "stage",
            show("staged"),
            {"fields": {"filter": "not-found"}, "cmd": "filter"},
            show("hidden"),
            act("stageAll", error="请先从相应列表"),
        ],
        {"tree": True},
    )
    assert r["folder"]["selected"] == ["docs/file1.md", "docs/file2.md"]
    assert r["clear"]["file"] is None and r["hidden"]["file"] is None
    assert git(p, "diff", "--cached", "--name-only").splitlines() == ["docs/file1.md", "docs/file2.md"]
    assert r["staged"]["pending"] == 1


@test
def signing_template_author():
    p = init("signed")
    key = root / "test_signing_key"
    subprocess.run(
        ["/usr/bin/ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", key], env=env, check=True
    )
    allowed = root / "signers"
    allowed.write_text("test@example.invalid " + key.with_suffix(".pub").read_text())
    template = root / "commit.template"
    template.write_text("# remove this comment\n\nDescribe here\n")
    (p / "sign.txt").write_text("signed content")
    r = run(
        "signed",
        p,
        [
            act(
                "repoSettings",
                panel(
                    "仓库设置",
                    template=str(template),
                    signDefault=True,
                    signkey=str(key),
                    format=1,
                    allowedSigners=str(allowed),
                ),
            ),
            "status",
            show("template"),
            act(
                "repoSettings",
                {
                    "title": "仓库设置",
                    "interactions": [{"expect": {"allowedSigners": str(allowed)}}],
                    "cancel": True,
                },
            ),
            "stageAll",
            act("author", {"title": "本次提交作者", "values": ["作者别名 <author@example.invalid>"]}),
            {"fields": {"draft": "Signed change\n\n# remove this comment"}, "cmd": "commit"},
            show("committed"),
        ],
    )
    assert r["template"]["draft"] == r["committed"]["draft"] == template.read_text()
    assert git(p, "config", "--local", "gpg.ssh.allowedSignersFile") == str(allowed)
    assert git(p, "log", "-1", "--format=%G?") == "G"
    assert git(p, "log", "-1", "--format=%B") == "Signed change"
    assert git(p, "log", "-1", "--format=%an %ae") == "作者别名 author@example.invalid"


@test
def blame_and_image_revisions():
    p = init("annotate")
    original = git(p, "rev-parse", "HEAD")
    (p / "README.md").write_text("# Gitaa\n第二行\nbeta\ngamma\n")
    commit(p, "changed author line")
    second = git(p, "rev-parse", "HEAD")
    r = run(
        "annotate",
        p,
        ["blame", shot("blame"), select("annotation", 0), "annotationShow", show("original")],
    )
    assert r["blame"]["annotated"][0][0] == original and r["blame"]["annotated"][1] == [
        second,
        "第二行",
    ]
    assert r["original"]["detail"] == original
    icons = root / "icons"
    icons.mkdir()
    subprocess.run(["/usr/bin/swift", "scripts/icon.swift", str(icons)], check=True, env=env)
    import hashlib

    icon = icons / "icon_128x128.png"
    profile = run(
        "profile", p, [act("portrait", {"title": "选择本机作者头像", "path": str(icon)}), shot("photo")]
    )
    local = root / "config-profile" / "Avatars" / hashlib.sha256(b"test@example.invalid").hexdigest()
    assert local.read_bytes() == icon.read_bytes() and profile["photo"]["portraits"] == 1
    profile = run(
        "profile-after",
        p,
        [show("restored"), act("portrait", {"title": "本机作者头像", "answer": 1}), show("cleared")],
        config="profile",
    )
    assert (
        profile["restored"]["portraits"] == 1
        and profile["cleared"]["portraits"] == 0
        and not local.exists()
    )
    target = p / "版本.png"
    old, index, work = [(icons / f"icon_{n}x{n}.png").read_bytes() for n in (32, 128, 256)]
    target.write_bytes(old)
    commit(p, "加入图标")
    target.write_bytes(index)
    git(p, "add", "--", target.name)
    target.write_bytes(work)
    r = run(
        "image",
        p,
        [
            "status",
            shot("work"),
            select("staged", 0),
            shot("index"),
            {"fields": {"imageMode": 1}, "cmd": "imageMode"},
            shot("alpha"),
            "history",
            shot("revision"),
        ],
    )
    assert r["work"]["imageBytes"] == [len(index), len(work)] and r["index"]["imageBytes"] == [
        len(old),
        len(index),
    ]
    assert r["revision"]["imageBytes"] == [None, len(old)] and "imageMode" in r["revision"]["frames"]


@test
def local_repository_views():
    p = init("view-sample")
    remote = root / "view-origin.git"
    git(root, "init", "--bare", "-q", "-b", "main", remote)
    git(p, "remote", "add", "origin", remote)
    git(p, "push", "-qu", "origin", "main")
    original = git(p, "rev-parse", "HEAD")
    readme = p / "README.md"
    readme.write_text("second\n")
    commit(p, "更新说明")
    head = git(p, "rev-parse", "HEAD")
    h = run(
        "view-history",
        p,
        [
            shot("history"),
            act("push", {"title": "推送", "cancel": True, "capture": "push", "fields": {"tags": True}}),
            "theme:dark",
            shot("dark"),
        ],
    )
    assert h["history"]["detail"] == head and h["dark"]["theme"] == "dark"
    assert git(remote, "rev-parse", "HEAD") == original

    readme.write_text("third\n")
    git(p, "add", "README.md")
    s = run("view-staged", p, ["status", select("staged", 0), shot("staged")])
    assert s["staged"]["source"] == "Index" and s["staged"]["file"] == "README.md"
    git(p, "restore", "--staged", "README.md")
    w = run("view-uncommitted", p, [select("log", 0), shot("work")])
    assert w["work"]["work"] and w["work"]["file"] is None and w["work"]["pending"] == 1

    # Exercise SSH-style source recognition with all Git traffic confined to a local repository.
    address = "git@example.invalid:team/view-sample.git"
    offline = root / "view-url.conf"
    git(root, "config", "-f", offline, "url." + remote.as_uri() + ".insteadOf", address)
    local = run(
        "view-browser",
        None,
        [
            shot("local"),
            "clone",
            {"fields": {"url": address, "dir": str(root / "copy")}, "cmd": "cloneSource"},
            shot("clone"),
        ],
        global_config=offline,
    )
    assert local["local"]["page"] == "Local"
    assert local["clone"]["verifiedSource"] == [address, "这是一个 Git 仓库"]
    assert local["clone"]["repoName"] == "view-sample"


@test
def stash_including_untracked_preview():
    p = init("stash-preview")
    (p / "README.md").write_text("tracked\n")
    (p / "未跟踪.txt").write_text("saved in a separate tree\n")
    git(p, "stash", "push", "--include-untracked", "-m", "包含未跟踪文件")
    oid = git(p, "rev-parse", "stash")
    r = run(
        "preview-stash",
        p,
        [
            {"expand": "贮藏"},
            {"nav": "stash@{0}"},
            show("stash"),
            {"file": "未跟踪.txt"},
            shot("file"),
            {"nav": "stash@{0}", "context": True},
            {"menu": "nav", "includes": ["nav.pop", "nav.delete"], "excludes": ["nav.merge"]},
            act("nav.pop", {"title": "弹出贮藏"}),
            show("restored"),
        ],
    )
    assert r["stash"]["detail"] == oid and r["stash"]["paths"] == ["README.md", "未跟踪.txt"]
    assert r["file"]["diff"] == 1 and r["file"]["file"] == "未跟踪.txt"
    assert git(p, "stash", "list") == "" and (p / "未跟踪.txt").read_text().startswith("saved")
    assert r["restored"]["detail"] == git(p, "rev-parse", "HEAD")


@test
def duplicate_tabs_and_filtered_bookmark():
    for name in ("left", "right"):
        (root / name).mkdir()
    p = init("left/shared")
    q = init("right/shared")
    git(p, "tag", "v9.0")
    git(p, "tag", "v10.1")
    r = run(
        "duplicate",
        p,
        [
            "open_path:" + str(q),
            shot("two"),
            "tabLeft:1",
            show("moved"),
            "home",
            {"fields": {"homeSearch": "right/"}, "cmd": "homeSearch"},
            select("bookmarks", 0),
            {
                "menu": "bookmarks",
                "includes": ["bookmarkOpen", "bookmarkInfo", "bookmarkWeb", "bookmarkRemove"],
            },
            act("bookmarkInfo", {"title": "仓库信息"}),
            show("info"),
            act("bookmarkEdit", {"title": "编辑书签", "values": ["Studio", "工作/应用"]}),
            show("edited"),
            act("groupEdit", panel("管理分组", group=0, name="团队")),
            show("group"),
            "tab:1",
            {"expand": "标签"},
            "refresh",
            show("sorted"),
            act("tabName:1", {"title": "重命名仓库标签", "values": ["Library"]}),
            "home",
            {"fields": {"homeSearch": "Studio"}, "cmd": "homeSearch"},
            select("bookmarks", 0),
            act("bookmarkRemove", {"title": "移除书签"}),
            show("removed"),
        ],
    )
    assert r["info"]["page"] == "Local" and r["info"]["allBookmarks"][1]["vcs"] == "Git"
    assert r["two"]["tabs"] == 2 and r["moved"]["tabPaths"] == [str(q), str(p)]
    assert r["edited"]["filtered"] == [1] and r["edited"]["groups"] == ["工作", "工作/应用"]
    assert r["group"]["groups"] == ["团队", "团队/应用"]
    assert (
        r["group"]["allBookmarks"][1]["group"] == "团队/应用"
        and r["group"]["allBookmarks"][0]["label"] == "shared"
    )
    tags = r["sorted"]["nav"]
    assert tags.index("v10.1") < tags.index("v9.0")
    remaining = r["removed"]["allBookmarks"]
    assert len(remaining) == 1 and remaining[0]["root"] == str(p) and remaining[0]["label"] == "Library"
    assert (p / "README.md").is_file() and (q / "README.md").is_file()


@test
def compact_window():
    p = init("small")
    (p / "file").write_text("new file")
    git(p, "add", "file")
    r = run(
        "compact",
        p,
        [
            {"resize": [925, 595]},
            "refresh",
            shot("history"),
            "status",
            shot("status"),
            {"split": "sidebar", "at": 400},
            "refresh",
            shot("narrow"),
            {"split": "diff", "at": 100},
            "refresh",
            shot("narrow-list"),
            act("settings", {"title": "Gitaa 设置", "capture": "settings", "cancel": True}),
            act("tools", {"title": "外部工具", "capture": "tools", "cancel": True}),
            "theme:dark",
            shot("dark"),
        ],
    )
    assert r["status"]["size"] == [925, 595]
    assert (
        r["narrow-list"]["frames"]["staged"][2] >= 290 and r["narrow-list"]["frames"]["diff"][2] >= 263
    )


@test
def complete_tree_and_arbitrary_compare():
    p = init("tree")
    first = (p / "README.md").read_bytes()
    (p / "第一份.txt").write_text("文件内容\n")
    commit(p, "a")
    (p / "第二份.txt").write_text("另一份内容\n")
    commit(p, "b")
    export = root / "full-readme"
    (p / "第三份.txt").write_text("未跟踪\n")
    r = run(
        "whole-tree",
        p,
        [
            show("changed"),
            "viewTree",
            {"file": "README.md"},
            shot("whole"),
            act("exportFile", {"title": "导出文件", "path": str(export)}),
            "changesOnly",
            show("changedAgain"),
            act("compareTo", panel("比较提交", base="HEAD~2")),
            shot("compare"),
            act("jump", {"title": "跳转到提交", "values": ["HEAD~1"]}),
            show("jump"),
            "status",
            {"fields": {"filesFilter": 6}, "cmd": "statusFilter"},
            {"file": "README.md", "list": "pending"},
            shot("allFiles"),
            "stageAll",
            show("staged"),
        ],
    )
    assert r["changed"]["paths"] == r["changedAgain"]["paths"] == ["第二份.txt"]
    assert (
        set(r["whole"]["paths"]) == {"README.md", "第一份.txt", "第二份.txt"}
        and export.read_bytes() == first
    )
    assert set(r["compare"]["paths"]) == {"第一份.txt", "第二份.txt"} and r["compare"]["diff"] == 1
    assert r["jump"]["paths"] == ["第一份.txt"]
    assert r["allFiles"]["file"] == "README.md" and r["allFiles"]["diff"] == 0
    assert r["staged"]["staged"] == 1 and r["staged"]["pending"] == 0
    assert git(p, "-c", "core.quotepath=false", "diff", "--cached", "--name-only") == "第三份.txt"


@test
def native_menus_shortcuts_and_bare():
    p = init("native")
    (p / "未跟踪").write_text("test")
    head = git(p, "rev-parse", "HEAD")
    remote = root / "clean.git"
    git(root, "clone", "-q", "--bare", str(p), str(remote))
    empty = root / "empty.git"
    git(root, "init", "--bare", "-q", "-b", "main", str(empty))
    r = run(
        "native",
        None,
        [
            {
                "menuEnabled": {
                    "home": True,
                    "status": False,
                    "stage": False,
                    "copyId": False,
                    "accounts": True,
                }
            },
            "open_path:" + str(p),
            {
                "menuEnabled": {
                    "status": True,
                    "copyId": True,
                    "stage": False,
                    "hg": False,
                    "flow": True,
                }
            },
            {"copyFrom": "log", "expected": head},
            "search",
            {"editing": "findQuery"},
            "status",
            {
                "menuEnabled": {
                    "stage": True,
                    "ignore": True,
                    "unstage": False,
                    "compareTo": False,
                    "resolve": False,
                }
            },
            {"copyFrom": "pending", "expected": "未跟踪"},
            "stage",
            {"menuEnabled": {"stage": False, "unstage": True, "ignore": False}},
            "open_path:" + str(remote),
            shot("bare"),
            {
                "menuEnabled": {
                    "branch": True,
                    "worktree": True,
                    "tag": True,
                    "status": False,
                    "pull": False,
                    "commit": False,
                    "flow": False,
                    "merge": False,
                    "fetch": True,
                }
            },
            act("branch", panel("创建分支", name="bare-branch")),
            "open_path:" + str(empty),
            show("empty"),
            {"menuEnabled": {"status": False, "commit": False, "history": True}},
        ],
    )
    assert r["bare"]["detail"] == head and "文件状态" not in r["bare"]["nav"]
    assert "裸仓库" in r["bare"]["menuBar"]["tip"]
    assert "showWindow:status" not in r["bare"]["menuBar"]["actions"]
    assert r["empty"]["page"] == "History" and r["empty"]["rows"] == 0
    assert git(remote, "rev-parse", "bare-branch") == head


@test
def tracking_remote_after_commit():
    p = init("tracking")
    origin = root / "default.git"
    upstream = root / "other.git"
    for name, remote in [("origin", origin), ("upstream", upstream)]:
        git(root, "init", "--bare", "-q", "-b", "main", str(remote))
        git(p, "remote", "add", name, str(remote))
        git(p, "push", "-q", name, "main")
    baseline = git(p, "rev-parse", "HEAD")
    git(p, "push", "-qu", "upstream", "main:review/docs")
    git(p, "config", "push.default", "matching")
    git(p, "config", "remote.pushDefault", "origin")
    (p / "README.md").write_text("track\n")
    r = run(
        "tracking",
        p,
        [
            "status",
            "stageAll",
            {"fields": {"draft": "track", "commitPush": True}, "cmd": "commit"},
            show("done"),
            act("repoSettings", panel("仓库设置", autocrlf=1)),
            show("config"),
        ],
    )
    assert not r["done"]["draft"]
    assert git(p, "rev-parse", "HEAD") == git(upstream, "rev-parse", "review/docs")
    assert git(upstream, "rev-parse", "main") == git(origin, "rev-parse", "main") == baseline
    assert git(p, "config", "--local", "core.autocrlf") == "input"


@test
def fetch_preserves_deep_selection():
    p = init("deep")

    def bulk(dest, start, count):
        data = ""
        for i in range(start, start + count):
            msg = f"change {i:05d}"
            data += f"commit refs/heads/main\ncommitter Gitaa Test <test@example.invalid> {1700000000 + i} +0000\ndata {len(msg)}\n{msg}\n"
            if i == start:
                data += "from refs/heads/main^0\n"
            data += "\n"
        subprocess.run(
            ["git", "fast-import", "--quiet"], input=data, text=True, cwd=dest, env=env, check=True
        )

    bulk(p, 0, 1100)
    remote = root / "deep.git"
    git(root, "clone", "--bare", "-q", str(p), str(remote))
    git(p, "remote", "add", "up", str(remote))
    git(p, "fetch", "-q", "up")
    bulk(remote, 1100, 640)
    anchor = git(p, "rev-parse", "HEAD~848")
    r = run(
        "deep",
        p,
        ["more", select("log", 848), show("before"), act("fetch", panel("抓取")), shot("after")],
        config="deep",
    )
    a, b = r["before"], r["after"]
    assert a["detail"] == anchor == b["detail"] and b["offset"] + b["row"] == 1488
    assert abs((a["scrollY"] - 33 * a["row"]) - (b["scrollY"] - 33 * b["row"])) <= 2
    r = run(
        "deep-restart",
        None,
        [show("restored"), "status", {"press": "cancelCommit"}, show("returned")],
        config="deep",
    )
    assert r["restored"]["detail"] == anchor
    assert abs(b["scrollY"] - r["restored"]["scrollY"]) <= 2
    back = r["returned"]
    assert back["detail"] == anchor
    assert back["scrollY"] <= 33 * back["row"] < back["scrollY"] + back["frames"]["log"][3]


@test
def combined_partial_and_fluid_staging():
    p = init("combined")
    (p / "README.md").write_text("staged\n")
    git(p, "add", "README.md")
    (p / "README.md").write_text("staged\npending\n")
    r = run(
        "combined",
        p,
        [
            "status",
            {"fields": {"tree": 2}, "cmd": "tree"},
            shot("mixed"),
            select("combined", 0),
            {"menu": "combined", "includes": ["stage", "stashSelected"], "excludes": ["unstage"]},
            show("work"),
            select("combined", 1),
            {"menu": "combined", "includes": ["unstage"], "excludes": ["stage"]},
            show("index"),
            "mouse.combined",
            show("cleared"),
            "mouse.combined",
            show("added"),
            {"fields": {"tree": 4}, "cmd": "tree"},
            shot("fluid"),
            {"fields": {"draft": "combined"}, "cmd": "commit"},
            show("done"),
        ],
    )
    assert r["work"]["source"] == "Work" and r["work"]["diff"] == 1
    assert r["index"]["source"] == "Index" and r["index"]["diff"] == 5
    assert r["cleared"]["staged"] == 0 and r["cleared"]["pending"] == 1
    assert r["added"]["staged"] == 1 and r["added"]["pending"] == 0
    assert "combined" in r["mixed"]["frames"] and "split-fluid" in r["fluid"]["frames"]
    assert git(p, "show", "HEAD:README.md") == "staged\npending"


@test
def fluid_staging_preserves_dragged_divider():
    p = init("fluid-tree")
    file = p / "src" / "features" / "editor" / "model" / "entry.txt"
    file.parent.mkdir(parents=True)
    file.write_text("staged content\n")
    git(p, "add", file)
    r = run(
        "fluid-tree",
        p,
        [
            select("log", 0),
            shot("initial"),
            {"split": "fluid", "at": 205},
            show("dragged"),
            select("staged", 4),
            "refresh",
            {"wait": 10},
            shot("refreshed"),
            "status",
            {"split": "fluid", "at": 315},
            show("statusDrag"),
            {"write": "changed.txt"},
            {"wait": 14},
            show("watched"),
            "refresh",
            show("statusRefresh"),
            "unstageAll",
            show("empty"),
            "stageAll",
            shot("restaged"),
            {"resize": [1183, 790]},
            "refresh",
            show("short"),
            {"fields": {"tree": 4}, "cmd": "tree"},
            show("flat"),
            {"fields": {"tree": 1}, "cmd": "tree"},
            {"split": "stage", "at": 265},
            show("manual"),
            "refresh",
            show("manualRefresh"),
        ],
        settings={"tree": True, "staging_mode": 2},
    )

    def height(name):
        return r[name]["frames"]["staged"][3]

    assert r["initial"]["work"] and r["initial"]["staged"] == 1
    assert height("dragged") > height("initial") >= 5 * 30
    assert r["refreshed"]["selected"] == [str(file.relative_to(p))]
    assert abs(height("refreshed") - height("dragged")) <= 1
    assert r["watched"]["pending"] == 1
    assert r["watched"]["selected"] == r["refreshed"]["selected"]
    assert abs(height("watched") - height("statusDrag")) <= 1
    assert abs(height("statusRefresh") - height("statusDrag")) <= 1
    assert r["empty"]["staged"] == 0 and height("empty") < height("statusDrag")
    assert r["restaged"]["staged"] == 2 and height("restaged") >= 6 * 30
    assert height("short") >= 6 * 30
    assert 2 * 30 <= height("flat") < height("restaged")
    assert abs(height("manualRefresh") - height("manual")) <= 1
    assert git(p, "show", ":src/features/editor/model/entry.txt") == "staged content"


@test
def drag_stage_and_unstage():
    p = init("drag")
    sub = p / "文档"
    sub.mkdir()
    for name in ["一.md", "二.md"]:
        (sub / name).write_text(name)
    (p / "README.md").write_text("edit")
    r = run(
        "drag",
        p,
        [
            "status",
            {"drag": "pending", "rows": [0, 1], "to": "staged"},
            show("added"),
            {"fields": {"tree": 1}, "cmd": "tree"},
            {"drag": "staged", "rows": [0], "to": "pending"},
            show("undone"),
            {"drag": "pending", "rows": [0], "to": "staged"},
            show("folder"),
        ],
    )
    assert r["added"]["staged"] == 2 and r["added"]["pending"] == 1
    assert r["undone"]["staged"] == 0 and r["undone"]["pending"] == 3
    assert r["folder"]["staged"] == 1 and git(p, "diff", "--cached", "--name-only") == "README.md"


@test
def historical_file_export_and_restore():
    p = init("selection")
    (p / "一.txt").write_text("old1\n")
    (p / "二.txt").write_text("old2\n")
    commit(p, "add two")
    (p / "一.txt").unlink()
    (p / "二.txt").write_text("new\n")
    commit(p, "remove")
    (p / "二.txt").write_text("index\n")
    git(p, "add", "-A")
    (p / "二.txt").write_text("work\n")
    path = root / "deleted.txt"
    r = run(
        "restore",
        p,
        [
            {"file": "一.txt"},
            {
                "menu": "revisionFiles",
                "includes": ["openVersion", "exportFile", "quick"],
                "excludes": ["openFile"],
            },
            act("exportFile", {"title": "导出文件", "path": str(path)}),
            select("log", 2),
            select("revisionFiles", 0, 1),
            act("fileRestore", {"title": "将文件还原", "answer": 1}),
            show("cancel"),
            act("fileRestore", {"title": "将文件还原", "answer": 0}),
            show("restored"),
        ],
    )
    assert path.read_text() == "old1\n"
    assert r["cancel"]["files"] == 1 and r["restored"]["files"] == 2
    assert (p / "一.txt").read_text() == "old1\n" and (p / "二.txt").read_text() == "old2\n"
    assert git(p, "show", ":二.txt") == "index" and git(p, "show", "HEAD:二.txt") == "new"


@test
def create_branch_and_bare_options():
    p = root / "新建仓库"
    b = root / "鲜仓库.git"
    existing = root / "existing"
    existing.mkdir()
    (existing / "README.md").write_text("do not touch\n")
    r = run(
        "create-options",
        None,
        [
            {"enabled": {"bookmarkWeb": False, "bookmarkTerminal": False}},
            "create",
            {
                "fields": {
                    "dir": str(p),
                    "initialBranch": "project/start",
                    "readme": True,
                    "gitignore": True,
                }
            },
            shot("create"),
            "submitForm",
            show("made"),
            "home",
            select("bookmarks", 0),
            {"enabled": {"bookmarkWeb": True, "bookmarkTerminal": True}},
            shot("selected"),
            "create",
            {
                "fields": {"dir": str(b), "initialBranch": "trunk", "bareInit": True},
                "cmd": "submitForm",
            },
            show("bare"),
            "create",
            {"fields": {"dir": str(existing), "readme": True}},
            act("submitForm", {"title": "在现有目录中创建仓库"}, error="不会覆盖现有文件"),
        ],
    )
    assert (p / "README.md").read_text() == "# 新建仓库\n" and r["made"]["pending"] == 2
    assert (
        git(p, "symbolic-ref", "--short", "HEAD") == "project/start"
        and git(p, "check-ignore", ".DS_Store") == ".DS_Store"
    )
    assert (
        git(b, "rev-parse", "--is-bare-repository") == "true"
        and git(b, "symbolic-ref", "--short", "HEAD") == "trunk"
    )
    assert r["bare"]["page"] == "History" and (existing / "README.md").read_text() == "do not touch\n"
    assert not (existing / ".git").exists()


@test
def parent_links_and_tags():
    p = init("parents")
    git(p, "switch", "-qc", "topic")
    (p / "abc").write_text("branch")
    commit(p, "on branch")
    git(p, "switch", "-q", "main")
    git(p, "merge", "--no-ff", "-qm", "merge", "topic")
    git(p, "tag", "v1")
    git(p, "tag", "v2")
    parent = git(p, "rev-parse", "HEAD^2")
    r = run("parents", p, [shot("tags"), {"parent": parent[:10]}, shot("jumped")])
    assert r["jumped"]["detail"] == parent


@test
def ambiguous_reference_filter_and_search_focus():
    p = init("ambiguous")
    base = git(p, "rev-parse", "HEAD")
    git(p, "tag", "release")
    (p / "README.md").write_text("new\n")
    commit(p, "second")
    git(p, "branch", "release")
    head = git(p, "rev-parse", "HEAD")
    r = run(
        "ambiguous",
        p,
        [
            {"fields": {"branchFilter": 3}, "cmd": "branchFilter"},
            show("branch"),
            {"fields": {"branchFilter": 4}, "cmd": "branchFilter"},
            show("tag"),
            "search",
            {"editing": "findQuery"},
        ],
    )
    assert r["branch"]["detail"] == head and r["tag"]["detail"] == base


@test
def publish_one_tag_and_remove_only_remote():
    p = init("publish")
    remote = root / "tags.git"
    git(root, "init", "--bare", "-q", str(remote))
    git(p, "remote", "add", "origin", str(remote))
    git(p, "tag", "v0")
    choose = {"nav": "v3", "context": True}
    r = run(
        "tag-publish",
        p,
        [
            act("tag", panel("创建标签", name="v3", publish=1)),
            {"expand": "标签"},
            choose,
            {"menu": "nav", "includes": ["nav.publish", "nav.removeRemoteTag"]},
            act(
                "nav.removeRemoteTag",
                panel("删除远程标签"),
                {"title": "删除服务器上的标签", "answer": 1},
            ),
            show("cancel"),
        ],
    )
    assert "v3" in r["cancel"]["nav"]
    assert git(remote, "tag", "--list") == "v3"
    assert git(remote, "rev-parse", "refs/tags/v3") == git(p, "rev-parse", "HEAD")
    run(
        "tag-delete",
        p,
        [
            {"expand": "标签"},
            choose,
            act(
                "nav.removeRemoteTag",
                panel("删除远程标签"),
                {"title": "删除服务器上的标签", "answer": 0},
            ),
            {"nav": "main", "context": True},
            act("nav.publish", panel("推送此分支", branch="release/test", track=True)),
        ],
    )
    assert git(p, "tag", "--list") == "v0\nv3" and git(remote, "tag", "--list") == ""
    assert git(p, "rev-parse", "--abbrev-ref", "@{u}") == "origin/release/test"
    assert git(remote, "rev-parse", "refs/heads/release/test") == git(p, "rev-parse", "HEAD")


@test
def abbreviated_rebase_and_autosquash():
    p = init("rebase-custom")
    git(p, "config", "core.commentChar", ";")
    git(p, "config", "rebase.abbreviateCommands", "true")
    git(p, "switch", "-q", "-c", "feature")
    (p / "a").write_text("a")
    commit(p, "A")
    (p / "b").write_text("b")
    commit(p, "B")
    (p / "a").write_text("a2")
    commit(p, "fixup! A")
    tree = git(p, "rev-parse", "HEAD^{tree}")
    run(
        "autosquash",
        p,
        [act("interactive", panel("交互式变基", custom="main", autosquash=True))],
        editors={
            "--edit-rebase": dict(
                panel("交互式变基", order0="2", order1="3", order2="1"), capture="sequence"
            )
        },
    )
    assert git(p, "log", "--format=%s", "main..HEAD") == "A\nB"
    assert git(p, "rev-parse", "HEAD^{tree}") == tree and git(p, "status", "--porcelain") == ""


@test
def push_remote_rows():
    p = init("push-multi")
    left, right = root / "left.git", root / "right.git"
    for name, remote in [("left", left), ("right", right)]:
        git(root, "init", "--bare", "-q", "-b", "main", str(remote))
        git(p, "remote", "add", name, str(remote))
    git(p, "push", "-qu", "left", "main:review/docs")
    git(p, "push", "-q", "right", "main:review/test")
    git(p, "branch", "docs")
    git(p, "tag", "release/1")
    (p / "file.txt").write_text("ready")
    commit(p, "ready")
    r = run(
        "push-multi",
        p,
        [
            act(
                "push",
                dict(
                    panel("推送", tags=True),
                    interactions=[
                        {
                            "expect": {
                                "remote": 0,
                                "all": False,
                                "dest0": "docs",
                                "dest1": "review/docs",
                                "track1": True,
                            }
                        },
                        {
                            "set": {"all": True},
                            "event": "all",
                            "expect": {"select0": True, "select1": True},
                        },
                        {"set": {"select1": False}, "event": "selection", "expect": {"all": False}},
                        {"set": {"select1": True}, "event": "selection", "expect": {"all": True}},
                        {
                            "set": {"remote": 1},
                            "event": "remote",
                            "expect": {"dest0": "docs", "dest1": "main", "track1": False},
                        },
                        {"expect": {"dest0": ["review/test"], "dest1": ["review/test"]}},
                        {"set": {"dest1": "publish/main"}},
                    ],
                    capture="remote-switch",
                ),
            ),
            show("pushed"),
        ],
    )
    assert r["pushed"]["branch"] == "main"
    assert git(p, "rev-parse", "HEAD") == git(right, "rev-parse", "publish/main")
    assert git(p, "rev-parse", "docs") == git(right, "rev-parse", "docs")
    assert git(p, "rev-parse", "release/1") == git(right, "rev-parse", "release/1")
    assert git(p, "rev-parse", "--abbrev-ref", "@{upstream}") == "left/review/docs"
    assert git(p, "rev-parse", "--abbrev-ref", "docs@{upstream}") == "right/docs"


@test
def draft_and_native_input():
    p = init("input")
    r = run(
        "input",
        p,
        [
            "status",
            {"editDraft": "insert", "text": "A", "focus": True},
            {"editDraft": "composition", "text": "中文"},
            {"editDraft": "check", "text": "A中文", "caret": [3, 0]},
            {"editDraft": "insert", "text": "💡"},
            {"editDraft": "expire"},
            {"editDraft": "check", "text": "A中文💡", "caret": [5, 0]},
            {"editDraft": "select"},
            {"write": "external.txt"},
            {"wait": 15},
            show("changed"),
            {"editDraft": "check", "text": "A中文💡", "caret": [1, 2]},
            {"editDraft": "insert", "text": "，修改"},
            "refresh",
            {"editDraft": "undo"},
            {"editDraft": "check", "text": "A中文💡"},
            {"editDraft": "redo"},
            {"editDraft": "check", "text": "A，修改💡"},
            {"editDraft": "undo"},
            "theme:dark",
            {"editDraft": "check", "text": "A中文💡"},
            "stageAll",
            "commit",
            show("committed"),
        ],
    )
    assert r["changed"]["files"] == 1 and r["committed"]["draft"] == ""
    assert git(p, "log", "-1", "--format=%s") == "A中文💡"


@test
def size_indicator_and_narrow_filter():
    p = init("stats")
    git(p, "mv", "README.md", "中文\t名字\n.md")
    (p / "bin.dat").write_bytes(b"\0\x85\xff")
    (p / "notes.txt").write_text("first\nsecond\n")
    commit(p, "renamed, added, and binary")
    r = run(
        "stats",
        p,
        [
            shot("review"),
            select("log", 1),
            show("initial"),
            "status",
            {"split": "diff", "at": 382},
            "relayout",
            shot("narrow"),
        ],
    )
    assert r["review"]["stats"] == [2, 0, 1] and "summaryStats" in r["review"]["frames"]
    assert r["initial"]["stats"] == [4, 0, 0]
    f = r["narrow"]["frames"]
    assert f["tree"][0] + f["tree"][2] < f["filter"][0]


@test
def global_settings_and_safe_bare():
    p = init("protected")
    remote = root / "protected.git"
    git(root, "clone", "-q", "--bare", str(p), str(remote))
    cfg = root / "personal-test.gitconfig"
    cfg.write_text("[alias]\n\tpublish = push\n[user]\n\tname = old\n")
    local = (p / ".git/config").read_bytes()
    options = {
        "user.name": "测试",
        "user.email": "dev@example.invalid",
        "core.autocrlf": 2,
        "safe.barerepository": 1,
        "init.defaultbranch": "trunk",
    }
    change = panel("Git 全局设置", **options)
    run(
        "decline",
        None,
        [act("globalGit", change, {"title": "修改 Git 全局配置", "answer": 1})],
        global_config=cfg,
    )
    assert git(p, "config", "--file", str(cfg), "user.name") == "old"
    r = run(
        "global",
        None,
        [
            act("globalGit", dict(change, capture="global"), {"title": "修改 Git 全局配置"}),
            "open_path:" + str(remote),
            show("open"),
            act(
                "globalGit",
                panel("Git 全局设置", **{"core.autocrlf": 0}),
                {"title": "修改 Git 全局配置"},
            ),
        ],
        global_config=cfg,
    )
    assert r["open"]["detail"] == git(p, "rev-parse", "HEAD")
    for key, value in {
        "alias.publish": "push",
        "user.name": "测试",
        "user.email": "dev@example.invalid",
        "safe.bareRepository": "explicit",
        "init.defaultBranch": "trunk",
    }.items():
        assert git(p, "config", "--file", str(cfg), key) == value
    assert "autocrlf" not in cfg.read_text() and local == (p / ".git/config").read_bytes()


@test
def batch_branches_and_remote_lease():
    p = init("batch")
    remote = root / "batch-origin.git"
    git(root, "init", "--bare", "-q", "-b", "main", str(remote))
    git(p, "remote", "add", "origin", str(remote))
    git(p, "branch", "alpha")
    git(p, "branch", "beta")
    git(p, "push", "-q", "origin", "main", "alpha")

    def remove(**values):
        return dict(
            panel("创建分支", **values),
            interactions=[{"set": {"branchMode": 1}, "event": "branchMode"}],
            capture="delete",
        )

    r = run(
        "batch",
        p,
        [
            act("branch", dict(panel("创建分支", name="newbranch"), capture="create", cancel=True)),
            act(
                "branch",
                remove(delete0=True, delete1=True, delete3=True),
                {"title": "确认删除所选", "answer": 1},
            ),
            show("cancelled"),
            act("branch", remove(delete0=True, delete1=True, delete3=True), {"title": "确认删除所选"}),
            show("removed"),
        ],
    )
    assert "alpha" in r["cancelled"]["nav"] and "alpha" not in r["removed"]["nav"]
    assert git(p, "branch", "--format=%(refname:short)") == "main"
    assert git(remote, "branch", "--format=%(refname:short)") == "main"
    git(p, "push", "-q", "origin", "main:old")
    peer = root / "peer-branch"
    git(root, "clone", "-q", str(remote), str(peer))
    git(peer, "switch", "-q", "old")
    (peer / "fresh").write_text("new")
    commit(peer, "someone else")
    git(peer, "push", "-q")
    r = run(
        "protect-remote",
        p,
        [
            act("branch", remove(delete2=True), {"title": "确认删除所选"}, error="stale info"),
            show("rejected"),
        ],
    )
    assert git(remote, "rev-parse", "old") == git(peer, "rev-parse", "HEAD")


@test
def merge_picker_live():
    p = init("merge-picker")
    git(p, "switch", "-qc", "feature/graph")
    (p / "a.txt").write_text("first\n")
    (p / "b.txt").write_text("second\n")
    commit(p, "two files")
    selected = git(p, "rev-parse", "HEAD")
    (p / "a.txt").write_text("first\nlast line\n")
    commit(p, "append one line")
    git(p, "switch", "-q", "main")
    (p / "c.txt").write_text("shared\n")
    commit(p, "independent")
    current = git(p, "rev-parse", "HEAD")
    live = {
        "title": "合并",
        "live": [
            {"waitFor": {"state": "变更文件"}, "set": {"custom": selected}, "action": "custom"},
            {"waitFor": {"path": "a.txt", "state": "2 个变更文件"}, "select": "files", "at": 1},
            {"waitFor": {"path": "b.txt", "state": "2 个变更文件"}, "capture": "picker"},
            {"set": {"target": 1}, "action": "target"},
            {"waitFor": {"state": "1 个变更文件"}, "select": "logTable", "at": 2},
            {"select": "logTable", "at": 1},
            {
                "waitFor": {"custom": selected, "state": "2 个变更文件"},
                "set": {
                    "mode": 1,
                    "logMessages": True,
                    "message": "Merge chosen",
                    "rename": True,
                    "percent": "90",
                },
                "capture": "merge",
                "accept": True,
            },
        ],
    }
    r = run("merge-picker", p, [act("merge", live), show("merged")])
    assert r["merged"]["branch"] == "main" and git(p, "rev-parse", "HEAD^1") == current
    assert git(p, "rev-parse", "HEAD^2") == selected
    assert (p / "a.txt").read_text() == "first\n" and git(
        p, "log", "-1", "--format=%s"
    ) == "Merge chosen"


@test
def stale_discard_and_include_all():
    p = init("stale")
    f = p / "README.md"
    f.write_text("first")
    r = run(
        "stale",
        p,
        [
            "status",
            select("pending", 0),
            act(
                "discard",
                {"title": "丢弃文件更改", "rewrite": str(f), "contents": "later"},
                error="文件已变化",
            ),
            show("safe"),
            act(
                "commit",
                {"title": "暂存并提交所有更改", "rewrite": str(f), "contents": "again"},
                fields={"draft": "stale worktree"},
                error="工作区文件已变化",
            ),
            show("stopped"),
        ],
    )
    assert (
        r["safe"]["pending"] == r["stopped"]["pending"] == 1
        and r["stopped"]["draft"] == "stale worktree"
    )
    assert f.read_text() == "again" and git(p, "rev-list", "--count", "HEAD") == "1"
    assert git(p, "diff", "--cached", "--name-only") == ""


@test
def pull_selector_and_publish_address():
    p = init("pull-combo")
    primary, backup, mirror = [root / (n + ".git") for n in ("primary", "another", "mirror")]
    for path in (primary, backup, mirror):
        git(root, "init", "--bare", "-q", "-b", "main", str(path))
    git(p, "remote", "add", "origin", str(primary))
    git(p, "remote", "add", "other", str(backup))
    git(p, "push", "-qu", "origin", "main:review/docs")
    git(p, "push", "-q", "other", "main:review/other")
    git(p, "remote", "set-url", "--push", "origin", str(mirror))
    peer = root / "contributor"
    git(root, "clone", "-q", "-b", "review/other", str(backup), str(peer))
    (peer / "new").write_text("from other")
    commit(peer, "added on peer")
    git(peer, "push", "-q")
    run(
        "pull-combo",
        p,
        [
            act(
                "pull",
                dict(
                    panel("拉取", strategy=2),
                    interactions=[
                        {"expect": {"remote": 0, "branch": "review/docs", "pullURL": str(primary)}},
                        {
                            "set": {"remote": 1},
                            "event": "pullRemote",
                            "expect": {"branch": "main", "pullURL": str(backup)},
                        },
                        {"expect": {"branch": ["review/other"]}},
                        {"set": {"branch": "review/other"}},
                    ],
                    capture="pull",
                ),
            ),
            act(
                "push",
                dict(
                    panel("推送"),
                    interactions=[{"expect": {"dest0": "review/docs", "pushURL": str(mirror)}}],
                    capture="publish",
                ),
            ),
        ],
    )
    assert (p / "new").read_text() == "from other"
    assert git(p, "rev-parse", "HEAD") == git(mirror, "rev-parse", "review/docs")
    assert git(p, "rev-parse", "HEAD") != git(primary, "rev-parse", "review/docs")


@test
def accessible_labels_and_real_shortcuts():
    p = init("keys")
    (p / "README.md").write_text("updated\n")
    r = run(
        "accessibility",
        p,
        [
            {
                "ax": {
                    "nav": "工作区",
                    "log": "提交历史",
                    "branchFilter": "筛选提交分支",
                    "jump": "跳转到",
                    "status": "提交",
                    "summaryStats": "新增",
                },
                "menuReport": "history-menu",
            },
            *[
                {"shortcut": key}
                for key in (
                    "S:stash",
                    "p:push",
                    "P:pull",
                    "o:open",
                    "O:clone",
                    "F:fetch",
                    "f:search",
                    "M:merge",
                    "L:commands",
                    "C:copyId",
                )
            ],
            {"shortcut": "k"},
            {"editDraft": "check", "text": ""},
            {
                "ax": {
                    "draft": "提交说明",
                    "staged": "已暂存",
                    "pending": "未暂存",
                    "diffOptions": "差异显示选项",
                    "messages": "最近的提交说明",
                    "fileMenu": "所选文件操作",
                },
                "menuReport": "status-menu",
            },
            {"shortcut": "s"},
            show("added"),
            {"shortcut": "s"},
            show("removed"),
            {"shortcut": "f"},
            {"editing": "findQuery"},
            {"shortcut": "2"},
            show("back"),
        ],
    )
    assert r["added"]["staged"] == 1 and r["removed"]["pending"] == 1 and r["back"]["page"] == "History"
    items = json.loads((out / "accessibility" / "status-menu.json").read_text())
    commands = {item["action"]: item["shortcut"] for item in items if item["action"]}
    assert (
        commands["toggleStage"] == "⌘S"
        and commands["prepareCommit"] == "⌘K"
        and commands["commit"] == "⌘↩"
    )
    assert len({v for v in commands.values() if v}) == sum(bool(v) for v in commands.values())


@test
def rapid_selection_and_patch_safety():
    p = init("switch-history")
    for i in range(12):
        (p / f"data{i}").write_text(f"历史内容 {i}\n")
        commit(p, str(i))
    (p / "data4").write_text("历史内容 4\nfirst\nsecond\n")
    (p / "data8").write_text("历史内容 8\nother\n")
    r = run(
        "rapid",
        p,
        [
            {"rapidLog": [1, 2, 6, 7, 9, 5, 1, 7, 8]},
            show("after"),
            "status",
            {"file": "data4", "list": "pending"},
            select("diff", 2),
            "showSpaces",
            "refresh",
            show("preserved"),
            "ignoreSpaces",
            show("ignored"),
            {"menuEnabled": {"applyLines": False, "applyHunk": False}},
            "ignoreSpaces",
            select("diff", 2),
            {"file": "data8", "list": "pending"},
            show("other"),
            {"file": "data4", "list": "pending"},
            select("diff", 2),
            "theme:dark",
            "applyLines",
            show("partial"),
        ],
    )
    assert r["after"]["detail"] == git(p, "rev-parse", "HEAD~7") and r["after"]["file"] == "data4"
    assert r["preserved"]["diffRows"] == [2] and r["preserved"]["canPatch"]
    assert not r["ignored"]["canPatch"] and not r["other"]["diffRows"]
    assert r["partial"]["staged"] == 1
    assert git(p, "show", ":data4") == "历史内容 4\nfirst"
    assert git(p, "show", ":data8") == "历史内容 8"


@test
def double_click_branch_checkout():
    p = init("branch-double-click")
    git(p, "branch", "feature/local")
    git(p, "remote", "add", "origin", str(p))
    git(p, "update-ref", "refs/remotes/origin/feature/remote", "HEAD")
    (p / "README.md").write_text("working copy\n")
    local = {"nav": "local", "double": True}
    remote = {"nav": "remote", "double": True}
    r = run(
        "branch-double-click",
        p,
        [
            {"nav": "local"},
            {**local, "dialogs": [{"title": "检出「feature/local」", "answer": 1}]},
            show("cancel-local"),
            {**local, "dialogs": [{"title": "检出", "answer": 0}]},
            show("local"),
            local,
            {"expand": "远程仓库"},
            {"nav": "remote"},
            {
                **remote,
                "dialogs": [
                    {
                        "title": "检出远程分支「origin/feature/remote」",
                        "interactions": [
                            {"set": {"ref": 0}, "event": "checkout",
                             "expect": {"tracking": False, "local": ""}},
                        ],
                        "cancel": True,
                    }
                ],
            },
            show("cancel-remote"),
            {
                **remote,
                "dialogs": [
                    {
                        "title": "检出远程分支",
                        "capture": "remote-confirmation",
                        "interactions": [{"expect": {"local": "feature/remote", "tracking": True}}],
                    }
                ],
            },
            show("remote"),
            {"nav": "main", "double": True, "dialogs": [{"title": "检出", "answer": 0}]},
            {"expand": "远程仓库"},
            {
                **remote,
                "remote": True,
                "dialogs": [
                    {"title": "检出远程分支", "interactions": [{"expect": {"local": "feature/remote"}}]}
                ],
            },
            show("existing"),
        ],
    )
    assert r["cancel-local"]["branch"] == "main"
    assert r["local"]["branch"] == r["cancel-remote"]["branch"] == "feature/local"
    assert r["remote"]["branch"] == r["existing"]["branch"] == "feature/remote"
    assert git(p, "rev-parse", "--abbrev-ref", "@{upstream}") == "origin/feature/remote"
    assert (p / "README.md").read_text() == "working copy\n"


@test
def tracking_checkout_and_guarded_reset():
    p = init("track-ui")
    origin = root / "checkout.git"
    git(p, "init", "--bare", "-b", "main", str(origin))
    git(p, "remote", "add", "origin", str(origin))
    git(p, "push", "origin", "HEAD:refs/heads/topic")
    other = git(p, "rev-parse", "HEAD")
    (p / "main.txt").write_text("second\n")
    commit(p, "main only")
    head = git(p, "rev-parse", "HEAD")
    r = run(
        "checkout-ui",
        p,
        [
            {"expand": "远程仓库"},
            {"nav": "origin", "context": True},
            {"menu": "nav", "includes": ["nav.push", "nav.fetch", "nav.pull", "nav.remotes"]},
            act(
                "nav.fetch",
                {"title": "抓取", "cancel": True, "interactions": [{"expect": {"remote": 1}}]},
            ),
            {"nav": "topic", "context": True},
            {"menu": "nav", "includes": ["nav.checkout", "nav.pull", "nav.compare"]},
            "nav.compare",
            show("compare"),
            {"nav": "topic", "context": True},
            act(
                "nav.pull",
                {"title": "拉取", "cancel": True, "interactions": [{"expect": {"branch": "topic"}}]},
            ),
            act(
                "nav.checkout",
                {
                    "title": "检出",
                    "capture": "tracking",
                    "interactions": [
                        {"expect": {"local": "topic", "tracking": True}},
                        {"set": {"local": "work/topic"}},
                    ],
                },
            ),
            show("checkout"),
            {"nav": "topic", "context": True},
            {"menu": "nav", "includes": ["nav.pr", "nav.track", "nav.publish"]},
            act(
                "nav.track",
                {
                    "title": "设置跟踪分支",
                    "interactions": [{"expect": {"upstream": 1}}, {"set": {"upstream": 0}}],
                },
            ),
            {"nav": "topic", "context": True},
            act("nav.track", panel("设置跟踪分支", upstream=1)),
            show("tracked"),
            act("checkout", panel("检出", ref=0, commit="main")),
            show("main"),
        ],
    )
    assert r["compare"]["detail"] == other and r["compare"]["paths"] == ["main.txt"]
    assert r["checkout"]["branch"] == "work/topic" and r["main"]["branch"] == "main"
    assert (
        git(p, "rev-parse", "--symbolic-full-name", "work/topic@{upstream}")
        == "refs/remotes/origin/topic"
    )
    f = p / "README.md"
    f.write_text("before")
    run(
        "stale-reset",
        p,
        [
            act(
                "reset",
                panel("重置", target=other, kind=2),
                {"title": "重置分支", "rewrite": str(f), "contents": "after"},
                error="确认期间",
            ),
            act(
                "checkout",
                panel("检出", ref=0, commit="work/topic", clean=True),
                {"title": "强制检出", "rewrite": str(f), "contents": "save me"},
                error="确认期间",
            ),
        ],
    )
    assert f.read_text() == "save me" and git(p, "rev-parse", "HEAD") == head
    assert git(p, "branch", "--show-current") == "main"


@test
def batch_conflict_delete_reopen_and_guard():
    p = init("batch-merge")
    (p / "deleted.txt").write_text("base\n")
    commit(p, "to delete")
    git(p, "switch", "-qc", "topic")
    git(p, "rm", "-q", "deleted.txt")
    (p / "README.md").write_text("theirs\n")
    commit(p, "theirs")
    git(p, "switch", "-q", "main")
    (p / "README.md").write_text("ours\n")
    (p / "deleted.txt").write_text("modified\n")
    commit(p, "ours")
    try:
        git(p, "merge", "topic")
    except subprocess.CalledProcessError as e:
        assert "CONFLICT" in e.output
    else:
        raise AssertionError("expected both conflicts")
    f = p / "README.md"
    r = run(
        "batch-merge",
        p,
        [
            "status",
            select("pending", 0, 1),
            act(
                "resolve",
                panel("解决冲突", mode=3, batch=True),
                {"title": "覆盖冲突文件", "rewrite": str(f), "contents": "my hand edit\n"},
                error="确认期间",
            ),
            show("guarded"),
            select("pending", 0, 1),
            act(
                "resolve",
                dict(panel("解决冲突", mode=3, batch=True), capture="both"),
                {"title": "覆盖冲突文件"},
            ),
            show("accepted"),
            {"menuEnabled": {"reopenConflict": True}},
            act("reopenConflict", panel("重新打开冲突", file=0), {"title": "放弃此文件"}),
            shot("reopened"),
            act("resolve", panel("解决冲突", mode=2), {"title": "覆盖冲突文件"}),
            show("ours"),
            "commit",
            show("committed"),
        ],
    )
    assert (
        r["guarded"]["pending"] == 2 and r["accepted"]["pending"] == 0 and r["accepted"]["staged"] == 2
    )
    assert r["reopened"]["pending"] == 1 and not r["committed"]["operation"]
    assert git(p, "show", "HEAD:README.md") == "ours" and not (p / "deleted.txt").exists()
    assert "Merge" in git(p, "log", "-1", "--format=%s") and not git(p, "status", "--porcelain")


@test
def finder_service_multiple_urls():
    p = init("仓库 空格")
    q = init("Finder #2")
    r = run(
        "finder",
        None,
        [
            {"service": [str(p), str(q / "README.md")]},
            show("opened"),
            {"service": [str(p / "README.md")]},
            show("again"),
        ],
    )
    assert r["opened"]["tabs"] == r["again"]["tabs"] == 2
    assert r["opened"]["tabPaths"] == [str(p), str(q)]
    assert r["again"]["page"] == "History" and r["again"]["detail"] == git(p, "rev-parse", "HEAD")


@test
def resize_history_native_mouse():
    p = init("columns")
    r = run("columns", p, [{"headerDrag": 96, "dx": 61}, {"headerDrag": 900, "dx": -40}, shot("wider")])
    assert r["wider"]["columns"]["log.graph"] == 157 and r["wider"]["columns"]["log.date"] == 168
    r = run(
        "columns-again",
        p,
        [
            show("restored"),
            {"headerDrag": 157, "double": True},
            show("auto"),
            act("columnSettings", panel("历史记录列宽", **{"log.author": "195", "log.id": "114"})),
            shot("manual"),
            "columnReset",
            show("default"),
        ],
        config="columns",
    )
    assert r["restored"]["columns"]["log.graph"] == 157 and "log.graph" not in r["auto"]["columns"]
    assert r["manual"]["columns"]["log.author"] == 195 and r["manual"]["columns"]["log.id"] == 114
    assert not any(k.startswith("log.") for k in r["default"]["columns"])


@test
def mercurial_conflict_and_shelve():
    if not env.get("GITAA_TEST_HG"):
        raise Skip("需要 Mercurial")
    p = root / "hg-merge"
    p.mkdir()

    def hg(*args, conflict=False):
        r = subprocess.run(
            [env["GITAA_TEST_HG"], *args],
            cwd=p,
            text=True,
            capture_output=True,
            env={**env, "HGMERGE": "internal:merge"},
            timeout=12,
            check=False,
        )
        if conflict:
            assert r.returncode == 1 and "unresolved" in r.stdout
        elif r.returncode:
            raise AssertionError(r.stderr)
        return r.stdout

    hg("init")
    f = p / "hg-file.md"
    f.write_text("base\n")
    hg("add", "hg-file.md")
    hg("commit", "-m", "base")
    hg("branch", "topic")
    f.write_text("theirs\n")
    hg("commit", "-m", "other")
    hg("update", "default")
    f.write_text("ours\n")
    r = run(
        "hg-shelf",
        p,
        [
            "status",
            act("stash", panel("搁置", msg="saved")),
            show("stored"),
            {"nav": "saved", "context": True},
            act("nav.pop", {"title": "弹出贮藏"}),
            show("back"),
        ],
    )
    assert (
        r["stored"]["pending"] == 0
        and "saved" in r["stored"]["nav"]
        and "saved" not in r["back"]["nav"]
    )
    assert f.read_text() == "ours\n"
    hg("commit", "-m", "ours")
    hg("merge", "topic", conflict=True)
    r = run(
        "hg-conflict",
        p,
        [
            "status",
            show("conflict"),
            {"menuEnabled": {"resolve": True}},
            act("abort", {"title": "终止"}),
            show("aborted"),
        ],
    )
    assert (
        r["conflict"]["operation"] == "merge"
        and not r["aborted"]["operation"]
        and f.read_text() == "ours\n"
    )
    hg("merge", "topic", conflict=True)
    r = run(
        "hg-merge",
        p,
        [
            "status",
            act("resolve", panel("解决冲突", mode=3), {"title": "覆盖冲突文件"}),
            {"menuEnabled": {"reopenConflict": True}},
            act("reopenConflict", panel("重新打开冲突")),
            {"menuEnabled": {"resolve": True}},
            act("resolve", panel("解决冲突", mode=1)),
            {"file": "hg-file.md", "list": "pending"},
            "stage",
            "continue",
            act("commit", {"title": "提交合并"}, fields={"draft": "合并两个分支"}),
            show("merged"),
            "history",
            {"nav": "topic", "context": True},
            "nav.history",
            show("topic"),
        ],
    )
    assert f.read_text() == "theirs\n" and not r["merged"]["operation"] and r["topic"]["rows"] == 1
    assert (
        "合并两个分支" in hg("log", "-r", ".", "-T", "{desc}")
        and hg("log", "-r", ".", "-T", "{p2node}") != "0" * 40
    )
    assert ".orig" not in hg("manifest")


@test
def system_git_flow_release_and_tracking():
    p = init("flow-cli")
    remote = root / "flow.git"
    git(p, "init", "-q", "--bare", "-b", "main", str(remote))
    git(p, "remote", "add", "origin", str(remote))
    init_flow = act(
        "flow", panel("初始化 Git Flow", **{"prefix.versiontag": "v", "prefix.bugfix": "repair/"})
    )

    def flow(op, kind, name, *answers, **options):
        return act(
            "flow", panel("Git Flow", engine=0, action=op, type=kind, name=name, **options), *answers
        )

    def create_file(path):
        return [
            {"write": path},
            "refresh",
            "stageAll",
            {"fields": {"draft": "add " + path}, "cmd": "commit"},
        ]

    finish = {"title": "完成工作流"}
    r = run(
        "flow-cli",
        p,
        [
            init_flow,
            "status",
            flow(1, 4, "123"),
            show("bugfix"),
            *create_file("fix"),
            flow(2, 4, "123", finish),
            show("done"),
            flow(1, 1, "1.0"),
            *create_file("release.txt"),
            flow(2, 1, "1.0", finish),
            show("released"),
            flow(1, 2, "1.0.1"),
            *create_file("hotfix.txt"),
            flow(2, 2, "1.0.1", finish),
            show("fixed"),
            flow(1, 3, "stable", base="v1.0"),
            *create_file("maintenance"),
            flow(2, 3, "stable", finish, base="develop", keep=True),
            flow(1, 0, "work"),
            *create_file("feature"),
            flow(3, 0, "work", {"title": "发布工作分支"}),
            show("published"),
            flow(5, 0, "", {"title": "工作流分支"}),
        ],
    )
    assert r["bugfix"]["branch"] == "repair/123" and r["published"]["branch"] == "feature/work"
    for n in ("done", "released", "fixed"):
        assert r[n]["branch"] == "develop"
    assert git(p, "rev-parse", "main") == git(p, "rev-parse", "v1.0.1^{}")
    assert git(p, "tag").splitlines() == ["v1.0", "v1.0.1"]
    assert (
        git(p, "show", "develop:maintenance") == git(p, "show", "main:hotfix.txt") == "external change"
    )
    assert git(p, "rev-parse", "HEAD") == git(remote, "rev-parse", "refs/heads/feature/work")
    assert git(p, "rev-parse", "HEAD") == git(p, "rev-parse", "@{upstream}")
    git(p, "switch", "develop")
    git(p, "branch", "-D", "feature/work")
    run("flow-track", p, [flow(4, 0, "work")])
    assert git(p, "branch", "--show-current") == "feature/work"
    fork = root / "flow-fork"
    git(p, "clone", "--quiet", "--branch", "feature/work", str(remote), str(fork))
    (fork / "feature").write_text("second\n")
    commit(fork, "move forward")
    git(fork, "push", "origin", "feature/work")
    run("flow-pull", p, [flow(6, 0, "work")])
    assert (p / "feature").read_text() == "second\n"


@test
def side_by_side_diff():
    p = init("side-by-side")
    text = "# Gitaa\n第一行\n第二行\n额外内容\ngamma\n"
    (p / "README.md").write_text(text)
    r = run(
        "side-by-side",
        p,
        [
            "status",
            select("pending", 0),
            select("diff", 2),
            show("unified"),
            {"fields": {"diffMode": 1}, "cmd": "diffMode"},
            shot("split"),
            select("diff", 2, 3),
            {"copyFrom": "diff", "expected": "-alpha\n-beta\n+第一行\n+第二行"},
            select("diff", 2),
            {"copyFrom": "diff", "expected": "-alpha\n+第一行"},
            "showSpaces",
            "theme:dark",
            shot("dark"),
            "applyLines",
            show("staged"),
            select("staged", 0),
            "dismiss",
            shot("index"),
        ],
    )
    assert not r["unified"]["diffView"]["split"] and r["unified"]["diffView"]["count"] == 8
    assert r["split"]["diffView"]["split"] and r["split"]["diffView"]["count"] == 6
    assert not r["split"]["diffRows"] and r["dark"]["diffRows"] == [2]
    assert r["staged"]["staged"] == 1 and r["index"]["diff"] == 2
    assert git(p, "show", ":README.md") == "# Gitaa\n第一行\nbeta\ngamma"
    assert (p / "README.md").read_text() == text
    r = run(
        "side-by-side-reopen",
        p,
        [
            "status",
            select("staged", 0),
            show("persisted"),
            select("diff", 0),
            "mouse.diff:0",
            show("unstaged"),
            select("pending", 0),
            select("diff", 3),
            "diffMode:unified",
            show("cleared"),
            "diffMode:split",
            select("diff", 4),
            {"copyFrom": "diff", "expected": "+额外内容"},
            act("discardLines", {"title": "确认反向应用", "answer": 1}),
            select("diff", 0),
            "applyHunk",
            show("all"),
        ],
        config="side-by-side",
    )
    assert r["persisted"]["diffView"]["split"] and r["unstaged"]["staged"] == 0
    assert not r["cleared"]["diffRows"] and not r["cleared"]["diffView"]["split"]
    assert r["all"]["pending"] == 0 and git(p, "show", ":README.md") == text.rstrip()
    assert (p / "README.md").read_text() == text


@test
def horizontal_scroll_keeps_diff_columns_pinned():
    p = init("scroll-diff")
    old = "const previous = " + "value." * 19 + "OLD_END"
    new = "const current = " + "value." * 19 + "NEW_END"
    path = p / "README.md"
    path.write_text(f"title\n{old}\n" + "context\n" * 15 + "old\n")
    commit(p, "two hunks")
    path.write_text(f"title\n{new}\n" + "context\n" * 15 + "new\n")
    r = run(
        "pinned-diff",
        p,
        [
            "status",
            "diffMode:split",
            show("start"),
            {"offsetX": 180, "checkPinned": True},
            show("middle"),
            {"offsetX": 99999, "checkPinned": True},
            shot("end"),
            {"resize": [1183, 770]},
            {"offsetX": 0, "checkPinned": True},
            show("resized"),
            "diffMode:unified",
            {"offsetX": 180, "checkPinned": True},
            shot("unified"),
            "diffMode:split",
            {"offsetX": 99999},
            select("diff", 0),
            "mouse.diff:0",
            show("staged"),
        ],
    )
    assert r["start"]["diffView"]["split"] and r["start"]["diffView"]["left"] == 0
    assert r["end"]["diffView"]["left"] > r["middle"]["diffView"]["left"] >= 179
    assert r["resized"]["frames"]["diff"][2] < r["end"]["frames"]["diff"][2]
    assert r["resized"]["diffView"]["left"] == 0
    assert not r["unified"]["diffView"]["split"]
    assert r["staged"]["staged"] == r["staged"]["pending"] == 1
    assert git(p, "show", ":README.md").endswith("context\nold")
    assert new in git(p, "show", ":README.md")


@test
def split_history_wrap_and_binary_preview():
    p = init("split-history")
    long = "修改后\t" + "长文本 👩‍💻 " * 50
    (p / "README.md").write_text(f"# Gitaa\n{long}\nbeta\ngamma\n")
    (p / "data.bin").write_bytes(b"\0\xff00")
    commit(p, "对照查看")
    r = run(
        "split-history",
        p,
        [
            {"file": "README.md"},
            "diffMode:split",
            shot("history"),
            {"offsetX": 185},
            shot("scrolled"),
            select("diff", 2),
            "wrapDiff",
            shot("wrapped"),
            {"copyFrom": "diff", "expected": f"-alpha\n+{long}"},
            {"split": "diff", "at": 770},
            shot("narrow"),
            {"file": "data.bin"},
            show("binary"),
            {"file": "README.md"},
            "expand",
            shot("expanded"),
        ],
    )
    assert r["history"]["diffView"]["split"] and r["scrolled"]["diffView"]["left"] >= 180
    assert r["wrapped"]["diffView"]["height"] > 70 and r["wrapped"]["diffView"]["left"] == 0
    assert r["narrow"]["diffView"]["height"] > r["wrapped"]["diffView"]["height"]
    assert "diff" not in r["binary"]["frames"] and "diffMode" not in r["binary"]["frames"]
    assert r["expanded"]["fullDiff"] and r["expanded"]["diffView"]["split"]


@test
def wrap_wide_diff_without_changing_lines():
    p = init("long-row")
    line = "new\t" + "这是一个包含空格的长行。👩‍💻" * 25
    with (p / "README.md").open("a") as f:
        f.write(line + "\nsecond\n")
    r = run(
        "wrap",
        p,
        [
            "status",
            select("pending", 0),
            shot("plain"),
            {"offsetX": 275},
            shot("scrolled"),
            select("diff", 4),
            "wrapDiff",
            shot("wrapped"),
            {"split": "diff", "at": 731},
            shot("narrowed"),
            "applyLines",
            show("partial"),
            select("staged", 0),
            shot("staged"),
        ],
    )
    assert r["plain"]["diffView"]["height"] <= 32
    assert r["scrolled"]["diffView"]["left"] >= 270
    assert r["wrapped"]["diffRows"] == [4]
    assert r["wrapped"]["diffView"]["height"] > 70 and r["wrapped"]["diffView"]["left"] == 0
    assert r["wrapped"]["diffView"]["count"] == r["plain"]["diffView"]["count"]
    assert r["narrowed"]["diffView"]["height"] > r["wrapped"]["diffView"]["height"] and r["narrowed"][
        "diffRows"
    ] == [4]
    assert r["staged"]["diff"] == 1 and r["partial"]["pending"] == 1
    assert git(p, "show", ":README.md").endswith(line)
    assert (p / "README.md").read_text().endswith("second\n")


@test
def branch_from_picker_or_remote():
    p = init("branch-pick")
    before = git(p, "rev-parse", "HEAD")
    (p / "second.md").write_text("second\n")
    commit(p, "second commit")
    after = git(p, "rev-parse", "HEAD")
    git(p, "remote", "add", "origin", str(p))
    git(p, "update-ref", "refs/remotes/origin/shared", before)
    r = run(
        "branch-pick",
        p,
        [
            act(
                "branch",
                dict(
                    panel("创建分支", name="at-parent", switch=False),
                    interactions=[
                        {
                            "set": {"choose": 2},
                            "event": "choose",
                            "expect": {
                                "parent": False,
                                "specified": True,
                                "other": before,
                                "track": False,
                            },
                        },
                        {"event": "parent", "expect": {"parent": True, "specified": False}},
                        {
                            "event": "specified",
                            "expect": {"parent": False, "specified": True, "other": before},
                        },
                    ],
                    capture="picked",
                ),
            ),
            act(
                "branch",
                dict(
                    panel("创建分支", name="tracked", switch=False),
                    interactions=[
                        {"event": "specified"},
                        {
                            "set": {"other": "refs/remotes/origin/shared"},
                            "event": "source",
                            "expect": {"track": True},
                        },
                    ],
                    capture="remote",
                ),
            ),
            show("done"),
        ],
    )
    assert r["done"]["branch"] == "main" and git(p, "rev-parse", "HEAD") == after
    assert git(p, "rev-parse", "at-parent") == git(p, "rev-parse", "tracked") == before
    assert git(p, "rev-parse", "--abbrev-ref", "tracked@{upstream}") == "origin/shared"


@test
def trust_is_bound_to_the_checkout():
    p = init("trusted")
    open_cmd = "open_path:" + str(p)
    reject = {"title": "信任此仓库", "answer": 1}
    accept = {"title": "信任此仓库", "answer": 0}
    r = run(
        "trust",
        None,
        [
            act(open_cmd, reject),
            show("declined"),
            act(open_cmd, accept),
            show("trusted"),
            "home",
            open_cmd,
            show("reused"),
            "home",
        ],
        settings={"confirm_trust": True},
    )
    assert r["declined"]["tabs"] == 0 and not r["declined"]["commands"]
    assert r["trusted"]["rows"] == r["reused"]["rows"] == 1
    original = r["trusted"]["allBookmarks"][0]["trusted_identity"]
    p.rename(root / "first-checkout")
    q = init("trusted")
    (q / "version").write_text("different repo")
    commit(q, "another history")
    r = run(
        "trust-after",
        None,
        [act(open_cmd, reject), show("refused"), act(open_cmd, accept), show("accepted")],
        config="trust",
    )
    assert r["refused"]["page"] == "Local" and r["refused"]["rows"] == 0
    assert (
        r["accepted"]["rows"] == 2 and r["accepted"]["allBookmarks"][0]["trusted_identity"] != original
    )


@test
def private_keychain_and_hosted_projects():
    from provider import PERSONAL, local_provider

    p = init("private-store")
    with local_provider(root / "https-test") as server:
        git(p, "remote", "add", "origin", server.base + "/team/sub/tool.git")
        add = panel("账户授权", user="tester", server=server.base, token=PERSONAL, assign=True)
        edit = panel("托管账户", action=1)
        delete = act("accounts", panel("托管账户", action=4), {"title": "移除托管账户", "answer": 0})
        result = run(
            "private-store",
            p,
            [
                {"temporaryKeychain": True},
                act("accounts", panel("托管账户", provider=1), add),
                show("added"),
                act(
                    "pr",
                    panel(
                        "创建拉取请求",
                        **{
                            "from": "topic",
                            "to": "main",
                            "title": "本地请求",
                            "body": '路径 "工具"\n第二行',
                        },
                    ),
                ),
                "remote",
                show("all"),
                act("browseScope", panel("浏览组织与项目", pick=1)),
                shot("group"),
                {"fields": {"homeSearch": "中文"}, "cmd": "homeSearch"},
                shot("filtered"),
                act("newRemote", panel("创建远程仓库", name="new-repo", desc="测试仓库")),
                act("accounts", edit, panel("账户授权", token="local-expired"), error="invalid access"),
                act("accounts", edit, panel("账户授权", token=PERSONAL)),
                show("updated"),
                delete,
                show("removed"),
            ],
            extra_env=server.env,
        )
        assert result["added"]["accounts"] == 1 and result["added"]["allBookmarks"][0]["account"]
        assert len(result["all"]["hosted"]) == 1
        assert len(result["group"]["hosted"]) == 101
        assert result["filtered"]["filtered"] == [100]
        assert result["filtered"]["hosted"][-1] == ["team/sub/中文", server.base + "/team/sub/tool.git"]
        assert len(result["updated"]["hosted"]) == 101
        assert result["removed"]["accounts"] == 0 and not result["removed"]["hosted"]
        assert not result["removed"]["allBookmarks"][0]["account"]
        assert server.auth and set(server.auth) == {"personal"}
        opened = [
            json.loads(x) for x in (out / "private-store" / "links.jsonl").read_text().splitlines()
        ]
        assert opened == [
            server.base + "/team/sub/tool/-/merge_requests/2",
            server.base + "/team/sub/new-repo",
        ]
        assert not list(root.glob("scenario-*.keychain*"))
        assert PERSONAL not in str(result) and "local-expired" not in str(result)


@test
def private_keychain_oauth_rotation():
    from urllib.parse import parse_qs, urlsplit

    from provider import local_provider

    p = init("private-oauth")
    with local_provider(root / "https-oauth") as server:
        result = run(
            "private-oauth",
            p,
            [
                {"temporaryKeychain": True},
                act(
                    "accounts",
                    panel("托管账户", provider=1),
                    panel("账户授权", server=server.base, user="local-user", method=1),
                    panel("OAuth 2.0 授权", client="local-client", secret="local-only-secret"),
                ),
                show("saved"),
                "remote",
                show("refreshed"),
                "refresh",
                show("reused"),
            ],
            extra_env=server.env,
        )
        assert result["saved"]["accounts"] == 1
        assert len(result["refreshed"]["hosted"]) == 1
        assert result["reused"]["hosted"] == result["refreshed"]["hosted"]
        assert server.auth == ["oauth", "oauth"]
        assert server.calls.count(("POST", "/git/oauth/token")) == 2
        link = json.loads((out / "private-oauth" / "links.jsonl").read_text())
        assert parse_qs(urlsplit(link).query)["code_challenge"] == [server.challenge]
        cfg = (root / "config-private-oauth" / "settings.json").read_text()
        for token in ["local-only-secret", "refresh-1", "refresh-2", "local+code"]:
            assert token not in cfg and token not in str(result) and token not in link
        assert not list(root.glob("scenario-*.keychain*"))


@test
def authenticated_git_https_push_fetch_and_clone():
    from provider import local_provider, test_tunnel

    p = init("https-remote")
    copy = root / "https-copy"
    with local_provider(root / "remote-service") as server, test_tunnel(server) as proxy:
        cfg_file = root / "git-smart-http.config"
        original = b"[http]\n\tproxy = http://127.0.0.1:1\n"
        cfg_file.write_bytes(original)
        server.bare = root / "service.git"
        git(root, "init", "-q", "--bare", "-b", "main", str(server.bare))
        server.login = "tester:local-auth"
        url = server.base + "/team/sub/tool.git"
        git(p, "remote", "add", "origin", url)
        report = run(
            "http-git",
            p,
            [
                {"temporaryKeychain": True},
                act(
                    "networkSettings",
                    panel("网络设置", mode=3, proxy=proxy.address, cert=server.env["GIT_SSL_CAINFO"]),
                ),
                act(
                    "accounts",
                    panel("托管账户", provider=1),
                    panel(
                        "账户授权", server=server.base, user="tester", assign=True, token="local-auth"
                    ),
                ),
                act("push", panel("推送")),
                act("fetch", panel("抓取")),
                show("done"),
                "clone",
                {"fields": {"url": url}, "cmd": "cloneSource"},
                {"fields": {"dir": str(copy), "name": "private"}, "cmd": "submitForm"},
                show("second"),
            ],
            global_config=cfg_file,
            extra_env={
                "GIT_ALLOW_PROTOCOL": "file:https",
                "GIT_SSL_CAINFO": "/dev/null",
                "NO_PROXY": "127.0.0.1",
                "no_proxy": "127.0.0.1",
            },
        )
        assert cfg_file.read_bytes() == original
        assert len(proxy.calls) >= 3, proxy.calls
        assert (
            git(p, "rev-parse", "HEAD")
            == git(server.bare, "rev-parse", "main")
            == git(copy, "rev-parse", "HEAD")
        )
        assert git(p, "rev-parse", "--abbrev-ref", "@{upstream}") == "origin/main"
        assert git(copy, "remote", "get-url", "origin") == url
        assert report["second"]["tabs"] == 2
        assert "local-auth" not in str(report)
        assert "git-receive-pack" in server.git_calls
        assert "git-upload-pack" in server.git_calls
        assert not list(root.glob("scenario-*.keychain*"))


@test
def scoped_account_switch_and_remove():
    from provider import PERSONAL, local_provider

    with local_provider(root / "switch-account") as server:

        def add(user, token):
            return act(
                "accounts",
                panel("托管账户", provider=1),
                panel("账户授权", user=user, server=server.base, token=token),
            )

        tested = run(
            "switch-account",
            None,
            [
                {"temporaryKeychain": True},
                add("tester", PERSONAL),
                "remote",
                act("browseScope", panel("浏览组织与项目", pick=1)),
                {"fields": {"homeSearch": "中文"}, "cmd": "homeSearch"},
                show("filtered"),
                "refresh",
                show("filteredAgain"),
                add("other", "local-other"),
                show("new"),
                {"fields": {"homeSearch": "other/"}, "cmd": "homeSearch"},
                {"fields": {"account": 0}, "cmd": "account"},
                show("previous"),
                act("accounts", panel("托管账户", action=4, account=0), {"title": "移除托管账户"}),
                show("left"),
                add("tester", PERSONAL),
                show("addedAgain"),
            ],
            extra_env=server.env,
        )
        assert tested["filtered"]["filtered"] == tested["filteredAgain"]["filtered"] == [100]
        assert tested["new"]["hosted"] == [["other/repo", server.base + "/other/repo.git"]]
        assert tested["new"]["filtered"] == [0]
        assert len(tested["previous"]["hosted"]) == 101 and len(tested["previous"]["filtered"]) == 101
        assert tested["left"]["hosted"] == tested["new"]["hosted"]
        assert tested["addedAgain"]["hosted"] == [["user/home", server.base + "/user/home.git"]]
        assert not list(root.glob("scenario-*.keychain*"))


@test
def network_profile_and_proxy_exceptions():
    from provider import PERSONAL, local_provider, test_tunnel

    p = init("proxy-profile")
    global_cfg = root / "standalone-global"
    global_cfg.write_text("[http]\n\tproxy = http://127.0.0.1:1\n")
    original = global_cfg.read_bytes()
    with local_provider(root / "provider-ca") as server, test_tunnel(server) as proxy:
        addr = proxy.address
        certificate = server.env["CURL_CA_BUNDLE"]
        test_env = {
            "CURL_CA_BUNDLE": "/dev/null",
            "GIT_SSL_CAINFO": "/dev/null",
            "HTTPS_PROXY": "http://127.0.0.1:1",
            "https_proxy": "http://127.0.0.1:1",
            "NO_PROXY": "",
            "no_proxy": "",
        }
        result = run(
            "proxy-profile",
            p,
            [
                {"temporaryKeychain": True},
                {"menuEnabled": {"networkSettings": True}},
                act("networkSettings", panel("网络设置", mode=1)),
                act(
                    "networkSettings",
                    panel("网络设置", mode=3, proxy="http://a:b@127.0.0.1:2345"),
                    error="不包含账号",
                ),
                act(
                    "networkSettings",
                    panel("网络设置", mode=3, proxy=addr, cert="/missing/ca_bundle.pem"),
                    error="可读取",
                ),
                act(
                    "networkSettings",
                    dict(
                        panel(
                            "网络设置",
                            mode=3,
                            proxy=addr,
                            cert=certificate,
                            bypass="localhost,*.internal.test",
                        ),
                        capture="network",
                    ),
                ),
                act(
                    "accounts",
                    panel("托管账户", provider=1),
                    panel("账户授权", user="tester", server=server.base, token=PERSONAL),
                ),
                "remote",
                show("throughProxy"),
                act("networkSettings", panel("网络设置", mode=3, bypass="127.0.0.1")),
                show("bypassed"),
                act("networkSettings", panel("网络设置", mode=2)),
                show("direct"),
            ],
            extra_env=test_env,
            global_config=global_cfg,
        )
        assert len(proxy.calls) == 1, proxy.calls
        assert server.auth == ["personal", "personal", "personal"]
        assert (
            result["throughProxy"]["hosted"]
            == result["bypassed"]["hosted"]
            == result["direct"]["hosted"]
        )
        assert len(result["throughProxy"]["hosted"]) == 1
        settings = json.loads((root / "config-proxy-profile" / "settings.json").read_text())
        assert settings["network"] == {
            "mode": "direct",
            "bypass": "127.0.0.1",
            "proxy": addr,
            "ca_bundle": certificate,
        }
        assert global_cfg.read_bytes() == original
        assert not list(root.glob("scenario-*.keychain*"))


@test
def lfs_publish_migrate_and_checkout():
    import hashlib

    if not env.get("GITAA_TEST_LFS"):
        raise Skip("需要 git-lfs")
    origin = root / "lfs.git"
    git(root, "init", "--bare", "-qb", "main", str(origin))
    p = init("largefiles")
    git(p, "remote", "add", "origin", str(origin))
    git(p, "push", "-qu", "origin", "main")
    payload = bytes(range(256)) * 4096 + b"\x00Gitaa asset\n"
    name = "模型 01.bin"
    asset = p / name
    asset.write_bytes(payload)
    sub_asset = p / "files" / "copy.bin"
    sub_asset.parent.mkdir()
    sub_asset.write_bytes(b"nested" + payload[:3200])
    (p / ".gitattributes").write_text("*.md text eol=lf\n")
    commit(p, "add binary")
    initial = git(p, "rev-parse", "HEAD")
    d = hashlib.sha256(payload).hexdigest()

    def lfs(n, *replies, **options):
        return act("lfs", panel("Git LFS", action=n, **options), *replies)

    migrate = {"title": "迁移大文件"}
    run("lfs-no-rewrite", p, [lfs(0), lfs(17, {"title": "迁移大文件", "answer": 1}, file="*.bin")])
    assert git(p, "rev-parse", "HEAD") == initial
    run(
        "lfs-stale",
        p,
        [
            act(
                "lfs",
                panel("Git LFS", action=17, file="*.bin"),
                {"title": "迁移大文件", "rewrite": str(asset), "contents": "updated during approval"},
                error="确认期间仓库内容或引用已变化",
            )
        ],
    )
    assert git(p, "rev-parse", "HEAD") == initial and asset.read_text() == "updated during approval"
    asset.write_bytes(payload)
    run("lfs-import", p, [lfs(17, migrate, file="*.bin"), lfs(8, remote="origin")])
    assert git(p, "rev-parse", "HEAD") != initial
    pointer = git(p, "show", "HEAD:" + name)
    assert "oid sha256:" + d in pointer
    assert asset.read_bytes() == payload
    assert (origin / "lfs/objects" / d[:2] / d[2:4] / d).read_bytes() == payload
    run("lfs-export", p, [lfs(18, migrate, file="*.bin")])
    assert subprocess.check_output(["git", "show", "HEAD:" + name], cwd=p, env=env) == payload
    assert asset.read_bytes() == payload
    run("lfs-publish", p, [lfs(17, migrate, file="*.bin"), act("push", panel("推送"))])
    assert git(origin, "show", "main:" + name) == pointer
    assert git(origin, "show", "main:.gitattributes").startswith("*.md text eol=lf\n")
    assert git(p, "check-attr", "filter", "--", "files/copy.bin").endswith("filter: lfs")
    assert asset.read_bytes() == payload and sub_asset.read_bytes() == b"nested" + payload[:3200]
    peer = root / "lfs-copy"
    git(root, "clone", "-qn", str(origin), str(peer))
    run("lfs-receiver", peer, [lfs(0), lfs(6, remote="origin")])
    assert (peer / ".git/lfs/objects" / d[:2] / d[2:4] / d).read_bytes() == payload
    subprocess.run(
        ["git", "checkout", "-q", "HEAD", "--", "."],
        cwd=peer,
        env={**env, "GIT_LFS_SKIP_SMUDGE": "1"},
        check=True,
    )
    assert (peer / name).read_text().strip() == pointer
    result = run(
        "lfs-verify",
        peer,
        [lfs(9), show("first"), lfs(7, remote="origin"), lfs(13, {"title": "Git LFS"}), show("second")],
    )
    assert (peer / name).read_bytes() == payload, (
        git(peer, "status", "--porcelain"),
        (peer / ".gitattributes").read_text(),
        (peer / name).read_bytes()[:150],
        git(peer, "check-attr", "-a", "--", name),
        result["second"]["commands"][-3:],
    )
    assert (peer / "files/copy.bin").read_bytes() == sub_asset.read_bytes()
    assert not git(peer, "status", "--porcelain")


@test
def authenticated_lfs_locking_on_selected_remote():
    from provider import local_provider

    if not env.get("GITAA_TEST_LFS"):
        raise Skip("需要 git-lfs")
    p = init("lfs-locking")
    with local_provider(root / "lock-service") as server:
        server.lock = None
        server.lock_file = "README.md"
        server.login = "tester:local-lfs-token"
        git(p, "remote", "add", "origin", str(root / "unused.git"))
        git(p, "remote", "add", "assets", server.base + "/team/sub/tool.git")
        auth = panel(
            "账户授权", user="tester", server=server.base, assign=True, token="local-lfs-token"
        )

        def lfs(n, *replies):
            return act(
                "lfs", panel("Git LFS", action=n, file=server.lock_file, remote="assets"), *replies
            )

        r = run(
            "locks",
            p,
            [
                {"temporaryKeychain": True},
                act("accounts", panel("托管账户", provider=1), auth),
                lfs(0),
                lfs(10),
                lfs(12, {"title": "Git LFS"}),
                show("owned"),
                lfs(11),
                show("unlocked"),
            ],
            extra_env=server.env,
        )
        assert not list(root.glob("scenario-*.keychain*"))
        assert server.lock is None and server.calls.count(("POST", "locks")) == 1
        assert ("GET", "locks") in server.calls and ("POST", "locks/17/unlock") in server.calls
        assert "local-lfs-token" not in str(r)
        assert not git(p, "status", "--porcelain")


@test
def mercurial_remote_and_selected_files():
    if not env.get("GITAA_TEST_HG"):
        raise Skip("需要 Mercurial")

    def hg(cwd, *args):
        result = subprocess.run(
            [env["GITAA_TEST_HG"], *args],
            check=False,
            text=True,
            env=env,
            cwd=cwd,
            capture_output=True,
            timeout=18,
        )
        assert result.returncode == 0, result.stderr
        return result.stdout.strip()

    remote = root / "hg-upstream"
    checkout = root / "hg-selected"
    mirror = root / "hg-push-only"
    for path in (remote, checkout, mirror):
        hg(root, "init", str(path))
    (checkout / "甲.txt").write_text("first\n")
    (checkout / "乙.md").write_text("later\n")
    base = [{"title": "管理远程仓库", "values": ["default", str(remote)]}]
    r = run(
        "hg-selected",
        checkout,
        [
            "status",
            {"list": "pending", "file": "甲.txt"},
            "stage",
            show("selection"),
            act("remotes", *base),
            {"fields": {"draft": "第一份", "commitPush": True}, "cmd": "commit"},
            show("pushed"),
        ],
    )
    assert r["pushed"]["pending"] == 1
    assert hg(remote, "manifest", "-r", "tip") == "甲.txt"
    assert hg(checkout, "status") == "? 乙.md"
    hg(remote, "update", "-q", "tip")
    (remote / "甲.txt").write_text("from upstream\n")
    hg(remote, "commit", "-m", "upstream")
    run(
        "hg-pull",
        checkout,
        [
            act("pull", panel("拉取", update=True)),
            act("remotes", {"title": "管理远程仓库", "values": ["default-push", str(mirror)]}),
            "status",
            "stageAll",
            {"fields": {"draft": "第二份", "commitPush": False}, "cmd": "commit"},
            act("push", panel("推送")),
        ],
    )
    assert (checkout / "甲.txt").read_text() == "from upstream\n"
    assert hg(remote, "log", "-r", "tip", "-T", "{desc}") == "upstream"
    assert hg(mirror, "log", "-r", "tip", "-T", "{desc}") == "第二份"
    assert not hg(checkout, "status")


@test
def mercurial_interactive_history_and_recovery():
    if not env.get("GITAA_TEST_HG"):
        raise Skip("需要 Mercurial")
    p = root / "hg-history"
    p.mkdir()

    def hg(*args):
        return subprocess.check_output(
            [env["GITAA_TEST_HG"], *args], cwd=p, env=env, text=True, timeout=15
        ).strip()

    hg("init")
    for i in range(4):
        name = f"内容{i}.txt"
        (p / name).write_text(f"paragraph {i}\n")
        hg("add", name)
        hg("commit", "-m", f"v{i}")

    run(
        "hg-roll",
        p,
        [act("interactive", panel("交互式变基", custom="1")), show("rolled")],
        editors={"--edit-message": dict(panel("交互式变基", action1=4), capture="plan")},
    )
    assert hg("log", "-T", "{desc}\n") == "v3\nv1\nv0"
    assert hg("cat", "-r", "1", "内容2.txt") == "paragraph 2"
    tip = hg("log", "-r", ".", "-T", "{node}")
    r = run(
        "hg-stop",
        p,
        [
            act("interactive", panel("交互式变基", custom="1")),
            show("editing"),
            {"menuEnabled": {"continue": True, "abort": True, "skip": False}},
            act("abort", {"title": "终止仓库操作"}),
            show("restored"),
        ],
        editors={"--edit-message": panel("交互式变基", action0=2)},
    )
    assert r["editing"]["operation"] == "histedit" and not r["restored"]["operation"]
    assert hg("log", "-r", ".", "-T", "{node}") == tip and not hg("status")
    run(
        "hg-edit",
        p,
        [act("interactive", panel("交互式变基", custom="1")), show("editing")],
        editors={"--edit-message": panel("交互式变基", action0=2)},
    )
    (p / "内容1.txt").write_text("edited after stop\n")
    resumed = run(
        "hg-resume",
        p,
        [show("before"), "continue", show("done")],
        editors={"--edit-message": panel("提交说明", content="重新编辑提交")},
    )
    assert resumed["before"]["operation"] == "histedit" and not resumed["done"]["operation"]
    assert hg("log", "-T", "{desc}\n") == "v3\n重新编辑提交\nv0"
    assert hg("cat", "-r", ".^", "内容1.txt") == "edited after stop"
    run("hg-backout", p, [act("revert", panel("反向提交", target=".", reason="撤销末尾提交"))])
    assert hg("log", "-r", ".", "-T", "{desc}") == "撤销末尾提交"
    assert not (p / "内容3.txt").exists() and not hg("status")


@test
def bisect_continue_keeps_current_search():
    p = init("git-bisect")
    for i in range(1, 5):
        (p / "trace").write_text(str(i))
        commit(p, f"version {i}")
    orig = git(p, "rev-parse", "HEAD")
    start = git(p, "rev-parse", "HEAD~4")
    r = run(
        "git-bisect",
        p,
        [
            act("bisect", panel("二分查找", good=start)),
            show("first"),
            {"menuEnabled": {"skip": True, "continue": True, "abort": True}},
            act("continue", dict(panel("二分查找"), cancel=True)),
            show("cancelled"),
            act("continue", panel("二分查找", action=0)),
            show("second"),
            act("continue", panel("二分查找", action=1), {"title": "二分查找"}),
            act("bisect", panel("二分查找", action=3), {"title": "二分查找"}),
            show("completed"),
            act("abort", {"title": "终止仓库操作"}),
            show("final"),
        ],
    )
    assert all(r[k]["operation"] == "bisect" for k in ("first", "cancelled", "second", "completed"))
    assert r["first"]["head"] == r["cancelled"]["head"] == git(p, "rev-parse", "HEAD~2")
    assert r["second"]["head"] == git(p, "rev-parse", "HEAD~1")
    assert not r["final"]["operation"] and git(p, "rev-parse", "HEAD") == orig


@test
def mercurial_bisect():
    if not env.get("GITAA_TEST_HG"):
        raise Skip("需要 Mercurial")
    p = root / "hg-bisect"
    p.mkdir()

    def hg(*args):
        return subprocess.check_output(
            [env["GITAA_TEST_HG"], *args], cwd=p, env=env, text=True, timeout=15
        ).strip()

    hg("init")
    for i in range(5):
        (p / "stage").write_text(str(i))
        hg("commit", "-A", "-m", f"version {i}")
    r = run(
        "hg-bisect",
        p,
        [
            act("bisect", panel("二分查找", good="0")),
            show("first"),
            {"menuEnabled": {"skip": True, "continue": True, "abort": True}},
            act("continue", panel("二分查找", action=0)),
            show("second"),
            act("continue", panel("二分查找", action=1), {"title": "二分查找"}),
            act("bisect", panel("二分查找", action=3), {"title": "二分查找"}),
            act("bisect", panel("二分查找", action=4)),
            show("final"),
        ],
    )
    assert r["first"]["operation"] == r["second"]["operation"] == "bisect"
    assert r["first"]["head"] == hg("log", "-r", "2", "-T", "{node}")
    assert r["second"]["head"] == hg("log", "-r", "3", "-T", "{node}")
    assert not r["final"]["operation"] and hg("log", "-r", ".", "-T", "{rev}") == "3"
    assert not (p / ".hg/bisect.state").exists()


@test
def checkout_picker_live():
    p = init("checkout-picker")
    (p / "a.txt").write_text("first\n")
    (p / "b.txt").write_text("second\n")
    commit(p, "create the two new files")
    chosen = git(p, "rev-parse", "HEAD")
    git(p, "tag", "sample-v1")
    (p / "b.txt").write_text("second\nmoved\n")
    commit(p, "update the second file")
    git(p, "update-ref", "refs/remotes/origin/topic", chosen)
    git(p, "remote", "add", "origin", str(root / "tracking-origin"))
    live = {
        "title": "检出",
        "live": [
            {"waitFor": {"state": "1 个变更文件", "path": "b.txt"}, "capture": "checkout"},
            {"select": "logTable", "at": 1},
            {
                "waitFor": {"state": "2 个变更文件", "path": "a.txt", "commit": chosen},
                "select": "files",
                "at": 1,
            },
            {"waitFor": {"path": "b.txt"}, "set": {"checkoutMode": 1}, "action": "checkoutMode"},
            {"set": {"local": "review/earlier"}, "capture": "create", "accept": True},
        ],
    }
    r = run("checkout-picker", p, [act("checkout", live), show("created")])
    assert r["created"]["head"] == chosen and r["created"]["branch"] == "review/earlier"
    assert (p / "b.txt").read_text() == "second\n"
    follow = {
        "title": "检出",
        "live": [
            {"waitFor": {"state": "变更文件"}, "set": {"ref": 3}, "action": "ref"},
            {
                "waitFor": {"state": "2 个变更文件", "commit": "origin/topic", "local": "topic"},
                "capture": "track",
                "accept": True,
            },
        ],
    }
    b = run("checkout-tracked", p, [act("checkout", follow), show("tracked")])
    assert b["tracked"]["head"] == chosen and b["tracked"]["branch"] == "topic"
    assert (
        git(p, "rev-parse", "--symbolic-full-name", "topic@{upstream}") == "refs/remotes/origin/topic"
    )
    go_tag = {
        "title": "检出",
        "live": [
            {"waitFor": {"state": "变更文件"}, "set": {"ref": 5}, "action": "ref"},
            {"waitFor": {"state": "变更文件", "commit": "refs/tags/sample-v1"}, "accept": True},
        ],
    }
    r = run("checkout-tag", p, [act("checkout", go_tag), show("tag")])
    assert r["tag"]["head"] == chosen and git(p, "branch", "--show-current") == ""


@test
def oversized_diff_table_and_whole_file_staging():
    p = init("large-attachments")
    source = p / "大型列表.tsv"
    source.write_text(
        "".join(f"{i:06d}\t列表里的第一条记录  abc\t中文\tEnglish {i:06d} OK\n" for i in range(158000))
    )
    (p / "minified.txt").write_bytes(b"a" * (13 * 1024 * 1024))
    (p / "binary.dat").write_bytes(b"zero\0" + bytes(range(256)) * 32000)
    (p / "small.txt").write_text("one\ntwo\n")
    r = run(
        "large-files",
        p,
        [
            "status",
            {"list": "pending", "file": source.name},
            select("diff", 148100),
            shot("bottom"),
            {"menuEnabled": {"applyLines": False, "applyHunk": False, "stage": True}},
            {"list": "pending", "file": "binary.dat"},
            show("binary"),
            {"list": "pending", "file": "minified.txt"},
            show("long"),
            {"list": "pending", "file": "small.txt"},
            select("diff", 1),
            show("small"),
            {"menuEnabled": {"applyLines": True}},
            "stageAll",
            show("all"),
        ],
    )
    bottom = r["bottom"]
    assert bottom["diffView"]["count"] > 148100 and bottom["diffRows"] == [148100]
    assert all(r[k]["truncated"] and not r[k]["canPatch"] for k in ("bottom", "long"))
    assert r["binary"]["binary"] and not r["binary"]["canPatch"]
    assert r["small"]["canPatch"] and r["small"]["diff"] == 2
    assert r["all"]["pending"] == 0 and r["all"]["staged"] == 4
    for name in [source.name, "minified.txt", "binary.dat", "small.txt"]:
        assert git(p, "rev-parse", ":" + name) == git(p, "hash-object", "--", name)


@test
def enterprise_hosting_roundtrips():
    import base64

    from provider import local_provider

    for idx, label, scope, suffix, name in [
        (4, "github-enterprise", "TEAM", "/TEAM/client.git", "TEAM/client"),
        (5, "bitbucket-server", "TEAM", "/scm/TEAM/client.git", "client"),
        (3, "azure-devops", "Dev Team", "/Dev%20Team/_git/client", "client"),
    ]:
        p = init(label)
        with local_provider(root / ("https-" + label)) as server:
            base = server.base
            remote = base + suffix
            git(p, "remote", "add", "origin", remote)
            server.expected_auth = "Bearer local-key"
            title = "修正分支"
            pull = {"title": title, "description": "第二行"}
            project = {"name": "new-repo", "description": "描述"}
            if idx == 4:
                pr_url = base + "/TEAM/client/pull/12"
                new_url = base + "/TEAM/new-repo"
                api = "/git/api/v3"
                server.routes = {
                    ("GET", api + "/user/orgs?per_page=100&page=1"): (None, [{"login": scope}]),
                    ("GET", api + "/orgs/TEAM/repos?per_page=100&page=1"): (
                        None,
                        [{"full_name": name, "clone_url": remote}],
                    ),
                    ("POST", api + "/repos/TEAM/client/pulls"): (
                        {"head": "feature/修正", "base": "main", "title": title, "body": "第二行"},
                        {"html_url": pr_url},
                    ),
                    ("POST", api + "/orgs/TEAM/repos"): (
                        {**project, "private": True},
                        {"html_url": new_url},
                    ),
                }
            elif idx == 5:
                api = "/git/rest/api/1.0/projects"
                pr_url = base + "/projects/TEAM/repos/client/pull-requests/12"
                new_url = base + "/projects/TEAM/repos/new-repo"
                loc = {"slug": "client", "project": {"key": scope}}
                pull["fromRef"] = {"id": "refs/heads/feature/修正", "repository": loc}
                pull["toRef"] = {"id": "refs/heads/main", "repository": loc}
                row = {"name": name, "links": {"clone": [{"name": "http", "href": remote}]}}
                server.routes = {
                    ("GET", api + "?limit=100&start=0"): (None, {"values": [{"key": scope}]}),
                    ("GET", api + "/TEAM/repos?limit=100&start=0"): (
                        None,
                        {"values": [row], "isLastPage": False, "nextPageStart": 7},
                    ),
                    ("GET", api + "/TEAM/repos?limit=100&start=7"): (
                        None,
                        {"values": [row], "isLastPage": True},
                    ),
                    ("POST", api + "/TEAM/repos/client/pull-requests"): (
                        pull,
                        {"links": {"self": [{"href": pr_url}]}},
                    ),
                    ("POST", api + "/TEAM/repos"): (
                        {**project, "scmId": "git", "forkable": True, "public": False},
                        {"links": {"self": [{"href": new_url}]}},
                    ),
                }
            else:
                server.expected_auth = "Basic " + base64.b64encode(b"tester:local-key").decode()
                api = "/git/Dev%20Team/_apis/git/repositories"
                pr_url = remote + "/pullrequest/12"
                new_url = base + "/Dev%20Team/_git/new-repo"
                pull["sourceRefName"] = "refs/heads/feature/修正"
                pull["targetRefName"] = "refs/heads/main"
                server.routes = {
                    ("GET", "/git/_apis/projects?$top=100&$skip=0&api-version=7.1"): (
                        None,
                        {"value": [{"name": scope}]},
                    ),
                    ("GET", api + "?api-version=7.1"): (
                        None,
                        {"value": [{"name": name, "remoteUrl": remote}]},
                    ),
                    ("POST", api + "/client/pullrequests?api-version=7.1"): (
                        pull,
                        {"pullRequestId": 12},
                    ),
                    ("POST", api + "?api-version=7.1"): ({"name": "new-repo"}, {"webUrl": new_url}),
                }
            r = run(
                label,
                p,
                [
                    {"temporaryKeychain": True},
                    act(
                        "accounts",
                        panel("托管账户", provider=idx),
                        panel(
                            "账户授权",
                            server=base,
                            user="tester",
                            scope=scope,
                            token="local-key",
                            assign=True,
                        ),
                    ),
                    act(
                        "pr",
                        panel(
                            "创建拉取请求",
                            **{"from": "feature/修正", "to": "main", "title": title, "body": "第二行"},
                        ),
                    ),
                    "remote",
                    show("initial"),
                    act("browseScope", panel("浏览组织与项目", pick=1 if idx == 4 else 0)),
                    show("chosen"),
                    act("newRemote", panel("创建远程仓库", name="new-repo", desc="描述")),
                    act(
                        "accounts", panel("托管账户", action=4), {"title": "移除托管账户", "answer": 0}
                    ),
                    show("removed"),
                ],
                extra_env=server.env,
            )
            assert r["initial"]["hosted"] == r["chosen"]["hosted"] == [[name, remote]]
            assert r["removed"]["accounts"] == 0 and "local-key" not in str(r)
            assert [json.loads(x) for x in (out / label / "links.jsonl").read_text().splitlines()] == [
                pr_url,
                new_url,
            ]
            assert {(method, path.partition("?")[0]) for method, path in server.routes} == set(
                server.calls
            ), server.calls
            assert sum(method == "POST" for method, _ in server.calls) == 2
            if idx == 5:
                assert server.calls.count(("GET", api + "/TEAM/repos")) >= 4, server.calls


@test
def signed_object_reports():
    p = init("reports")
    original = git(p, "rev-parse", "HEAD")
    key = root / "key with space"
    subprocess.run(
        ["/usr/bin/ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", key], env=env, check=True
    )
    trusted = root / "allowed signers"
    trusted.write_text("test@example.invalid " + key.with_suffix(".pub").read_text())
    git(p, "config", "gpg.format", "ssh")
    git(p, "config", "gpg.ssh.allowedSignersFile", str(trusted))
    git(p, "config", "user.signingkey", str(key))
    git(p, "tag", "plain")
    git(p, "commit", "-S", "-m", "with signature", "--allow-empty")
    head = git(p, "rev-parse", "HEAD")

    def report(cmd, title, *parts):
        return act(cmd, {"title": title, "reportContains": list(parts)})

    run(
        "signed-reports",
        p,
        [
            "history",
            select("log", 1),
            {"menu": "log", "includes": ["verifyCommit"]},
            report("verifyCommit", "验证提交签名", "签名未通过验证", original),
            select("log", 0),
            report("verifyCommit", "验证提交签名", "Git 签名验证通过", "test@example.invalid", head),
            act("tag", panel("创建标签", name="release", at=head, sign=True, message="签名说明")),
            {"expand": "标签"},
            {
                "nav": "plain",
                "context": True,
                "menu": "nav",
                "excludes": ["nav.verifyTag"],
                "includes": ["nav.info"],
                **report("nav.info", "标签详情", "轻量标签", original),
            },
            {
                "nav": "release",
                "context": True,
                "menu": "nav",
                "includes": ["nav.verifyTag"],
                **report("nav.info", "标签详情", "标签对象", "签名说明", head, "BEGIN SSH SIGNATURE"),
            },
            {
                "nav": "release",
                "context": True,
                **report(
                    "nav.verifyTag",
                    "验证标签签名",
                    "Git 签名验证通过",
                    "标签对象",
                    "test@example.invalid",
                ),
            },
        ],
    )
    tag = git(p, "rev-parse", "refs/tags/release")
    assert tag != head and git(p, "rev-parse", "release^{}") == head
    trusted.write_text("")
    run(
        "untrusted-reports",
        p,
        [
            "history",
            select("log", 0),
            report("verifyCommit", "验证提交签名", "签名未通过验证", head),
            {"expand": "标签"},
            {
                "nav": "release",
                "context": True,
                **report("nav.verifyTag", "验证标签签名", "签名未通过验证", tag),
            },
        ],
    )


@test
def openpgp_git_and_mercurial():
    if not env.get("GITAA_TEST_HG") or not env.get("GITAA_TEST_GPG"):
        raise Skip("需要 Mercurial 和 GnuPG")
    gpg = Path(env["GITAA_TEST_GPG"]).absolute()
    hg = env["GITAA_TEST_HG"]
    gpgconf = gpg.with_name("gpgconf")
    agent = gpg.with_name("gpg-agent")
    with tempfile.TemporaryDirectory(prefix="gitaa-keys-") as tmp:
        ring = Path(tmp)
        extra = {"GNUPGHOME": str(ring), "GPG_AGENT_INFO": ""}
        key_env = {**env, **extra}
        (ring / "common.conf").touch()
        (ring / "gpg.conf").write_text(
            f"agent-program {agent}\nno-auto-key-locate\nno-auto-key-retrieve\n"
        )
        try:
            subprocess.run(
                [
                    gpg,
                    "--batch",
                    "--passphrase",
                    "",
                    "--pinentry-mode",
                    "loopback",
                    "--quick-gen-key",
                    "Gitaa OpenPGP <test@example.invalid>",
                    "ed25519",
                    "sign",
                    "1d",
                ],
                env=key_env,
                check=True,
                timeout=30,
                capture_output=True,
            )
            keys = subprocess.check_output(
                [gpg, "--batch", "--with-colons", "--list-secret-keys"],
                env=key_env,
                text=True,
                stderr=subprocess.PIPE,
            )
            fingerprint = next(
                line.split(":")[9] for line in keys.splitlines() if line.startswith("fpr:")
            )
            p = init("signed-git")
            (p / "changes").write_text("签名内容")
            settings = {"paths": {"gpg": str(gpg), "hg": hg}}
            report = {"title": "验证提交签名", "reportContains": ["Git 签名验证通过", "Gitaa OpenPGP"]}
            run(
                "signed-gpg",
                p,
                [
                    act("signingKey", panel("选择 OpenPGP 签名密钥", key=0, sign=True)),
                    act(
                        "repoSettings",
                        {
                            "title": "仓库设置",
                            "interactions": [
                                {"expect": {"signkey": fingerprint, "signDefault": True, "format": 0}}
                            ],
                            "cancel": True,
                        },
                    ),
                    "status",
                    "stageAll",
                    {"fields": {"draft": "OpenPGP 提交"}, "cmd": "commit"},
                    "history",
                    select("log", 0),
                    act("verifyCommit", report),
                ],
                settings=settings,
                extra_env=extra,
            )
            assert git(p, "config", "--local", "user.signingkey") == fingerprint
            result = subprocess.run(
                ["/usr/bin/git", "-c", f"gpg.program={gpg}", "verify-commit", "HEAD"],
                cwd=p,
                env=key_env,
                capture_output=True,
                check=True,
            )
            assert b"Gitaa OpenPGP" in result.stderr

            def mercurial(*args):
                return subprocess.check_output([hg, *args], cwd=q, env=key_env, text=True).strip()

            custom_tool = root / "test Gitaa's gpg"
            custom_tool.symlink_to(gpg)
            settings["paths"]["gpg"] = str(custom_tool)
            q = root / "signed-hg"
            q.mkdir()
            mercurial("init")
            (q / "readme").write_text("initial")
            mercurial("add", "readme")
            mercurial("commit", "-m", "首次提交")
            oid = mercurial("log", "-r", ".", "-T", "{node}")
            steps = [
                "history",
                select("log", 0),
                act(
                    "verifyCommit",
                    {"title": "验证提交签名", "reportContains": ["no valid signature", oid[:12]]},
                ),
                act(
                    "hg",
                    panel("Mercurial", action=15, rev=oid),
                    panel("签署 Mercurial 修订", scope=0, msg="共享签名"),
                ),
                "history",
                select("log", 1),
                act(
                    "verifyCommit",
                    {
                        "title": "验证提交签名",
                        "reportContains": ["is signed by", "Gitaa OpenPGP", oid[:12]],
                    },
                ),
                act(
                    "hg", panel("Mercurial", action=15, rev="."), panel("签署 Mercurial 修订", scope=1)
                ),
                "history",
                select("log", 0),
                act(
                    "verifyCommit",
                    {"title": "验证提交签名", "reportContains": ["is signed by", "Gitaa OpenPGP"]},
                ),
            ]
            run("signed-hg", q, steps, settings=settings, extra_env=extra)
            assert mercurial("log", "-r", ".", "-T", "{desc}") == "共享签名"
            assert not mercurial("status")
            assert (q / ".hgsigs").read_text().startswith(oid + " ")
            assert (q / ".hg" / "localsigs").is_file()
            text = mercurial(
                "--config", "extensions.gpg=", "--config", f"gpg.cmd='{gpg}'", "sigcheck", oid
            )
            assert "Gitaa OpenPGP" in text
        finally:
            subprocess.run([gpgconf, "--kill", "gpg-agent"], env=key_env, check=True, timeout=8)


@test
def inherited_git_variables_do_not_cross_worktrees():
    p, other = init("selected-worktree"), init("caller-worktree")
    (p / "to-commit").write_text("selected only")
    (other / "note").write_text("keep staged")
    git(other, "add", "note")
    (other / "note").write_text("and keep this unstaged")
    git(other, "config", "user.name", "Different author")
    home = other / ".git"
    before = {f: f.read_bytes() for f in other.rglob("*") if f.is_file()}
    overrides = {
        "GIT_CONFIG": str(home / "config"),
        "GIT_DIR": str(home),
        "GIT_WORK_TREE": str(other),
        "GIT_COMMON_DIR": str(home),
        "GIT_INDEX_FILE": str(home / "index"),
        "GIT_OBJECT_DIRECTORY": str(home / "objects"),
        "GIT_SHALLOW_FILE": str(home / "shallow"),
        "GIT_PREFIX": "other/",
    }
    run(
        "inherited",
        p,
        [
            act("repoSettings", {"title": "仓库设置", "fields": {"user": "Selected author"}}),
            "status",
            "stageAll",
            {"fields": {"draft": "only here"}, "cmd": "commit"},
        ],
        extra_env=overrides,
    )
    assert git(p, "config", "--local", "user.name") == "Selected author"
    assert git(p, "show", "HEAD:to-commit") == "selected only"
    assert {f: f.read_bytes() for f in other.rglob("*") if f.is_file()} == before


@test
def liquid_glass_material_and_expand_diff():
    p = init("glass-demo")
    git(p, "branch", "feature/glass")
    git(p, "branch", "docs")
    (p / "README.md").write_text("# Gitaa\nfn main() {\n    let glass = \"macOS 27\";\n}\n")
    commit(p, "实现 macOS 27 液态玻璃界面")
    (p / "README.md").write_text("# Gitaa\nfn main() {\n    let glass = \"Liquid Glass\";\n}\n")
    r = run(
        "glass",
        p,
        [
            {**shot("standard"), "checkBackdrop": "standard"},
            "glass:clear",
            {**shot("clear"), "checkBackdrop": "clear"},
            {"resize": [1100, 720]},
            "toggleSidebar",
            {"checkBackdrop": "clear"},
            "toggleSidebar",
            "status",
            {"checkBackdrop": "clear"},
            "history",
            "glass:solid",
            {**shot("solid"), "checkBackdrop": "solid"},
            "theme:dark",
            "glass:standard",
            {**shot("dark-standard"), "checkBackdrop": "standard"},
            {"fields": {"navFilter": "glass"}, "cmd": "navFilter"},
            show("filtered"),
            "clearNav",
            "expand",
            {**shot("expanded"), "checkBackdrop": "standard"},
            "expand",
            show("restored"),
        ],
        config="glass",
    )
    assert r["standard"]["material"] == "standard"
    assert r["clear"]["material"] == "clear"
    assert r["solid"]["material"] == "solid"
    assert r["dark-standard"]["material"] == "standard" and r["dark-standard"]["theme"] == "dark"
    assert "glass" in r["filtered"]["nav"] and "docs" not in r["filtered"]["nav"]
    assert r["expanded"]["fullDiff"] is True and "log" not in r["expanded"]["frames"]
    assert r["restored"]["fullDiff"] is False and "log" in r["restored"]["frames"]
    reopened = run("glass-reopen", None, [show("persisted")], config="glass")["persisted"]
    assert reopened["material"] == "standard" and reopened["theme"] == "dark"


@test
def github_release_update_check_and_download():
    import hashlib
    import ssl
    import threading
    from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

    p = init("updater")
    payload = b"PK\x05\x06" + b"\x00" * 18 + b"gitaa-update-payload"
    good_sha = hashlib.sha256(payload).hexdigest()
    state = {"tag": "v9.9.9", "digest": f"sha256:{good_sha}"}

    cert_dir = root / "update-tls"
    cert_dir.mkdir()
    cert, key, conf = cert_dir / "cert.pem", cert_dir / "key.pem", cert_dir / "openssl.cnf"
    conf.write_text(
        "[req]\ndistinguished_name=dn\nx509_extensions=ext\nprompt=no\n"
        "[dn]\nCN=127.0.0.1\n[ext]\nsubjectAltName=IP:127.0.0.1\n"
    )
    subprocess.run(
        [
            "openssl",
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-days",
            "1",
            "-config",
            conf,
            "-keyout",
            key,
            "-out",
            cert,
        ],
        check=True,
        capture_output=True,
    )

    class ReleaseHandler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_GET(self):
            base = f"https://127.0.0.1:{self.server.server_port}"
            if self.path == "/repos/imal1/Gitaa/releases/latest":
                if status := state.get("status"):
                    self.send_response(status)
                    self.end_headers()
                    self.wfile.write(b'{"message":"API rate limit exceeded"}')
                    return
                body = json.dumps(
                    {
                        "tag_name": state["tag"],
                        "name": f"Gitaa {state['tag']}",
                        "body": "## 更新说明\n- macOS 27 液态玻璃界面\n- 支持 GitHub Release 自动检测",
                        "html_url": f"{base}/releases/tag/{state['tag']}",
                        "published_at": "2026-12-28T12:00:00Z",
                        "draft": False,
                        "assets": [
                            {
                                "name": "Gitaa-arm64.zip",
                                "size": len(payload),
                                "digest": state["digest"],
                                "browser_download_url": f"{base}/download/Gitaa-arm64.zip",
                            }
                        ],
                    }
                ).encode()
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)
            elif self.path == "/download/Gitaa-arm64.zip":
                self.send_response(200)
                self.send_header("Content-Type", "application/zip")
                self.send_header("Content-Length", str(len(payload)))
                self.end_headers()
                self.wfile.write(payload)
            else:
                self.send_response(404)
                self.end_headers()

    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.load_cert_chain(cert, key)
    dest_zip = root / "Gitaa-v9.9.9-arm64.zip"
    bad_zip = root / "Gitaa-bad.zip"
    with ThreadingHTTPServer(("127.0.0.1", 0), ReleaseHandler) as srv:
        srv.socket = ctx.wrap_socket(srv.socket, server_side=True)
        worker = threading.Thread(target=srv.serve_forever, daemon=True)
        worker.start()
        try:
            endpoint = f"https://127.0.0.1:{srv.server_port}/repos/imal1/Gitaa/releases/latest"
            extra = {
                "GITAA_UPDATE_URL": endpoint,
                "CURL_CA_BUNDLE": str(cert),
                "NO_PROXY": "127.0.0.1",
                "no_proxy": "127.0.0.1",
            }
            # 1) Newer version -> download & verify SHA-256 -> ready dialog ("好" = answer 1)
            run(
                "update-download",
                p,
                [
                    act(
                        "checkUpdate",
                        {"title": "发现新版本 Gitaa v9.9.9", "answer": 0},
                        {"title": "保存更新包", "path": str(dest_zip)},
                        {"title": "更新包已就绪", "answer": 1},
                    ),
                    show("done"),
                ],
                extra_env=extra,
            )
            assert dest_zip.read_bytes() == payload

            # 2) Skip version persists in settings.json
            run(
                "update-skip",
                p,
                [act("checkUpdate", {"title": "发现新版本 Gitaa v9.9.9", "answer": 2})],
                config="update-skip",
                extra_env=extra,
            )
            saved = json.loads((root / "config-update-skip" / "settings.json").read_text())
            assert saved["skipped_version"] == "9.9.9"

            # 3) Tampered SHA-256 digest is rejected and does not create target file
            state["digest"] = "sha256:" + "0" * 64
            run(
                "update-bad-sha",
                p,
                [
                    act(
                        "checkUpdate",
                        {"title": "发现新版本 Gitaa v9.9.9", "answer": 0},
                        {"title": "保存更新包", "path": str(bad_zip)},
                        error="SHA-256",
                    )
                ],
                extra_env=extra,
            )
            assert not bad_zip.exists()

            # 4) Current version -> up-to-date dialog
            import plistlib

            info = Path(__file__).resolve().parents[2] / "resources" / "Info.plist"
            state["tag"] = "v" + plistlib.loads(info.read_bytes())["CFBundleShortVersionString"]
            state["digest"] = f"sha256:{good_sha}"
            run(
                "update-current",
                p,
                [act("checkUpdate", {"title": "已是最新版本", "detailContains": state["tag"]})],
                extra_env=extra,
            )
            # An override endpoint must never trigger a request with GitHub credentials.
            state["tag"] = "broken"
            for status, message in [
                (None, "无法识别"),
                (401, "权限"),
                (403, "上限"),
                (404, "HTTP 404"),
                (429, "上限"),
                (503, "HTTP 503"),
            ]:
                state["status"] = status
                run(
                    f"update-unavailable-{status}",
                    p,
                    [act("checkUpdate", {"title": "无法确认是否有更新", "detailContains": message})],
                    settings={"paths": {"gh": "/usr/bin/false"}},
                    extra_env=extra,
                )
        finally:
            srv.shutdown()
            worker.join(timeout=4)


@test
def ai_commit_generation():
    import threading
    from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

    p = init("ai-commit")
    before = git(p, "rev-parse", "HEAD")
    (p / "README.md").write_text('staged text\n含有 "引号" 和 \\ 路径\n')
    (p / "skip.bin").write_bytes(b"not-for-model\0binary")
    (p / "notes.txt").write_text("another staged file\n")
    git(p, "add", ".")
    (p / "README.md").write_text("unstaged text must stay local")
    (p / "untracked.txt").write_text("untracked text must stay local")
    index = git(p, "ls-files", "--stage")
    requests = []
    token = "fake-key-for-local-fixture"
    fields = json.dumps(
        {"type": "feat", "scope": "ui", "summary": "支持多模型生成", "body": "可编辑草稿"}
    )
    outputs = {
        "/v1/chat/completions": {"choices": [{"message": {"content": fields}}]},
        "/other/chat/completions": {"choices": [{"message": {"content": "fix: 切换服务"}}]},
        "/v1/responses": {
            "output": [
                {"type": "reasoning"},
                {"type": "message", "content": [{"type": "output_text", "text": fields}]},
            ],
        },
        "/v1/messages": {"content": [{"type": "text", "text": fields}]},
        "/v1beta/models/demo:generateContent": {
            "candidates": [{"content": {"parts": [{"text": "自定义风格的提交说明"}]}}]
        },
    }

    class Model(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_POST(self):
            body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            requests.append((self.path, self.headers, body))
            data = json.dumps(outputs[self.path]).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

    with ThreadingHTTPServer(("127.0.0.1", 0), Model) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        host = f"http://127.0.0.1:{server.server_port}"
        base = host + "/v1"

        def configure(provider, url=base, **kwargs):
            fields = {f"ai_{k}": v for k, v in kwargs.items()}
            return act(
                "repoSettings",
                dict(
                    panel(
                        "仓库设置",
                        action=5,
                        ai_provider=provider,
                        ai_base=url,
                        ai_model="demo",
                        **fields,
                    ),
                    interactions=[{"event": "action"}],
                ),
            )

        confirm = {
            "title": "AI 生成提交说明",
            "reportContains": [base, "README.md", "notes.txt", "已排除", "skip.bin"],
        }
        replace = {"title": "替换提交说明", "reportContains": ["支持多模型生成"]}
        try:
            results = run(
                "ai-commit",
                p,
                [
                    {"temporaryKeychain": True},
                    "status",
                    {"enabled": {"aiGen": True}, "ax": {"aiGen": "AI 生成提交说明"}},
                    act("aiGen", {"title": "尚未配置模型"}),
                    act(
                        "settings",
                        {
                            "title": "Gitaa 设置",
                            "interactions": [{"event": "aiSettings"}],
                            "cancel": True,
                        },
                        dict(
                            panel("AI 生成", base=base, model="demo", key=token),
                            capture="ai-settings",
                        ),
                        {"title": "Gitaa 设置", "cancel": True},
                    ),
                    act("aiGen", dict(confirm, answer=1)),
                    show("cancelled"),
                    {
                        "press": "aiGen",
                        "dialogs": [dict(confirm, reportContains=["首次", "skip.bin"])],
                    },
                    shot("generated"),
                    {"resize": [950, 710]},
                    shot("narrow"),
                    act(
                        "aiGen",
                        dict(confirm, reportExcludes=["首次"]),
                        dict(replace, answer=1),
                        fields={"draft": "保留原文"},
                    ),
                    show("kept"),
                    configure(1, key=token, template="{type}: {summary}\n\n{body}"),
                    act(
                        "aiGen", dict(confirm, reportContains=["首次", "OpenAI Responses"]), replace
                    ),
                    show("responses"),
                    configure(2, key=token, template="{summary}"),
                    act("aiGen", confirm, replace),
                    show("anthropic"),
                    act(
                        "repoSettings",
                        dict(
                            panel("仓库设置", action=3),
                            interactions=[{"event": "action"}, {"expect": {"action": 3}}],
                            capture="repo-settings-info",
                            cancel=True,
                        ),
                    ),
                    act(
                        "repoSettings",
                        dict(
                            panel(
                                "仓库设置",
                                action=5,
                                ai_provider=3,
                                ai_base=host + "/v1beta",
                                ai_model="demo",
                                ai_key=token,
                                ai_mode=1,
                                ai_prompt="只写标题",
                            ),
                            interactions=[{"event": "action"}, {"event": "ai_mode"}],
                            capture="ai-prompt",
                        ),
                    ),
                    act("aiGen", confirm, {"title": "替换提交说明"}),
                    show("gemini"),
                    configure(0, mode=0, template="", key=token),
                    act("aiGen", confirm, replace),
                    show("local"),
                    configure(0, url=host + "/other"),
                    act(
                        "aiGen",
                        dict(confirm, reportContains=["首次", "/other/chat/completions"]),
                        {"title": "替换提交说明"},
                    ),
                    show("changed"),
                ],
                settings={"material": "solid"},
            )
        finally:
            server.shutdown()
            thread.join(timeout=4)

    assert not results["cancelled"]["draft"]
    assert results["generated"]["draft"] == "feat(ui): 支持多模型生成"
    assert results["kept"]["draft"] == "保留原文"
    assert results["responses"]["draft"] == "feat: 支持多模型生成\n\n可编辑草稿"
    assert results["anthropic"]["draft"] == "支持多模型生成"
    assert results["gemini"]["draft"] == "自定义风格的提交说明"
    assert results["local"]["draft"] == results["generated"]["draft"]
    assert results["changed"]["draft"] == "fix: 切换服务"
    for name in ["generated", "narrow"]:
        frames = results[name]["frames"]
        assert frames["aiGen"][0] + frames["aiGen"][2] < frames["messages"][0]
        assert frames["messages"][0] + frames["messages"][2] < frames["commitOptions"][0]
    assert len(requests) == 7
    assert [path for path, _, _ in requests] == [
        "/v1/chat/completions",
        "/v1/chat/completions",
        "/v1/responses",
        "/v1/messages",
        "/v1beta/models/demo:generateContent",
        "/v1/chat/completions",
        "/other/chat/completions",
    ]
    for _, _, body in requests:
        text = json.dumps(body, ensure_ascii=False)
        assert "staged text" in text and "another staged file" in text and "引号" in text
        assert not any(
            s in text
            for s in ["skip.bin", "not-for-model", "unstaged", "untracked", "保留原文", token]
        )
    assert requests[0][1]["Authorization"] == f"Bearer {token}"
    assert requests[2][2]["store"] is False and "input" in requests[2][2]
    assert requests[3][1]["x-api-key"] == token and requests[3][1]["anthropic-version"]
    assert requests[4][1]["x-goog-api-key"] == token
    assert "只写标题" in requests[4][2]["systemInstruction"]["parts"][0]["text"]
    assert requests[5][1]["Authorization"] == f"Bearer {token}"
    assert all(h not in requests[6][1] for h in ["Authorization", "x-api-key", "x-goog-api-key"])
    saved = (root / "config-ai-commit" / "settings.json").read_text()
    assert token not in saved and "another staged file" not in saved
    assert not json.loads(saved)["ai"]["has_key"]
    assert git(p, "rev-parse", "HEAD") == before and git(p, "ls-files", "--stage") == index
    assert (p / "README.md").read_text() == "unstaged text must stay local"


@test
def ai_commit_guards():
    import threading
    import time
    from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

    p = init("ai-guards")
    other = init("ai-second")
    before = git(p, "rev-parse", "HEAD")
    (p / "skip.bin").write_bytes(b"not-for-model\0binary")
    calls = []
    token = "private-local-test-token"

    class Model(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_POST(self):
            raw = self.rfile.read(int(self.headers["Content-Length"]))
            calls.append((self.headers.get("Authorization"), json.loads(raw)))
            n = len(calls)
            if n == 2:
                (p / "external.txt").write_text("new index\n")
                git(p, "add", "external.txt")
            if n >= 3:
                time.sleep(0.6)
            content = json.dumps({"type": "fix", "summary": "生成结果"})
            data = {"error": token} if n == 1 else {"choices": [{"message": {"content": content}}]}
            self.send_response(413 if n == 1 else 200)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            try:
                self.wfile.write(json.dumps(data).encode())
            except (BrokenPipeError, ConnectionResetError):
                pass  # The cancel button can terminate curl before the reply.

    with ThreadingHTTPServer(("127.0.0.1", 0), Model) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        base = f"http://127.0.0.1:{server.server_port}/v1"
        confirm = {
            "title": "AI 生成提交说明",
            "reportContains": ["64 KiB", "修改上次提交", "已排除", "skip.bin", "large.txt"],
        }
        try:
            run(
                "ai-binary",
                p,
                [
                    "status",
                    {"enabled": {"aiGen": False}},
                    "stageAll",
                    act("aiGen", error="只有二进制"),
                ],
                settings={"ai": {"base_url": base, "model": "demo"}},
            )
            assert not calls
            (p / "large.txt").write_text(("x" * 128 + "\n") * 600 + "last staged line\n")
            git(p, "add", "large.txt")
            result = run(
                "ai-guards",
                p,
                [
                    {"temporaryKeychain": True},
                    "status",
                    act(
                        "repoSettings",
                        dict(
                            panel("仓库设置", action=5, ai_base=base, ai_model="demo", ai_key=token),
                            interactions=[{"event": "action"}],
                        ),
                    ),
                    "amend",
                    act("aiGen", dict(confirm, answer=1)),
                    act("aiGen", confirm, error="HTTP 413"),
                    show("rejected"),
                    act("aiGen", confirm, error="请重新生成"),
                    show("stale"),
                    "refresh",
                    act("aiGen", confirm),
                    {"duringTask": "AI 生成提交说明", "fields": {"draft": "正在编辑"}},
                    show("edited"),
                    act(
                        "aiGen",
                        confirm,
                        {
                            "title": "替换提交说明",
                            "reportContains": ["fix: 生成结果"],
                            "rewrite": str(p / ".git" / "HEAD"),
                            "contents": before + "\n",
                        },
                        error="请重新生成",
                    ),
                    show("moved"),
                    "refresh",
                    act("aiGen", confirm),
                    {"duringTask": "AI 生成提交说明", "press": "aiGen"},
                    show("cancelled"),
                    act("aiGen", confirm),
                    {"duringTask": "AI 生成提交说明", "cmd": "open_path:" + str(other)},
                    show("other"),
                    "prevTab",
                    show("back"),
                ],
            )
            # Cross curl's config-line limit. An @ at a fragment boundary must stay literal.
            large = "@" * (11 * 1024 * 1024)
            (p / "large.txt").write_text(large + "\nlast staged line\n")
            git(p, "add", "large.txt")
            complete = run(
                "ai-large",
                p,
                [
                    {"temporaryKeychain": True},
                    "status",
                    act(
                        "repoSettings",
                        dict(
                            panel("仓库设置", action=5, ai_base=base, ai_model="demo", ai_key=token),
                            interactions=[{"event": "action"}],
                        ),
                    ),
                    act(
                        "aiGen",
                        {"title": "AI 生成提交说明", "reportContains": ["64 KiB", "large.txt"]},
                    ),
                    show("complete"),
                ],
            )
        finally:
            server.shutdown()
            thread.join(timeout=4)
    assert result["rejected"]["draft"] == result["stale"]["draft"] == "初始提交"
    assert "请重新生成" in result["edited"]["notice"]
    assert "已取消" in result["cancelled"]["notice"]
    assert all(result[k]["draft"] == "正在编辑" for k in ["edited", "moved", "cancelled"])
    assert result["back"]["draft"] == "正在编辑" and not result["other"]["draft"]
    assert 5 <= len(calls) <= 7
    assert complete["complete"]["draft"] == "fix: 生成结果"
    assert large in calls[-1][1]["messages"][1]["content"]
    for auth, body in calls:
        diff = body["messages"][1]["content"]
        assert auth == "Bearer " + token
        assert len(diff.encode()) > 65536 and diff.endswith("+last staged line\n")
        assert "skip.bin" not in diff and "正在编辑" not in diff
    saved = (root / "config-ai-guards" / "settings.json").read_text()
    assert json.loads(saved)["ai"]["has_key"] and token not in saved
    assert git(p, "rev-parse", "HEAD") == before


@test
def ai_commit_during_merge_and_rebase():
    p = init("ai-operations")
    git(p, "switch", "-qc", "side")
    (p / "README.md").write_text("side\n")
    commit(p, "side")
    git(p, "switch", "-q", "main")
    git(p, "merge", "--no-commit", "--no-ff", "side")

    def cancel(operation):
        before = git(p, "ls-files", "--stage")
        result = run(
            "ai-" + operation,
            p,
            [
                "status",
                show("before"),
                act(
                    "aiGen",
                    {
                        "title": "AI 生成提交说明",
                        "reportContains": [operation, "首次", "README.md"],
                        "answer": 1,
                    },
                ),
                show("after"),
            ],
            settings={"ai": {"base_url": "http://127.0.0.1:1/v1", "model": "demo"}},
        )
        assert result["after"]["operation"] == operation
        assert result["before"]["draft"] == result["after"]["draft"]
        assert git(p, "ls-files", "--stage") == before

    cancel("merge")
    git(p, "merge", "--abort")
    (p / "README.md").write_text("main\n")
    commit(p, "main")
    try:
        git(p, "rebase", "side")
    except subprocess.CalledProcessError:
        assert "UU README.md" in git(p, "status", "--porcelain")
    (p / "README.md").write_text("resolved\n")
    git(p, "add", "README.md")
    cancel("rebase")


if any(r["status"] == "failed" for r in results):
    sys.exit(1)
