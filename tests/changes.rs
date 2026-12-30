use gitaa::{
    config::Config,
    runner::{Job, Runner},
    vcs::{
        graph::Graph,
        patch::{Apply, Patch},
    },
};
use std::{
    collections::BTreeSet,
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
static N: AtomicU64 = AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "gitaa-fixture-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        let f = Fixture(path);
        f.git(&["init", "--quiet", "--initial-branch=main"]);
        f.git(&["config", "user.name", "Gitaa Test"]);
        f.git(&["config", "user.email", "test@example.invalid"]);
        f.git(&["config", "commit.gpgsign", "false"]);
        f.git(&["config", "core.hooksPath", "/dev/null"]);
        f
    }
    fn run(&self, j: Job) -> String {
        self.runner().text(j).unwrap()
    }
    fn runner(&self) -> Runner {
        Runner::new(&self.0, Config::default())
    }
    fn git(&self, args: &[&str]) -> String {
        self.run(Job::git(args))
    }
    fn patch(&self, args: &[&str]) -> Patch {
        Patch::parse(self.runner().bytes(Job::git(args).allow(1)).unwrap(), false)
    }
    fn select(&self, p: &Patch, ns: &[usize], mode: Apply) {
        let bytes = p.select(&ns.iter().copied().collect::<BTreeSet<_>>(), mode).unwrap();
        self.run(mode.command(bytes));
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn line_stage_unstage_never_changes_worktree() {
    let f = Fixture::new();
    let path = f.0.join("中文 a.txt");
    fs::write(&path, "before\nsame\nend\n").unwrap();
    f.git(&["add", "."]);
    f.git(&["commit", "-qm", "initial"]);
    let after = "before\none\ntwo\nsame\nlast\nend\n";
    fs::write(&path, after).unwrap();
    let p = f.patch(&["diff"]);
    let changed = p.changes().collect::<Vec<_>>();
    f.select(&p, &[changed[1], changed[2]], Apply::Stage);
    assert_eq!(f.git(&["show", ":中文 a.txt"]), "before\ntwo\nsame\nlast\nend");
    let p = f.patch(&["diff", "--cached"]);
    f.select(&p, &[p.changes().next().unwrap()], Apply::Unstage);
    assert_eq!(f.git(&["show", ":中文 a.txt"]), "before\nsame\nlast\nend");
    assert_eq!(fs::read_to_string(path).unwrap(), after);
}
#[test]
fn separated_hunks_and_no_final_newline() {
    let f = Fixture::new();
    let path = f.0.join("a");
    fs::write(&path, "a\nb\nc\nd\ne\nf\ng\nh\ni\nj").unwrap();
    f.git(&["add", "."]);
    f.git(&["commit", "-qm", "initial"]);
    fs::write(&path, "X\nY\na\nb\nc\nd\ne\nf\ng\nh\ni\nJ").unwrap();
    let p = f.patch(&["diff", "-U1"]);
    let hunk = p.hunk(p.changes().last().unwrap());
    f.run(Apply::Stage.command(p.select(&hunk, Apply::Stage).unwrap()));
    assert_eq!(f.git(&["show", ":a"]), "a\nb\nc\nd\ne\nf\ng\nh\ni\nJ");
    let p = f.patch(&["diff"]);
    f.select(&p, &[p.changes().next().unwrap()], Apply::Discard);
    assert_eq!(fs::read_to_string(&path).unwrap(), "Y\na\nb\nc\nd\ne\nf\ng\nh\ni\nJ");
}
#[test]
fn split_diff_pairs_only_adjacent_changes_and_preserves_line_numbers() {
    let raw = b"--- a/f\n+++ b/f\n@@ -1,4 +1,4 @@\n a\n-b\n-c\n+B\n d\n+e\n@@ -20 +20 @@\n-old\n\\ No newline at end of file\n+new\n\\ No newline at end of file\n";
    let patch = Patch::parse(raw.to_vec(), false);
    let rows = patch.display_rows(true);
    let indices: Vec<_> = rows.iter().map(|r| (r.old, r.new)).collect();
    assert_eq!(
        indices,
        [
            (Some(2), None),
            (Some(3), Some(3)),
            (Some(4), Some(6)),
            (Some(5), None),
            (Some(7), Some(7)),
            (None, Some(8)),
            (Some(9), None),
            (Some(10), Some(12)),
            (Some(11), Some(13)),
        ]
    );
    assert_eq!(rows[1].indices().count(), 1);
    assert_eq!(patch.lines[rows[4].old.unwrap()].old, Some(4));
    assert_eq!(patch.lines[rows[4].new.unwrap()].new, Some(3));
    assert_eq!(patch.lines[rows[7].new.unwrap()].new, Some(20));
    assert_eq!(patch.display_rows(false).len(), 12);
    let all: BTreeSet<_> = rows.iter().flat_map(|r| r.indices()).collect();
    assert_eq!(all, (2..14).collect());
    assert!(Patch::default().display_rows(true).is_empty());
}

#[test]
fn split_replacements_across_hunks_preserve_final_newline_state() {
    let f = Fixture::new();
    let path = f.0.join("f");
    let before = "a\nb\n0\n1\n2\n3\n4\n5\ny\nz";
    let after = "A\nB\n0\n1\n2\n3\n4\n5\nY\nZ";
    fs::write(&path, before).unwrap();
    f.git(&["add", "f"]);
    f.git(&["commit", "-qm", "initial"]);
    fs::write(&path, after).unwrap();
    let patch = f.patch(&["diff", "-U1"]);
    let rows = patch.display_rows(true);
    let choice = rows
        .iter()
        .filter(|row| row.old.is_some_and(|i| matches!(patch.text(i).as_str(), "-a" | "-z")))
        .flat_map(|row| row.indices())
        .collect::<BTreeSet<_>>();
    assert_eq!(choice.len(), 4);
    let apply = |mode: Apply| {
        f.run(mode.command(patch.select_for_view(&choice, mode, true).unwrap()));
    };
    let index = || f.runner().bytes(Job::git(["show", ":f"])).unwrap();
    apply(Apply::Stage);
    assert_eq!(index(), b"A\nb\n0\n1\n2\n3\n4\n5\ny\nZ");
    f.git(&["add", "f"]);
    apply(Apply::Unstage);
    assert_eq!(index(), b"a\nB\n0\n1\n2\n3\n4\n5\nY\nz");
    assert_eq!(fs::read_to_string(&path).unwrap(), after);
    apply(Apply::Discard);
    assert_eq!(fs::read(&path).unwrap(), index());
}

#[test]
fn split_diff_partial_stage_unstage_discard_keep_other_pairs_in_place() {
    for (before, after) in [("abc", "WXYZ"), ("abcd", "XYZ")] {
        let f = Fixture::new();
        let path = f.0.join("f");
        let content = |s: &str| {
            format!("begin\n{}end\n", s.chars().map(|c| format!("{c}\n")).collect::<String>())
        };
        fs::write(&path, content(before)).unwrap();
        f.git(&["add", "."]);
        f.git(&["commit", "-qm", "base"]);
        fs::write(&path, content(after)).unwrap();
        let patch = f.patch(&["diff"]);
        let rows = patch.display_rows(true);
        let replace = |source: &str, target: &str, mask: usize| {
            let s = (0..4)
                .filter_map(|i| {
                    let text = if mask & (1 << i) == 0 { source } else { target };
                    text.chars().nth(i)
                })
                .collect::<String>();
            content(&s)
        };
        for mask in 1..16 {
            let selected: BTreeSet<_> =
                (0..4).filter(|i| mask & (1 << i) != 0).flat_map(|i| rows[i + 2].indices()).collect();
            let apply = |mode: Apply| {
                let bytes = patch.select_for_view(&selected, mode, true).unwrap();
                f.run(mode.command(bytes));
            };
            f.git(&["reset", "-q", "HEAD", "--", "f"]);
            apply(Apply::Stage);
            assert_eq!(f.git(&["show", ":f"]), replace(before, after, mask).trim_end());
            assert_eq!(fs::read_to_string(&path).unwrap(), content(after));
            f.git(&["add", "f"]);
            apply(Apply::Unstage);
            assert_eq!(f.git(&["show", ":f"]), replace(after, before, mask).trim_end());
            assert_eq!(fs::read_to_string(&path).unwrap(), content(after));
            apply(Apply::Discard);
            assert_eq!(fs::read_to_string(&path).unwrap(), replace(after, before, mask));
            fs::write(&path, content(after)).unwrap();
        }
    }
}

#[test]
fn new_file_partial_unstage() {
    let f = Fixture::new();
    fs::write(f.0.join("new"), "a\nb\nc\n").unwrap();
    f.git(&["add", "."]);
    let p = f.patch(&["diff", "--cached"]);
    f.select(&p, &[p.changes().nth(1).unwrap()], Apply::Unstage);
    assert_eq!(f.git(&["show", ":new"]), "a\nc");
}
#[test]
fn graph_tracks_both_parents_and_keeps_color() {
    let mut graph = Graph::default();
    let a = graph.push("a", &["b".into(), "c".into()]);
    assert_eq!(a.edges.len(), 2);
    assert_eq!(a.width, 2);
    let b = graph.push("b", &["d".into()]);
    let c = graph.push("c", &["d".into()]);
    assert_eq!(a.color, b.color);
    assert_ne!(b.color, c.color);
    assert_eq!(c.column, 1);
    assert!(c.edges.iter().any(|e| e.from == 1 && e.to == 0 && !e.upper));
    assert_eq!(graph.push("d", &[]).width, 1);
}
#[test]
fn settings_roundtrip_preserves_duplicate_names() {
    let f = Fixture::new();
    let mut c = Config::default();
    let file = f.0.join("config.json");
    c.opened("/tmp/foo/common".as_ref());
    c.opened("/tmp/bar/common".as_ref());
    c.opened("/tmp/foo/common".as_ref());
    c.write(&file).unwrap();
    let again = Config::read(&file).unwrap();
    assert_eq!(again.bookmarks.len(), 2);
    assert_eq!(again.open, c.open);
    assert_eq!(again.recent, c.recent);
}

#[test]
fn snapshot_and_log_handle_unusual_names_and_empty_repos() {
    use gitaa::vcs::repo::*;
    let fixture = Fixture::new();
    let f = &fixture;
    let repo = Repository::discover(&f.0).unwrap();
    let r = f.runner();
    let initial = snapshot(&r, &repo).unwrap();
    assert_eq!(initial.head, "");
    assert_eq!(initial.branch, "main");
    assert!(history(&r, &repo, &Query::default(), 0, 50).unwrap().is_empty());
    let name = "  中文\n--all.txt";
    fs::write(f.0.join(name), "hi\n").unwrap();
    let s = snapshot(&r, &repo).unwrap();
    assert_eq!(s.files[0].path, PathBuf::from(name));
    let new_file = diff(&r, &repo, &s.files[0], &Source::Work).unwrap();
    assert_eq!(new_file.changes().count(), 1);
    r.execute(stage(&repo, &s.files, true, true).unwrap()).unwrap();
    f.git(&["commit", "-qm", "初次提交"]);
    let commits = history(&r, &repo, &Query::default(), 0, 50).unwrap();
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].description, "初次提交");
    let d = detail(&r, &repo, &commits[0], None).unwrap();
    assert_eq!(d.files[0].path, PathBuf::from(name));
    let p = diff(&r, &repo, &d.files[0], &Source::Revision { base: d.base, oid: d.oid }).unwrap();
    assert_eq!(p.changes().count(), 1);
    f.git(&["mv", name, "a.txt"]);
    let s = snapshot(&r, &repo).unwrap();
    assert_eq!(s.files[0].index, 'R');
    assert_eq!(s.files[0].previous, Some(PathBuf::from(name)));
    assert_eq!(s.files[0].path, PathBuf::from("a.txt"));
    r.execute(stage(&repo, &s.files, false, false).unwrap()).unwrap();
    assert!(f.git(&["diff", "--cached", "--name-only"]).is_empty());
}
#[test]
fn duplicate_subjects_pagination_diff_and_search() {
    use gitaa::vcs::repo::*;
    let f = Fixture::new();
    let repo = Repository::discover(&f.0).unwrap();
    let r = f.runner();
    for i in 0..5 {
        fs::write(f.0.join("alpha"), format!("{i}\n")).unwrap();
        f.git(&["add", "."]);
        f.git(&["commit", "-qm", "same"]);
    }
    let query = Query::default();
    let a = history(&r, &repo, &query, 0, 3).unwrap();
    let b = history(&r, &repo, &query, 3, 3).unwrap();
    assert_eq!((a.len(), b.len()), (3, 2));
    assert_eq!(a[2].parents[0], b[0].oid);
    let d = detail(&r, &repo, &a[0], Some(&b[1].oid)).unwrap();
    let p = diff(&r, &repo, &d.files[0], &Source::Revision { base: d.base, oid: d.oid }).unwrap();
    assert!(String::from_utf8_lossy(&p.raw).contains("-0\n+4"));
    for (field, s) in [(0, "same"), (1, "Test"), (2, "alpha")] {
        let query = Query { field, search: s.into(), ..Query::default() };
        assert_eq!(history(&r, &repo, &query, 0, 20).unwrap().len(), 5);
    }
}

