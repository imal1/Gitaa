use super::{
    patch::Patch,
    repo::{Commit, Detail, File, Query, RefKind, Reference, Snapshot, Source},
};
use crate::{
    Result,
    runner::{Job, Runner, redact},
};
use serde_json::Value;

/// Mercurial's gpg extension passes gpg.cmd through a shell.
pub fn gpg(config: &crate::config::Config) -> Job {
    let mut job = Job::hg(["--config", "extensions.gpg="]);
    if let Some(path) = config.paths.get("gpg") {
        let quoted = path.replace('\'', "'\\''");
        job = job.arg("--config").arg(format!("gpg.cmd='{quoted}'"));
    }
    job
}
fn records(r: &Runner, j: Job) -> Result<Vec<Value>> {
    let data = r.bytes(j)?;
    if data.is_empty() {
        return Ok(vec![]);
    }
    serde_json::from_slice(&data).map_err(|e| format!("Mercurial 返回的数据无效 {e}"))
}
fn field(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").into()
}
fn files(r: &Runner, job: Job) -> Result<Vec<File>> {
    Ok(records(r, job)?
        .iter()
        .map(|v| {
            let status = field(v, "status").chars().next().unwrap_or('?');
            File {
                path: field(v, "path").into(),
                work: match status {
                    '!' => 'D',
                    'I' => '!',
                    c => c,
                },
                index: '.',
                ..Default::default()
            }
        })
        .collect())
}
pub fn snapshot(r: &Runner) -> Result<Snapshot> {
    let parents = r.text(Job::hg(["parents", "-T", r"{node}\n"]))?;
    let mut s = Snapshot {
        branch: r.text(Job::hg(["branch"]))?,
        head: parents.lines().next().unwrap_or_default().into(),
        ..Default::default()
    };
    if s.head.chars().all(|ch| ch == '0') {
        s.head.clear();
    }
    let mut status = Job::hg(["status", "-Tjson"]);
    if r.config.ignored_files {
        status = status.arg("-mardui");
    }
    s.files = files(r, status)?;
    for (cmd, kind, key) in [
        ("branches", RefKind::Local, "branch"),
        ("tags", RefKind::Tag, "tag"),
        ("bookmarks", RefKind::Bookmark, "bookmark"),
    ] {
        for item in records(r, Job::hg([cmd, "-Tjson"]))? {
            s.refs.push(Reference {
                kind,
                name: field(&item, key),
                oid: field(&item, "node"),
                ..Default::default()
            });
        }
    }
    for item in records(r, Job::hg(["paths", "-Tjson"]))? {
        s.remotes.push((field(&item, "name"), redact(&field(&item, "url"))));
    }
    if let Ok(list) = r.text(Job::hg(["shelve", "--list", "--quiet"])) {
        for l in list.lines() {
            s.refs.push(Reference { kind: RefKind::Shelve, name: l.into(), ..Default::default() });
        }
    }
    s.identity = r.text(Job::hg(["showconfig", "ui.username"]).allow(1)).unwrap_or_default();
    for (file, op) in [
        ("histedit-state", "histedit"),
        ("rebasestate", "rebase"),
        ("graftstate", "graft"),
        ("shelvedstate", "unshelve"),
        ("merge", "merge"),
        ("bisect.state", "bisect"),
    ] {
        if r.dir.join(".hg").join(file).exists() {
            s.operation = op.into();
            break;
        }
    }
    if let Some(second) = parents.lines().nth(1) {
        if s.operation.is_empty() {
            s.operation = "merge".into()
        }
        if s.operation == "merge" {
            s.operation_message =
                format!("合并 {} 到 {}", second.get(..12).unwrap_or(second), s.branch);
        }
    }
    if !s.operation.is_empty() {
        for item in records(r, Job::hg(["resolve", "--list", "-Tjson"]))? {
            let status = item["mergestatus"].as_str().or_else(|| item["status"].as_str()).unwrap_or("");
            let name = field(&item, "path");
            if name.is_empty() {
                continue;
            }
            if status == "U" {
                if let Some(f) = s.files.iter_mut().find(|f| f.path.to_string_lossy() == name) {
                    f.conflict = true
                } else {
                    s.files.push(File {
                        path: name.into(),
                        index: '.',
                        work: 'U',
                        conflict: true,
                        ..Default::default()
                    })
                }
            } else if status == "R" {
                s.resolved.push(name.into())
            }
        }
    }
    Ok(s)
}
pub fn history_request(q: &Query, limit: Option<usize>) -> Job {
    let mut job = if let Some(limit) = limit {
        Job::hg(["log", "-Tjson", "--limit"]).arg(limit.to_string())
    } else {
        Job::hg(["log", "-T", r"{node}\n"])
    };
    if !q.branch.is_empty() {
        job = job.args(["--branch", if q.branch == "HEAD" { "." } else { &q.branch }]);
    }
    if !q.search.is_empty() && q.field != 2 {
        job = job.args([if q.field == 1 { "--user" } else { "--keyword" }, &q.search]);
    }
    if let Some(file) = &q.path {
        job = job.args(["--follow", "--"]).arg(file);
    } else if !q.search.is_empty() && q.field == 2 {
        job = job.arg("--").arg(format!("glob:**/*{}*", q.search));
    }
    job
}
pub fn history(r: &Runner, q: &Query, skip: usize, limit: usize) -> Result<Vec<Commit>> {
    let job = history_request(q, Some(skip.saturating_add(limit)));
    let mut out = vec![];
    for item in records(r, job)?.into_iter().skip(skip) {
        let v = |k: &str| {
            item[k]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|n| n.as_str().map(String::from))
                .collect::<Vec<_>>()
        };
        let refs = [v("bookmarks"), v("tags")].concat();
        let parents = v("parents").into_iter().filter(|p| !p.chars().all(|c| c == '0')).collect();
        let date = crate::vcs::repo::local_date(item["date"][0].as_i64().unwrap_or(0));
        let user = field(&item, "user");
        let (author, email) = user.split_once(" <").unwrap_or((&user, ""));
        out.push(Commit {
            oid: field(&item, "node"),
            parents,
            author: author.into(),
            email: email.trim_end_matches('>').into(),
            date,
            description: field(&item, "desc").lines().next().unwrap_or_default().into(),
            refs,
        });
    }
    Ok(out)
}
pub fn detail(r: &Runner, c: &Commit, compare: Option<&str>) -> Result<Detail> {
    let base = compare.unwrap_or("");
    let status = if base.is_empty() {
        Job::hg(["status", "--change", &c.oid, "-Tjson"])
    } else {
        Job::hg(["status", "-r", base, "-r", &c.oid, "-Tjson"])
    };
    let description = r.text(Job::hg([
        "log",
        "-r",
        &c.oid,
        "-T",
        r"提交: {rev}:{node}\n分支: {branch}\n作者: {author}\n日期: {date|isodate}\n\n{desc}",
    ]))?;
    Ok(Detail {
        description,
        files: files(r, status)?,
        base: base.into(),
        oid: c.oid.clone(),
        ..Default::default()
    })
}
pub fn diff(r: &Runner, file: &File, source: &Source) -> Result<Patch> {
    let mut j = Job::hg(["diff", "--git", "-U"]).arg(r.config.context.to_string());
    if r.config.ignore_spaces {
        j = j.arg("-w")
    }
    if let Source::Revision { base, oid } = source {
        j = if base.is_empty() { j.args(["--change", oid]) } else { j.args(["-r", base, "-r", oid]) };
    }
    if file.untracked() {
        j = Job::git(["diff", "--no-index", "--", "/dev/null"]).allow(1)
    } else {
        j = j.arg("--");
    }
    let out = r.execute(j.arg(&file.path).with_limit(12 * 1024 * 1024))?;
    Ok(Patch::parse(out.stdout, out.truncated))
}