#[test]
fn push_track_fetch_pull_in_disposable_bare_repo() {
    use gitaa::vcs::commands::*;
    use gitaa::vcs::repo::{Repository, snapshot};
    let f = Fixture::new();
    let bare = Fixture::new();
    let other = Fixture::new();
    bare.git(&["config", "core.bare", "true"]);
    let remote = bare.0.join(".git");
    let url = remote.to_str().unwrap();
    for d in [&f, &other] {
        d.git(&["remote", "add", "origin", url]);
    }
    fs::write(f.0.join("shared"), "one").unwrap();
    f.git(&["add", "."]);
    f.git(&["commit", "-qm", "first"]);
    let mapping = PushBranch { from: "main".into(), to: "main".into(), track: true };
    for j in push("origin", std::slice::from_ref(&mapping), false, Force::Off).unwrap() {
        f.run(j);
    }
    assert_eq!(f.git(&["rev-parse", "@{upstream}"]), f.git(&["rev-parse", "HEAD"]));
    other.run(fetch_or_pull("origin", None, true, 0, false).unwrap());
    other.git(&["checkout", "-B", "main", "origin/main"]);
    other.run(git_branch("topic/中文", "HEAD", true, false).unwrap());
    fs::write(other.0.join("shared"), "two").unwrap();
    other.git(&["commit", "-qam", "second"]);
    other.git(&["switch", "main"]);
    other.git(&["merge", "--ff-only", "topic/中文"]);
    other.git(&["push", "origin", "main"]);
    f.run(fetch_or_pull("origin", Some(("main", 3, false)), false, 0, false).unwrap());
    assert_eq!(fs::read_to_string(f.0.join("shared")).unwrap(), "two");
    let state = snapshot(&f.runner(), &Repository::discover(&f.0).unwrap()).unwrap();
    assert_eq!(state.ahead, 0);
    assert_eq!(state.behind, 0);
    assert_eq!(state.remote(), "origin");
    assert_eq!(state.upstream, "origin/main");
    assert!(push("origin", &[mapping.clone(), mapping], false, Force::Off).is_err());
    assert!(branch_name("-D").is_err());
    assert!(branch_name("refs:delete").is_err());
}
#[test]
fn stash_only_selected_paths_and_conflict_recovery() {
    use gitaa::vcs::{commands::stash, repo::*};
    let f = Fixture::new();
    for name in ["a", "b"] {
        fs::write(f.0.join(name), "base\n").unwrap()
    }
    f.git(&["add", "."]);
    f.git(&["commit", "-qm", "initial"]);
    for name in ["a", "b"] {
        fs::write(f.0.join(name), "modified\n").unwrap()
    }
    f.run(
        stash("only a", 2, false, &[File { path: PathBuf::from("a"), ..Default::default() }]).unwrap(),
    );
    assert_eq!(f.git(&["diff", "--name-only"]), "b");
    f.git(&["stash", "pop"]);
    f.git(&["switch", "-c", "topic"]);
    f.git(&["commit", "-qam", "changes on topic"]);
    f.git(&["switch", "main"]);
    fs::write(f.0.join("a"), "conflict\n").unwrap();
    f.git(&["commit", "-qam", "changes on main"]);
    assert!(f.runner().execute(Job::git(["merge", "--no-edit", "topic"])).is_err());
    let repo = Repository::discover(&f.0).unwrap();
    let state = snapshot(&f.runner(), &repo).unwrap();
    assert_eq!(state.operation, "merge");
    assert!(state.files.iter().any(|v| v.conflict && v.path == std::path::Path::new("a")));
    f.git(&["merge", "--abort"]);
    assert!(snapshot(&f.runner(), &repo).unwrap().files.is_empty());
}
#[test]
fn cancel_stops_child_and_output_is_bounded() {
    use std::time::{Duration, Instant};
    let f = Fixture::new();
    let r = f.runner();
    let cancel = r.cancel.clone();
    let data = r.execute(Job::new("/usr/bin/printf", ["abcdef"]).with_limit(3)).unwrap();
    assert!(data.truncated);
    assert_eq!(data.stdout, b"abc");
    let start = Instant::now();
    let thread = std::thread::spawn(move || r.execute(Job::new("/bin/sleep", ["30"])));
    std::thread::sleep(Duration::from_millis(80));
    cancel.stop();
    assert_eq!(thread.join().unwrap().unwrap_err(), "已取消");
    assert!(start.elapsed() < Duration::from_secs(5));
}
#[test]
fn hg_changes_commit_history_and_diff() {
    use gitaa::vcs::repo::*;
    let Some(hg) = std::env::var_os("GITAA_TEST_HG") else { return };
    let f = Fixture::new();
    let hg_root = f.0.join("hg-work");
    fs::create_dir(&hg_root).unwrap();
    let mut config = Config::default();
    config.paths.insert("hg".into(), hg.to_string_lossy().into());
    let r = Runner::new(&hg_root, config);
    let run = |args: &[&str]| r.text(Job::hg(args).env("HGRCPATH", "/dev/null")).unwrap();
    run(&["init"]);
    fs::write(hg_root.join("hello"), "world\n").unwrap();
    run(&["add", "hello"]);
    run(&["commit", "-u", "Gitaa Test", "-m", "first"]);
    fs::write(hg_root.join("hello"), "world\nagain\n").unwrap();
    let repo = Repository::discover(&hg_root).unwrap();
    assert_eq!(repo.kind, Kind::Hg);
    let s = snapshot(&r, &repo).unwrap();
    assert_eq!(s.branch, "default");
    assert_eq!(s.files.len(), 1);
    let log = history(&r, &repo, &Query::default(), 0, 50).unwrap();
    assert_eq!(log.len(), 1);
    assert_eq!(detail(&r, &repo, &log[0], None).unwrap().files.len(), 1);
    assert_eq!(diff(&r, &repo, &s.files[0], &Source::Work).unwrap().changes().count(), 1);
}

#[test]
fn stash_include_untracked_uses_literal_file_names_and_cleans_the_worktree() {
    use gitaa::vcs::{commands::stash, repo::*};
    let f = Fixture::new();
    let repo = Repository::discover(&f.0).unwrap();
    f.git(&["commit", "--allow-empty", "-qm", "base"]);
    for path in ["[a]", "a", ":(glob)*"] {
        fs::write(f.0.join(path), path).unwrap()
    }
    let before = snapshot(&f.runner(), &repo).unwrap();
    let selected = before.files.iter().find(|f| f.path.to_str() == Some("[a]")).unwrap();
    f.run(stash("only one", 2, true, std::slice::from_ref(selected)).unwrap());
    assert!(!f.0.join("[a]").exists());
    assert!(f.0.join("a").exists() && f.0.join(":(glob)*").exists());
    f.run(stash("others", 0, true, &[]).unwrap());
    assert_eq!(f.git(&["status", "--porcelain"]), "");
    f.git(&["stash", "pop", "--quiet"]);
    f.git(&["stash", "pop", "--quiet"]);
    for path in ["[a]", "a", ":(glob)*"] {
        assert_eq!(fs::read_to_string(f.0.join(path)).unwrap(), path)
    }
}

#[test]
fn commit_preflight_detects_replaced_index_blobs() {
    use gitaa::vcs::repo::*;
    let f = Fixture::new();
    let repo = Repository::discover(&f.0).unwrap();
    let p = f.0.join("a");
    fs::write(&p, "first").unwrap();
    f.git(&["add", "a"]);
    let before = snapshot(&f.runner(), &repo).unwrap();
    fs::write(&p, "second").unwrap();
    f.git(&["add", "a"]);
    let after = snapshot(&f.runner(), &repo).unwrap();
    assert!(before.verify_commit(&before, false).is_ok());
    assert_eq!(before.files, after.files);
    assert!(before.verify_commit(&after, false).is_err());
    fs::write(f.0.join("new"), "pending").unwrap();
    let more = snapshot(&f.runner(), &repo).unwrap();
    assert!(after.verify_commit(&more, true).is_err());
    assert!(after.verify_commit(&more, false).is_ok());
}

#[test]
fn cancel_inherited_pipe_after_parent_exited() {
    use std::time::{Duration, Instant};
    let f = Fixture::new();
    let r = f.runner();
    let cancel = r.cancel.clone();
    let start = Instant::now();
    let thread =
        std::thread::spawn(move || r.execute(Job::new("/bin/sh", ["-c", "sleep 10 & exit 0"])));
    std::thread::sleep(Duration::from_millis(150));
    cancel.stop();
    assert_eq!(thread.join().unwrap().unwrap_err(), "已取消");
    assert!(start.elapsed() < Duration::from_secs(3));
}

#[test]
fn stream_exports_empty_and_large_files_and_keep_destination_on_failure() {
    let f = Fixture::new();
    let r = f.runner();
    let dest = f.0.join("export");
    fs::write(&dest, "preserve").unwrap();
    assert!(r.export(Job::git(["cat-file", "blob", "HEAD:missing"]), &dest, true).is_err());
    assert!(r.export(Job::new("/usr/bin/printf", [""]), &dest, false).is_err());
    assert_eq!(fs::read_to_string(&dest).unwrap(), "preserve");
    assert_eq!(r.export(Job::new("/usr/bin/printf", [""]), &dest, true).unwrap(), 0);
    let path = f.0.join("large");
    fs::File::create(&path).unwrap().set_len(67 * 1024 * 1024 + 1).unwrap();
    assert_eq!(
        r.export(Job::new("/bin/cat", [path]).with_limit(2), &dest, false).unwrap(),
        67 * 1024 * 1024 + 1
    );
    let link = f.0.join("link");
    std::os::unix::fs::symlink(&dest, &link).unwrap();
    assert!(r.export(Job::new("/usr/bin/printf", ["changed"]), &link, false).is_err());
    assert_eq!(fs::metadata(dest).unwrap().len(), 67 * 1024 * 1024 + 1);
    assert!(
        !fs::read_dir(f.0.as_path()).unwrap().any(|e| e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".gitaa-export-"))
    );
}

#[test]
fn large_diff_and_binary_are_preview_only() {
    use gitaa::vcs::repo::*;
    let f = Fixture::new();
    let r = f.runner();
    let repo = Repository::discover(&f.0).unwrap();
    fs::write(f.0.join("big.txt"), "line\n".repeat(155000)).unwrap();
    fs::write(f.0.join("long.txt"), "x".repeat(13 * 1024 * 1024)).unwrap();
    fs::write(f.0.join("binary.dat"), [0, 1, 2, 3, 4, 5]).unwrap();
    let snap = snapshot(&r, &repo).unwrap();
    assert_eq!(snap.files.len(), 3);
    for file in &snap.files {
        let patch = diff(&r, &repo, file, &Source::Work).unwrap();
        if file.name() == "binary.dat" {
            assert!(patch.binary)
        } else {
            assert!(patch.truncated)
        }
        assert!(patch.select(&BTreeSet::from([4]), Apply::Stage).is_err());
    }
    r.execute(stage(&repo, &snap.files, true, true).unwrap()).unwrap();
    assert_eq!(snapshot(&r, &repo).unwrap().count(true), 3);
}

#[test]
fn authentication_failure_and_disconnected_http_leave_refs_intact() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        time::{Duration, Instant},
    };
    let f = Fixture::new();
    f.git(&["commit", "--allow-empty", "-qm", "before"]);
    let oid = f.git(&["rev-parse", "HEAD"]);
    for auth in [true, false] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let url = format!("http://{addr}/test.git");
        let handler = std::thread::spawn(move || {
            let start = Instant::now();
            let mut stream = loop {
                if let Ok((stream, _)) = listener.accept() {
                    break stream;
                }
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(10));
            };
            stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut req = [0; 4096];
            assert!(stream.read(&mut req).unwrap() > 0);
            if auth {
                stream.write_all(b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"local test\"\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").unwrap();
            }
        });
        let cmd = Job::git(["-c", "credential.helper=", "-c", "http.proxy=", "fetch", "--", &url])
            .env("GIT_ALLOW_PROTOCOL", "http")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_ASKPASS", "/usr/bin/false")
            .env("HOME", f.0.as_os_str())
            .env("NO_PROXY", "127.0.0.1");
        let error = f.runner().execute(cmd).unwrap_err();
        handler.join().unwrap();
        if auth {
            assert!(error.contains("Username") || error.contains("Authentication"), "{error}")
        } else {
            assert!(
                error.contains("Empty reply")
                    || error.contains("reset")
                    || error.contains("end of file"),
                "{error}"
            )
        }
        assert_eq!(oid, f.git(&["rev-parse", "HEAD"]));
        assert_eq!(f.git(&["show-ref"]).lines().count(), 1);
    }
}

#[test]
fn never_drop_a_different_stash_if_its_index_changed() {
    use gitaa::vcs::repo::*;
    let f = Fixture::new();
    let path = f.0.join("a");
    let repo = Repository::discover(&f.0).unwrap();
    fs::write(&path, "original").unwrap();
    f.git(&["add", "."]);
    f.git(&["commit", "-qm", "init"]);
    fs::write(&path, "one").unwrap();
    f.git(&["stash", "push", "-m", "a"]);
    let first = f.git(&["rev-parse", "stash"]);
    fs::write(&path, "two").unwrap();
    f.git(&["stash", "push", "-m", "b"]);
    let second = f.git(&["rev-parse", "stash"]);
    assert!(checked_stash(&f.runner(), &repo, "stash@{0}", &first, "drop").is_err());
    assert_eq!(f.git(&["rev-parse", "stash"]), second);
    assert_eq!(f.git(&["rev-parse", "stash@{1}"]), first);
    checked_stash(&f.runner(), &repo, "stash@{1}", &first, "drop").unwrap();
    assert_eq!(f.git(&["rev-parse", "stash"]), second);
    assert_eq!(f.git(&["stash", "list"]).lines().count(), 1);
}

#[test]
fn settings_and_ignore_files_cannot_redirect_writes() {
    use gitaa::config::append_local;
    use std::{
        os::unix::fs::{PermissionsExt, symlink},
        path::Path,
    };
    let f = Fixture::new();
    let base = &f.0;
    let keep = base.join("keep");
    std::fs::write(&keep, "private").unwrap();
    symlink(&keep, base.join(".gitignore")).unwrap();
    assert!(append_local(base, Path::new(".gitignore"), "other").is_err());
    std::fs::hard_link(&keep, base.join(".hgignore")).unwrap();
    assert!(append_local(base, Path::new(".hgignore"), "other").is_err());
    symlink(base, base.join("alias")).unwrap();
    assert!(append_local(base, Path::new("alias/keep"), "other").is_err());
    let settings = base.join("settings.json");
    let previous = settings.with_extension(format!("{}.tmp", std::process::id()));
    symlink(&keep, previous).unwrap();
    Config::default().write(&settings).unwrap();
    assert_eq!(std::fs::metadata(settings).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(std::fs::read_to_string(keep).unwrap(), "private");
}

#[test]
fn selected_preview_respects_index_revision_delete_and_cleanup() {
    use gitaa::vcs::{
        content::PreviewFile,
        repo::{File, Source},
    };
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    let name = "带空格 文档.md";
    let path = f.0.join(name);
    fs::write(&path, "history").unwrap();
    f.git(&["add", "-A"]);
    f.git(&["commit", "-qm", "initial"]);
    let oid = f.git(&["rev-parse", "HEAD"]);
    fs::write(&path, "index").unwrap();
    f.git(&["add", "-A"]);
    fs::write(&path, "work").unwrap();
    let mut file = File { path: name.into(), index: 'M', work: 'M', ..Default::default() };
    let r = f.runner();
    let version =
        PreviewFile::new(&r, true, &file, &Source::Revision { oid: oid.clone(), base: String::new() })
            .unwrap();
    let index = PreviewFile::new(&r, true, &file, &Source::Index).unwrap();
    assert_eq!(fs::read_to_string(version.path()).unwrap(), "history");
    assert_eq!(fs::read_to_string(index.path()).unwrap(), "index");
    assert_eq!(fs::metadata(version.path()).unwrap().permissions().mode() & 0o777, 0o400);
    assert_eq!(fs::read_to_string(path).unwrap(), "work");
    let temp = version.path().to_owned();
    drop(version);
    assert!(!temp.parent().unwrap().exists());
    f.git(&["rm", "-fq", name]);
    f.git(&["commit", "-qm", "delete"]);
    file.index = 'D';
    file.work = '.';
    let before = PreviewFile::new(
        &r,
        true,
        &file,
        &Source::Revision { oid: f.git(&["rev-parse", "HEAD"]), base: oid },
    )
    .unwrap();
    assert_eq!(fs::read_to_string(before.path()).unwrap(), "history");
}

#[test]
fn crlf_partial_discard_and_literal_file_preserve_endings() {
    use gitaa::vcs::repo::*;
    let f = Fixture::new();
    let r = f.runner();
    let repo = Repository::discover(&f.0).unwrap();
    for convert in ["false", "true"] {
        f.git(&["config", "core.autocrlf", convert]);
        let name = format!(":literal {convert}[1].txt");
        let path = f.0.join(&name);
        fs::write(&path, b"one\r\ntwo\r\nlast\r\n").unwrap();
        f.git(&["add", "-A"]);
        f.git(&["commit", "-qm", "initial"]);
        fs::write(&path, b"one\r\nnew\r\nlater\r\ntwo\r\nlast\r\n").unwrap();
        let file = snapshot(&r, &repo).unwrap().files.remove(0);
        let patch = diff(&r, &repo, &file, &Source::Work).unwrap();
        f.select(&patch, &[patch.changes().next().unwrap()], Apply::Discard);
        assert_eq!(fs::read(&path).unwrap(), b"one\r\nlater\r\ntwo\r\nlast\r\n", "autocrlf {convert}");
        f.git(&["add", "-A"]);
        f.git(&["commit", "-qm", "extra"]);
    }
}
#[test]
fn partial_unstage_keeps_rename_and_only_reverts_the_requested_line() {
    use gitaa::vcs::repo::*;
    let f = Fixture::new();
    let r = f.runner();
    let repo = Repository::discover(&f.0).unwrap();
    fs::write(f.0.join("a"), "one\ntwo\nthree\nfour\nfive\nsix\n").unwrap();
    f.git(&["add", "-A"]);
    f.git(&["commit", "-qm", "initial"]);
    let name = "目录 b.txt";
    f.git(&["mv", "a", name]);
    let after = "one\nadded\ntwo\nthree\nfour\nfive\nextra\nsix\n";
    fs::write(f.0.join(name), after).unwrap();
    f.git(&["add", "-A"]);
    let mut snap = snapshot(&r, &repo).unwrap();
    let file = snap.files.remove(0);
    assert_eq!(file.index, 'R');
    let patch = diff(&r, &repo, &file, &Source::Index).unwrap();
    f.select(&patch, &[patch.changes().next().unwrap()], Apply::Unstage);
    assert_eq!(f.git(&["show", &format!(":{name}")]), "one\ntwo\nthree\nfour\nfive\nextra\nsix");
    assert_eq!(f.git(&["-c", "core.quotepath=false", "ls-files"]), name);
    assert_eq!(fs::read_to_string(f.0.join(name)).unwrap(), after);
}
#[test]
fn partial_delete_and_new_file_with_zero_context() {
    use gitaa::vcs::repo::*;
    let f = Fixture::new();
    let r = Runner::new(&f.0, Config { context: 0, ..Default::default() });
    let repo = Repository::discover(&f.0).unwrap();
    let path = f.0.join("gone");
    fs::write(&path, "one\ntwo\nthree").unwrap();
    f.git(&["add", "-A"]);
    f.git(&["commit", "-qm", "base"]);
    fs::remove_file(&path).unwrap();
    fs::write(f.0.join("new"), "a\nb\nc").unwrap();
    let snap = snapshot(&r, &repo).unwrap();
    for file in &snap.files {
        let p = diff(&r, &repo, file, &Source::Work).unwrap();
        f.select(&p, &[p.changes().nth(1).unwrap()], Apply::Stage)
    }
    assert_eq!(f.git(&["show", ":gone"]), "one\nthree");
    assert_eq!(f.git(&["show", ":new"]), "b");
    assert!(!path.exists());
    assert_eq!(fs::read_to_string(f.0.join("new")).unwrap(), "a\nb\nc");
}

#[test]
fn file_names_remain_single_line_and_distinct() {
    use gitaa::vcs::repo::{File, path_label};
    use std::path::Path;
    let f =
        File {
            path: "中文\t文件\n.md".into(), previous: Some("a\\t.md".into()), ..File::default()
        };
    assert_eq!(f.name(), r"a\\t.md → 中文\t文件\n.md");
    assert_ne!(path_label(Path::new("a\t.md")), path_label(Path::new(r"a\t.md")));
    assert_eq!(f.paths().last().unwrap().as_os_str(), "中文\t文件\n.md");
}

#[test]
fn graph_keeps_neighboring_tracks_through_wide_merges() {
    let mut graph = Graph::default();
    let mut lanes = (0..96).map(|n| format!("a{n}")).collect::<Vec<_>>();
    let top = graph.push("merge", &lanes);
    assert_eq!(top.width, 96);
    for n in 0..96 {
        let edge = top.edges[n];
        assert_eq!((edge.from, edge.to, edge.color, edge.upper), (0, n, n, false));
    }
    // Repeatedly replace an internal lane by two parents, one new and one
    // shared. A second commit inserts two new parents and shifts later lanes.
    for n in 0..48 {
        let index = (n * 17 + 3) % (lanes.len() - 1);
        let name = lanes[index].clone();
        let replacement = format!("b{n}");
        let row = graph.push(&name, &[replacement.clone(), lanes[index + 1].clone()]);
        assert_eq!(row.column, index);
        assert_eq!(
            row.edges.iter().filter(|e| !e.upper && e.from == index).map(|e| e.to).collect::<Vec<_>>(),
            [index, index + 1]
        );
        lanes[index] = replacement.clone();
        let pair = [format!("c{n}"), format!("d{n}")];
        let next = graph.push(&replacement, &pair);
        assert_eq!((next.column, next.color), (index, row.color));
        for e in next.edges.iter().filter(|e| !e.upper && e.from != index) {
            assert_eq!(e.to, e.from + usize::from(e.from > index));
            assert_eq!(e.color, next.edges[e.from].color)
        }
        lanes.splice(index..index + 1, pair);
    }
    while !lanes.is_empty() {
        let i = lanes.len() / 2;
        let row = graph.push(&lanes.remove(i), &[]);
        assert_eq!((row.width, row.column), (lanes.len() + 1, i));
        for e in row.edges.iter().filter(|e| !e.upper) {
            assert_ne!(e.from, i);
            assert_eq!(e.to, e.from - usize::from(e.from > i))
        }
    }
    assert_eq!(graph.push("next", &[]).width, 1);
}

#[test]
fn repository_identity_detects_metadata_and_worktree_replacement() {
    use gitaa::config::RepositoryIdentity;
    let f = Fixture::new();
    f.git(&["commit", "-m", "empty", "--allow-empty"]);
    let mut config = Config::default();
    let bookmark = config.bookmark(&f.0);
    bookmark.trusted = true;
    bookmark.trusted_identity = Some(RepositoryIdentity::read(&f.0).unwrap());
    let r = Runner::new(&f.0, config);
    f.git(&["config", "user.name", "Other Name"]);
    assert_eq!(r.text(Job::git(["config", "user.name"])).unwrap(), "Other Name");
    f.git(&["worktree", "add", "-q", "-b", "linked", "linked"]);
    let linked = f.0.join("linked");
    let saved = RepositoryIdentity::read(&linked).unwrap();
    fs::write(linked.join(".git"), "gitdir: ../.git\n").unwrap();
    assert_ne!(RepositoryIdentity::read(&linked).unwrap(), saved);
    fs::rename(f.0.join(".git"), f.0.join("old.git")).unwrap();
    f.git(&["init", "-q"]);
    let err = r.text(Job::git(["config", "user.name", "unintended"])).unwrap_err();
    assert!(err.contains("仓库目录已更换"));
    assert!(f.runner().text(Job::git(["config", "--local", "user.name"])).is_err());
}

#[test]
fn network_settings_stay_local_and_reject_persisted_secrets() {
    use gitaa::network::{Mode, Network};
    let f = Fixture::new();
    f.git(&["config", "--local", "http.proxy", "http://localhost:1"]);
    let mut profile = Network {
        mode: Mode::Manual,
        proxy: "http://127.0.0.1:8080/".into(),
        bypass: "*.example.test, localhost".into(),
        ..Default::default()
    };
    profile.validate().unwrap();
    assert_eq!(profile.proxy, "http://127.0.0.1:8080");
    assert_eq!(profile.bypass, "example.test,localhost");
    let read = |mode, program: &str, args: &[&str]| {
        let cfg = Config { network: Network { mode, ..profile.clone() }, ..Default::default() };
        Runner::new(&f.0, cfg).text(Job::new(program, args)).unwrap()
    };
    let query = &["config", "--get", "http.proxy"];
    assert_eq!(read(Mode::Manual, "git", query), profile.proxy);
    assert_eq!(read(Mode::Direct, "git", query), "");
    assert_eq!(read(Mode::Inherit, "git", query), "http://localhost:1");
    assert_eq!(f.git(&["config", "--local", "--get", "http.proxy"]), "http://localhost:1");
    for value in [
        "http://a:b@127.0.0.1/",
        "http://127.0.0.1:0",
        "http://u@localhost/",
        "http://test/path",
        "http://test?q=foo",
        "file:///tmp/test",
    ] {
        profile.proxy = value.into();
        assert!(profile.validate().is_err());
    }
}

#[test]
fn update_semver_comparison_and_prereleases() {
    use gitaa::update::{is_newer, normalize_version, parse_version};

    assert_eq!(normalize_version("v0.2.0"), "0.2.0");
    assert_eq!(parse_version("v1.2.3"), Some((1, 2, 3, String::new())));
    assert_eq!(parse_version("0.2"), Some((0, 2, 0, String::new())));
    assert_eq!(parse_version("not-a-version"), None);

    assert!(is_newer("0.1.0", "0.2.0"));
    assert!(is_newer("0.2.0", "v0.10.0"));
    assert!(is_newer("0.9.9", "1.0.0"));
    assert!(is_newer("0.2.0-rc.1", "0.2.0"));
    assert!(is_newer("0.2.0-beta.2", "0.2.0-beta.10"));
    assert!(!is_newer("0.2.0", "0.2.0"));
    assert!(!is_newer("0.2.0", "v0.1.9"));
    assert!(!is_newer("0.2.0", "0.2.0-rc.1"));
}

#[test]
fn update_release_json_parsing_and_security_filters() {
    use gitaa::update::parse_release;

    let digest = "a".repeat(64);
    let body = serde_json::json!({
        "tag_name": "v0.3.0",
        "name": "Gitaa v0.3.0",
        "body": "## 更新内容\n- 支持自动检测版本",
        "html_url": "https://github.com/imal1/Gitaa/releases/tag/v0.3.0",
        "published_at": "2026-12-28T12:00:00Z",
        "draft": false,
        "assets": [
            {
                "name": "Gitaa-source.zip",
                "size": 100,
                "browser_download_url": "https://github.com/imal1/Gitaa/releases/download/v0.3.0/Gitaa-source.zip"
            },
            {
                "name": "Gitaa-arm64.zip",
                "size": 2097152,
                "digest": format!("sha256:{digest}"),
                "browser_download_url": "https://github.com/imal1/Gitaa/releases/download/v0.3.0/Gitaa-arm64.zip"
            }
        ]
    });
    let parsed = parse_release(body.to_string().as_bytes(), None).unwrap();
    assert_eq!(parsed.tag, "v0.3.0");
    assert_eq!(parsed.version, "0.3.0");
    assert_eq!(parsed.asset_name.as_deref(), Some("Gitaa-arm64.zip"));
    assert_eq!(parsed.asset_digest.as_deref(), Some(digest.as_str()));
    assert!(parsed.is_newer_than("0.2.0"));

    // Reject untrusted download host and fallback html_url safely.
    let untrusted = serde_json::json!({
        "tag_name": "v0.4.0",
        "html_url": "http://evil.example/release",
        "assets": [{
            "name": "Gitaa-arm64.zip",
            "browser_download_url": "https://evil.example/Gitaa-arm64.zip"
        }]
    });
    let safe = parse_release(untrusted.to_string().as_bytes(), None).unwrap();
    assert_eq!(safe.html_url, gitaa::update::RELEASES_PAGE_URL);
    assert!(safe.asset_url.is_none());

    // Reject draft releases.
    let draft = serde_json::json!({ "tag_name": "v0.5.0", "draft": true });
    assert!(parse_release(draft.to_string().as_bytes(), None).is_err());
    let pre = serde_json::json!({ "tag_name": "v0.5.0", "prerelease": true });
    assert!(parse_release(pre.to_string().as_bytes(), None).is_err());
}

#[test]
fn update_private_release_uses_fixed_gh_api_and_respects_opt_out() {
    use gitaa::update::{check_latest, download_asset};
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    let curl = f.0.join("mock curl");
    let gh = f.0.join("mock gh");
    fs::write(&curl, "#!/bin/sh\nprintf 'Not Found\\n404'\n").unwrap();
    fs::write(&gh, r#"#!/bin/sh
set -eu
test "$1 $2 $3" = "api --hostname github.com"
test "$GH_PROMPT_DISABLED" = "1"
echo "$4" >> calls
case "$4" in
  repos/imal1/Gitaa/releases/latest)
    if test -f missing; then echo "HTTP 404" >&2; exit 1; fi
    echo '{"tag_name":"v9.0.0","assets":[{"id":42,"name":"Gitaa-arm64.zip","browser_download_url":"https://github.com/imal1/Gitaa/releases/download/v9.0.0/Gitaa-arm64.zip","digest":"sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"}]}'
    ;;
  repos/imal1/Gitaa/releases/assets/42)
    test "$5 $6" = "-H Accept: application/octet-stream"
    printf abc
    ;;
  'repos/imal1/Gitaa/releases?per_page=1')
    test ! -f forbidden
    echo '[]'
    ;;
  *) exit 2 ;;
esac
"#).unwrap();
    let mut config = Config::default();
    for (name, path) in [("/usr/bin/curl", curl), ("gh", gh)] {
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        config.paths.insert(name.to_string(), path.display().to_string());
    }
    let runner = Runner::new(&f.0, config.clone());
    let info = check_latest(&runner).unwrap();
    assert_eq!(info.tag, "v9.0.0");
    let dest = f.0.join("app.zip");
    download_asset(&runner, &info, &dest).unwrap();
    assert_eq!(fs::read(&dest).unwrap(), b"abc");
    fs::write(f.0.join("missing"), "").unwrap();
    assert!(check_latest(&runner).unwrap_err().contains("没有可供比较的正式版"));
    fs::write(f.0.join("forbidden"), "").unwrap();
    assert!(check_latest(&runner).unwrap_err().contains("登录"));
    fs::remove_file(f.0.join("calls")).unwrap();
    config.use_gh_updates = false;
    let anonymous = Runner::new(&f.0, config);
    assert!(check_latest(&anonymous).unwrap_err().contains("404"));
    assert!(download_asset(&anonymous, &info, &dest).is_err());
    assert_eq!(fs::read(&dest).unwrap(), b"abc");
    assert!(!f.0.join("calls").exists());
}

#[test]
fn sourcetree_xml_resolves_worktrees_and_rejects_stale_paths() {
    use gitaa::sourcetree;
    use plist::plist;
    let f = Fixture::new();
    f.git(&["commit", "--allow-empty", "-qm", "initial"]);
    let wt = f.0.join("工作树");
    f.git(&["worktree", "add", "-q", "--detach", wt.to_str().unwrap()]);
    let hg = f.0.join("mercurial");
    fs::create_dir_all(hg.join(".hg")).unwrap();
    let stale = f.0.join("ordinary");
    fs::create_dir(&stale).unwrap();
    let broken = f.0.join("broken");
    fs::create_dir(&broken).unwrap();
    fs::write(broken.join(".git"), "gitdir: ../missing\n").unwrap();
    let file = f.0.join("browser.plist");
    let rows = [&wt, &hg, &stale, &broken]
        .into_iter()
        .map(|p| plist!({"isLeaf": true, "path": p.to_str().unwrap()}))
        .collect::<Vec<_>>();
    let archive = plist!({
        "$archiver": "NSKeyedArchiver",
        "$top": {"root": {"CF$UID": 1}},
        "$objects": [
            "$null",
            {"NS.objects": [{"CF$UID": 2}]},
            {"name": "设计/开发", "isLeaf": false, "children": {"NS.objects": rows}}
        ]
    });
    archive.to_file_xml(&file).unwrap();
    let result = sourcetree::read(&file, &[], &Default::default()).unwrap();
    assert_eq!(result.unavailable, 2);
    assert_eq!(result.bookmarks.len(), 2);
    assert_eq!(result.bookmarks[0].root, wt.canonicalize().unwrap());
    assert_eq!(result.bookmarks[0].vcs, "Git");
    assert_eq!(result.bookmarks[1].vcs, "Mercurial");
    assert_eq!(result.bookmarks[1].group, "设计／开发");
    let cancel = gitaa::runner::Cancel::default();
    cancel.stop();
    assert_eq!(sourcetree::read(&file, &[], &cancel).err().as_deref(), Some("已取消"));
}

#[test]
fn sourcetree_rejects_cyclic_or_invalid_references() {
    use gitaa::sourcetree;
    use plist::{Uid, Value, plist};
    let f = Fixture::new();
    let file = f.0.join("browser.plist");
    for id in [1, 99] {
        let archive = plist!({
            "$archiver": "NSKeyedArchiver",
            "$top": {"root": Value::Uid(Uid::new(1))},
            "$objects": [
                "$null",
                {"NS.objects": [Value::Uid(Uid::new(2))]},
                {"name": "loop", "isLeaf": false, "children": Value::Uid(Uid::new(id))}
            ]
        });
        archive.to_file_binary(&file).unwrap();
        assert!(sourcetree::read(&file, &[], &Default::default()).is_err());
    }
}

#[test]
fn account_credential_config_is_scoped_and_preserves_host_helpers() {
    use gitaa::config::{Account, Bookmark};
    use std::os::unix::fs::PermissionsExt;

    let f = Fixture::new();
    let helper = f.0.join("host-helper.sh");
    let log = f.0.join("helper.log");
    fs::write(
        &helper,
        format!(
            "#!/bin/sh\n\
             [ \"$1\" = get ] || exit 0\n\
             proto=\"\"; host=\"\"; path=\"\"\n\
             while IFS='=' read -r k v; do\n\
               [ -z \"$k\" ] && break\n\
               case \"$k\" in\n\
                 protocol) proto=\"$v\" ;;\n\
                 host) host=\"$v\" ;;\n\
                 path) path=\"$v\" ;;\n\
               esac\n\
             done\n\
             printf '%s|%s|%s\\n' \"$proto\" \"$host\" \"$path\" >> \"{}\"\n\
             if [ \"$proto\" = http ] && [ \"$host\" = 10.1.32.120 ] && [ -z \"$path\" ]; then\n\
               printf 'username=tester\\npassword=host-secret\\n'\n\
             elif [ \"$proto\" = https ] && [ \"$host\" = git.example.invalid ]; then\n\
               printf 'username=sub\\npassword=sub-secret\\n'\n\
             elif [ \"$proto\" = https ] && [ \"$host\" = github.com ]; then\n\
               printf 'username=other\\npassword=other-secret\\n'\n\
             fi\n",
            log.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&helper, fs::Permissions::from_mode(0o755)).unwrap();

    let global_cfg = f.0.join("gitconfig");
    fs::write(&global_cfg, format!("[credential]\n\thelper = {}\n", helper.display())).unwrap();

    let github = Account {
        provider: "GitHub".into(),
        server: "https://github.com".into(),
        user: "octo".into(),
        ..Default::default()
    };
    let subpath = Account {
        provider: "GitLab".into(),
        server: "https://git.example.invalid/git".into(),
        user: "dev".into(),
        ..Default::default()
    };
    let mut cfg = Config { accounts: vec![github.clone(), subpath], ..Config::default() };

    let fill = |runner: &Runner, url: &str| {
        runner.execute(
            Job::git(["credential", "fill"])
                .input(format!("url={url}\n\n").into_bytes())
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", &global_cfg)
                .env("GIT_ASKPASS", "/usr/bin/false"),
        )
    };

    // Unassigned repo with host-only keychain/helper entry must NOT get useHttpPath=true.
    let runner = Runner::new(&f.0, cfg.clone());
    let out = fill(&runner, "http://10.1.32.120/bpic/zat-bpic-frame-web.git").unwrap().text();
    assert!(out.contains("username=tester") && out.contains("password=host-secret"), "{out}");

    // Subpath account server gets useHttpPath=true only under its prefix, not sibling paths.
    fill(&runner, "https://git.example.invalid/git/team/app.git").unwrap();
    fill(&runner, "https://git.example.invalid/git2/app.git").unwrap();
    let entries = fs::read_to_string(&log).unwrap();
    let lines: Vec<&str> = entries.lines().collect();
    assert_eq!(
        lines,
        vec![
            "http|10.1.32.120|",
            "https|git.example.invalid|git/team/app.git",
            "https|git.example.invalid|",
        ]
    );

    // Selecting a bookmark account clears credential.helper only for that account's server,
    // leaving other remotes in the same repository free to use the system helper.
    cfg.bookmarks.push(Bookmark { root: f.0.clone(), account: github.id(), ..Default::default() });
    let selected_runner = Runner::new(&f.0, cfg);
    let out = fill(&selected_runner, "http://10.1.32.120/bpic/zat-bpic-frame-web.git").unwrap().text();
    assert!(out.contains("username=tester") && out.contains("password=host-secret"), "{out}");
    assert!(fill(&selected_runner, "https://github.com/octo/repo.git").is_err());
}

#[test]
fn parse_progress_handles_git_stages_and_redacts_urls() {
    use gitaa::runner::{Progress, parse_progress};

    assert_eq!(
        parse_progress("Cloning into '/Volumes/Extra/Projects/demo'..."),
        Some(Progress { text: "正在初始化克隆".into(), percent: None })
    );
    assert_eq!(
        parse_progress("remote: Enumerating objects: 1234, done."),
        Some(Progress { text: "统计对象 1234".into(), percent: None })
    );
    assert_eq!(
        parse_progress("remote: Counting objects:  45% (555/1234)"),
        Some(Progress { text: "计数对象 45% (555/1234)".into(), percent: Some(45) })
    );
    assert_eq!(
        parse_progress("Receiving objects:  62% (1234/1990), 53.10 MiB | 190.00 KiB/s"),
        Some(Progress {
            text: "接收对象 62% (1234/1990), 53.10 MiB | 190.00 KiB/s".into(),
            percent: Some(62),
        })
    );
    assert_eq!(
        parse_progress("Resolving deltas: 100% (850/850), done."),
        Some(Progress { text: "解析增量 100% (850/850)".into(), percent: Some(100) })
    );
    assert_eq!(
        parse_progress("Updating files:  30% (150/500)"),
        Some(Progress { text: "检出文件 30% (150/500)".into(), percent: Some(30) })
    );
    assert_eq!(
        parse_progress("Writing objects:  60% (30/50), 1.50 MiB | 500.00 KiB/s"),
        Some(Progress {
            text: "上传对象 60% (30/50), 1.50 MiB | 500.00 KiB/s".into(),
            percent: Some(60),
        })
    );
    let sub =
        parse_progress("Submodule 'a' (https://u:secret@example.invalid/a.git) registered").unwrap();
    assert_eq!(sub.text, "处理子模块");
    assert!(!sub.text.contains("secret"));
    assert_eq!(parse_progress("fatal: 50% failed"), None);
    assert_eq!(parse_progress("error: 10% bad"), None);
}

#[test]
fn runner_streams_live_stderr_progress_and_collapses_cr_frames() {
    use gitaa::runner::{Progress, ProgressReporter};
    use std::time::{Duration, Instant};

    let f = Fixture::new();
    let gate = f.0.join("release");
    let reporter = ProgressReporter::default();
    let runner = f.runner().with_progress(reporter.clone());
    let gate_clone = gate.clone();
    let handle = std::thread::spawn(move || {
        runner.execute(Job::new(
            "/bin/sh",
            [
                "-c",
                &format!(
                    "printf 'Cloning into demo...\\n' >&2; \
                     printf 'Receiving objects:  20%% (2/10)\\r' >&2; \
                     printf 'Receiving objects:  50%% (5/10), 10.00 MiB | 200.00 KiB/s\\r' >&2; \
                     while [ ! -f '{}' ]; do sleep 0.02; done; \
                     printf 'Receiving objects: 100%% (10/10), 20.00 MiB | 250.00 KiB/s, done.\\n' >&2",
                    gate_clone.display()
                ),
            ],
        ))
    });

    let start = Instant::now();
    loop {
        let current = reporter.get();
        if current.percent == Some(50) {
            assert!(current.text.contains("接收对象 50%"), "{current:?}");
            assert!(current.text.contains("200.00 KiB/s"), "{current:?}");
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "timed out waiting for live progress: {current:?}"
        );
        std::thread::sleep(Duration::from_millis(15));
    }
    fs::write(&gate, b"go").unwrap();
    let output = handle.join().unwrap().unwrap();
    assert_eq!(
        reporter.get(),
        Progress {
            text: "接收对象 100% (10/10), 20.00 MiB | 250.00 KiB/s".into(), percent: Some(100)
        }
    );
    assert!(output.stderr.contains("Cloning into demo..."), "{}", output.stderr);
    assert!(output.stderr.contains("100%"), "{}", output.stderr);
    assert!(!output.stderr.contains("20%"), "transient CR frame should collapse: {}", output.stderr);
    assert!(!output.stderr.contains("50%"), "transient CR frame should collapse: {}", output.stderr);

    // Real git clone --progress populates ProgressReporter end-to-end.
    fs::write(f.0.join("hello.txt"), "hello world\n").unwrap();
    f.git(&["add", "."]);
    f.git(&["commit", "-qm", "init"]);
    let clone_dest = f.0.join("cloned");
    let clone_reporter = ProgressReporter::default();
    let clone_runner = f.runner().with_progress(clone_reporter.clone());
    clone_runner
        .execute(Job::git([
            "clone",
            "--progress",
            "--no-local",
            "--",
            f.0.to_str().unwrap(),
            clone_dest.to_str().unwrap(),
        ]))
        .unwrap();
    let final_progress = clone_reporter.get();
    assert!(!final_progress.text.is_empty(), "expected real git clone --progress output");
    assert_eq!(final_progress.percent, Some(100), "{final_progress:?}");
}

#[test]
fn ai_staged_initial_partial_and_binary() {
    use gitaa::ai::Staged;
    let f = Fixture::new();
    assert!(Staged::read(&f.runner()).is_err());
    fs::write(f.0.join("icon [a]*.bin"), b"bin\0ary").unwrap();
    f.git(&["add", "."]);
    assert!(matches!(Staged::read(&f.runner()), Err(e) if e.contains("只有二进制")));
    fs::write(f.0.join("icon abc.bin"), "staged only\n").unwrap();
    f.git(&["add", "."]);
    fs::write(f.0.join("icon abc.bin"), "unstaged secret\n").unwrap();
    fs::write(f.0.join("private.txt"), "untracked secret").unwrap();
    let staged = Staged::read(&f.runner()).unwrap();
    assert_eq!(staged.files, ["icon abc.bin"]);
    assert_eq!(staged.skipped, ["icon [a]*.bin"]);
    assert!(staged.patch.contains("staged only"));
    assert!(!staged.patch.contains("[a]*") && !staged.patch.contains("secret"));
    assert_eq!(f.git(&["show", ":icon abc.bin"]), "staged only");
}

#[test]
fn ai_staged_renames_and_large_text_are_complete() {
    use gitaa::ai::{LARGE_DIFF, Staged};
    let f = Fixture::new();
    fs::write(f.0.join("old"), "content\n").unwrap();
    fs::write(f.0.join("old.bin"), b"\0binary").unwrap();
    f.git(&["add", "."]);
    f.git(&["commit", "-qm", "init"]);
    f.git(&["mv", "old", "新\t名字"]);
    f.git(&["mv", "old.bin", "skip.bin"]);
    let content = format!("{}\nend-marker\n", "0123456789\n".repeat(8000));
    fs::write(f.0.join("large.txt"), content).unwrap();
    f.git(&["add", "."]);
    let staged = Staged::read(&f.runner()).unwrap();
    assert_eq!(staged.skipped, ["old.bin → skip.bin"]);
    assert!(staged.files.iter().any(|name| name == "old → 新\\t名字"));
    assert!(staged.patch.contains("rename from old"));
    assert!(staged.patch.len() > LARGE_DIFF && staged.patch.contains("+end-marker"));
    assert!(!staged.patch.contains(".bin"));
}
