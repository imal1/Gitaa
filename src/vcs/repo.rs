use super::patch::Patch;
use crate::{
    Result,
    runner::{Job, Runner, redact},
};
use std::{
    ffi::OsString,
    fs,
    os::unix::ffi::OsStringExt,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Git,
    Hg,
}
impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Git => "Git",
            Self::Hg => "Mercurial",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Repository {
    pub root: PathBuf,
    pub kind: Kind,
    pub bare: bool,
}
impl Repository {
    pub fn discover(candidate: &Path) -> Result<Self> {
        let Ok(path) = candidate.canonicalize() else {
            return Err(format!("目录不存在 {}", candidate.display()));
        };
        for d in path.ancestors() {
            if d.join(".git").is_dir() || d.join(".git").is_file() {
                return Ok(Self { root: d.to_owned(), kind: Kind::Git, bare: false });
            }
            if d.join(".hg").is_dir() {
                return Ok(Self { root: d.to_owned(), kind: Kind::Hg, bare: false });
            }
            if d.join("HEAD").is_file() && d.join("objects").is_dir() && d.join("refs").is_dir() {
                return Ok(Self { root: d.to_owned(), kind: Kind::Git, bare: true });
            }
        }
        Err(format!("{} 不是 Git 或 Mercurial 仓库", candidate.display()))
    }
    pub fn is_git(&self) -> bool {
        self.kind == Kind::Git
    }
}
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct File {
    pub path: PathBuf,
    pub previous: Option<PathBuf>,
    pub index: char,
    pub work: char,
    pub conflict: bool,
}
/// A path is only escaped for single-line labels. Keep PathBuf for every command.
pub fn path_label(path: &Path) -> String {
    let text = path.to_string_lossy();
    let quote =
        |c: char| c.is_control() || matches!(c,'\\'|'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}');
    if !text.chars().any(quote) {
        return text.into_owned();
    }
    let mut label = String::with_capacity(text.len());
    for c in text.chars() {
        if quote(c) { label.extend(c.escape_debug()) } else { label.push(c) }
    }
    label
}
impl File {
    pub fn name(&self) -> String {
        if let Some(old) = &self.previous {
            format!("{} → {}", path_label(old), path_label(&self.path))
        } else {
            path_label(&self.path)
        }
    }
    pub fn whole(&self) -> bool {
        self.index == '='
    }
    pub fn staged(&self) -> bool {
        !self.whole() && !self.conflict && !matches!(self.index, ' ' | '.' | '?' | '!' | '\0')
    }
    pub fn pending(&self) -> bool {
        self.conflict || !matches!(self.work, ' ' | '.' | '\0')
    }
    pub fn untracked(&self) -> bool {
        matches!(self.work, '?' | '!')
    }
    pub fn paths(&self) -> impl Iterator<Item = &PathBuf> {
        self.previous.iter().chain(std::iter::once(&self.path))
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RefKind {
    #[default]
    Local,
    Remote,
    Tag,
    Stash,
    Module,
    Subtree,
    Bookmark,
    Shelve,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reference {
    pub kind: RefKind,
    pub name: String,
    pub oid: String,
    pub upstream: String,
    pub title: String,
    /// For annotated tags the signature belongs to the tag object, not its target.
    pub tag_object: Option<String>,
}
impl Reference {
    pub fn qualified(&self) -> String {
        let prefix = match self.kind {
            RefKind::Local => "refs/heads/",
            RefKind::Remote => "refs/remotes/",
            RefKind::Tag => "refs/tags/",
            _ => "",
        };
        format!("{prefix}{}", self.name)
    }
}
/// Cheap identity check for changed worktree paths already scanned for
/// modification dates. No file contents or symlink targets are read here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkEntry {
    dev: u64,
    ino: u64,
    mode: u32,
    len: u64,
    modified: Option<std::time::SystemTime>,
    change: (i64, i64),
}
impl WorkEntry {
    fn inspect(path: &Path) -> Option<Self> {
        use std::os::unix::fs::MetadataExt;
        let m = fs::symlink_metadata(path).ok()?;
        Some(Self {
            dev: m.dev(),
            ino: m.ino(),
            mode: m.mode(),
            len: m.len(),
            modified: m.modified().ok(),
            change: (m.ctime(), m.ctime_nsec()),
        })
    }
}
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub branch: String,
    pub head: String,
    pub upstream: String,
    pub ahead: usize,
    pub behind: usize,
    pub clean: Vec<File>,
    pub files: Vec<File>,
    pub refs: Vec<Reference>,
    pub remotes: Vec<(String, String)>,
    pub push_urls: std::collections::BTreeMap<String, Vec<String>>,
    pub work_stamp: String,
    pub operation: String,
    pub identity: String,
    pub template: String,
    pub operation_message: String,
    /// Staged porcelain records contain index object IDs even if file names and XY are unchanged.
    pub staged_records: Vec<u8>,
    pub resolved: Vec<PathBuf>,
    pub work_entries: std::collections::HashMap<PathBuf, Option<WorkEntry>>,
    pub flow: std::collections::BTreeMap<String, String>,
    pub sign_commits: bool,
    pub template_path: String,
    pub signing_key: String,
    pub signing_format: String,
    pub allowed_signers: String,
    pub credentials_helper: String,
    pub push_default: String,
    pub autocrlf: String,
    pub comment: String,
}
impl Snapshot {
    pub fn initial_message(&self) -> &str {
        if self.operation_message.is_empty() { &self.template } else { &self.operation_message }
    }
    pub fn verify_commit(&self, current: &Self, including_work: bool) -> Result<()> {
        if self.head != current.head
            || self.branch != current.branch
            || self.operation != current.operation
        {
            return Err("仓库 HEAD、分支或操作状态已变化，请重新检查。".into());
        }
        if self.staged_records != current.staged_records || current.files.iter().any(|f| f.conflict) {
            return Err("暂存区或冲突状态已变化，请重新检查后提交。".into());
        }
        if including_work && (self.files != current.files || self.work_entries != current.work_entries)
        {
            return Err("工作区文件已变化，请重新检查后提交。".into());
        }
        Ok(())
    }
    pub fn verify_restore(&self, current: &Self, paths: &[PathBuf]) -> Result<()> {
        if self.head != current.head
            || self.branch != current.branch
            || self.operation != current.operation
            || self.staged_records != current.staged_records
        {
            return Err("提交或暂存区已变化，已停止丢弃操作。请刷新后重新检查。".into());
        }
        for path in paths {
            if self.work_entries.get(path) != current.work_entries.get(path) {
                return Err(format!("文件已变化，已停止丢弃操作。\n{}", path_label(path)));
            }
        }
        Ok(())
    }
    pub fn count(&self, staged: bool) -> usize {
        self.files.iter().filter(|f| if staged { f.staged() } else { f.pending() }).count()
    }
    pub fn at(&self, k: RefKind, name: &str) -> Option<&Reference> {
        self.refs.iter().find(|r| r.kind == k && r.name == name)
    }
    pub fn remote_ref<'a>(&'a self, upstream: &'a str) -> Option<(&'a str, &'a str)> {
        self.remotes
            .iter()
            .filter_map(|(name, _)| {
                upstream.strip_prefix(name)?.strip_prefix('/').map(|branch| (name.as_str(), branch))
            })
            .max_by_key(|(name, _)| name.len())
    }
    pub fn verify_destructive_change(&self, current: &Self) -> Result<()> {
        if self.branch != current.branch
            || self.head != current.head
            || self.operation != current.operation
            || self.files != current.files
            || self.work_entries != current.work_entries
            || self.staged_records != current.staged_records
            || self.resolved != current.resolved
            || self.refs.len() != current.refs.len()
            || self.refs.iter().zip(&current.refs).any(|(a, b)| {
                a.oid != b.oid || a.kind != b.kind || a.name != b.name || a.upstream != b.upstream
            })
        {
            return Err("确认期间仓库内容或引用已变化。已停止操作，请刷新后重新检查。".into());
        }
        Ok(())
    }
    pub fn hg_path(&self, push: bool) -> &str {
        let has = |name: &str| self.remotes.iter().any(|(n, _)| n == name);
        if push && has("default-push") {
            "default-push"
        } else if has("default") {
            "default"
        } else {
            self.remotes.first().map_or("default", |(n, _)| n.as_str())
        }
    }
    pub fn remote(&self) -> &str {
        self.remote_ref(&self.upstream)
            .map(|(name, _)| name)
            .or_else(|| {
                self.remotes
                    .iter()
                    .find(|(n, _)| n == "origin")
                    .or_else(|| self.remotes.first())
                    .map(|(n, _)| n.as_str())
            })
            .unwrap_or("origin")
    }
}
#[derive(Debug, Clone, Default)]
pub struct Commit {
    pub oid: String,
    pub parents: Vec<String>,
    pub author: String,
    pub date: String,
    pub email: String,
    pub description: String,
    pub refs: Vec<String>,
}
impl Commit {
    pub fn short(&self) -> &str {
        self.oid.get(..7).unwrap_or(&self.oid)
    }
}
#[derive(Default, Clone, Debug)]
pub struct Detail {
    pub description: String,
    pub files: Vec<File>,
    pub base: String,
    pub oid: String,
    pub untracked_oid: String,
}
impl Detail {
    pub fn source(&self, file: &File) -> Source {
        if file.index == '?' && !self.untracked_oid.is_empty() {
            return Source::Revision { base: String::new(), oid: self.untracked_oid.clone() };
        }
        Source::Revision { base: self.base.clone(), oid: self.oid.clone() }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Source {
    #[default]
    Work,
    Index,
    Revision {
        base: String,
        oid: String,
    },
}
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    pub branch: String,
    pub search: String,
    pub field: usize,
    pub path: Option<PathBuf>,
    pub all_remotes: bool,
    pub date_order: bool,
}
fn str0(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}
fn raw_path(bytes: &[u8]) -> PathBuf {
    OsString::from_vec(bytes.to_vec()).into()
}
pub fn parse_status(bytes: &[u8]) -> Result<Snapshot> {
    let mut state = Snapshot::default();
    let mut it = bytes.split(|&x| x == 0);
    while let Some(entry) = it.next() {
        if entry.is_empty() {
            continue;
        }
        if entry.starts_with(b"# ") {
            let text = str0(entry);
            if let Some(x) = text.strip_prefix("# branch.head ") {
                state.branch = x.into()
            }
            if let Some(x) = text.strip_prefix("# branch.oid ").filter(|&x| x != "(initial)") {
                state.head = x.into()
            }
            if let Some(x) = text.strip_prefix("# branch.upstream ") {
                state.upstream = x.into()
            }
            if let Some(x) = text.strip_prefix("# branch.ab ") {
                let mut parts = x.split_whitespace();
                state.ahead =
                    parts.next().unwrap_or_default().trim_start_matches('+').parse().unwrap_or(0);
                state.behind =
                    parts.next().unwrap_or_default().trim_start_matches('-').parse().unwrap_or(0);
            }
            continue;
        }
        let cols = match entry[0] {
            b'1' => 9,
            b'2' => 10,
            b'u' => 11,
            b'?' | b'!' => 2,
            _ => continue,
        };
        let mut fields = entry.splitn(cols, |&b| b == b' ');
        fields.next();
        let (index, work, path) = if cols == 2 {
            ('.', entry[0] as char, fields.next())
        } else {
            let xy = fields.next().filter(|v| v.len() == 2).ok_or("无法解析 Git 状态")?;
            (xy[0] as char, xy[1] as char, fields.nth(cols - 3))
        };
        let previous = if entry[0] == b'2' {
            Some(raw_path(it.next().ok_or("重命名缺少源路径")?))
        } else {
            None
        };
        if !matches!(index, '.' | ' ' | '!' | '?') {
            state.staged_records.extend_from_slice(entry);
            state.staged_records.push(0);
            if let Some(path) = &previous {
                state.staged_records.extend_from_slice(path.as_os_str().as_encoded_bytes());
                state.staged_records.push(0);
            }
        }
        state.files.push(File {
            index,
            work,
            path: raw_path(path.ok_or("缺少文件路径")?),
            previous,
            conflict: entry[0] == b'u',
        });
    }
    Ok(state)
}
pub fn git_remotes(r: &Runner) -> Result<Vec<(String, String)>> {
    read_remotes(r, &mut Default::default())
}
fn read_remotes(
    r: &Runner,
    push_urls: &mut std::collections::BTreeMap<String, Vec<String>>,
) -> Result<Vec<(String, String)>> {
    let mut remotes = vec![];
    for line in r.text(Job::git(["remote", "-v"]))?.lines() {
        let Some((name, tail)) = line.split_once('\t') else { continue };
        if let Some(url) = tail.strip_suffix(" (push)") {
            push_urls.entry(name.to_string()).or_default().push(redact(url));
        } else if let Some((url, _)) = tail.rsplit_once(" (fetch)") {
            remotes.push((name.into(), redact(url)));
        }
    }
    Ok(remotes)
}
fn git_snapshot(r: &Runner, bare: bool) -> Result<Snapshot> {
    let mut s = if bare {
        Snapshot {
            branch: r.text(Job::git(["symbolic-ref", "--short", "HEAD"]).allow(1)).unwrap_or_default(),
            head: r.text(Job::git(["rev-parse", "-q", "--verify", "HEAD"]).allow(1))?,
            ..Default::default()
        }
    } else {
        let mut job = Job::git([
            "status",
            "--porcelain=v2",
            "-z",
            "--branch",
            "--untracked-files=all",
            "--renames",
        ]);
        if r.config.ignored_files {
            job = job.arg("--ignored=matching")
        }
        parse_status(&r.bytes(job)?)?
    };
    let refs = r.text(Job::git([
        "for-each-ref",
        "--sort=version:refname",
        "--format=%(refname)%00%(objectname)%00%(upstream:short)%00%(symref)%00%(*objectname)",
        "refs/heads",
        "refs/tags",
        "refs/remotes",
    ]))?;
    for line in refs.lines() {
        let fields: Vec<_> = line.split('\0').collect();
        if fields.len() < 5 || !fields[3].is_empty() {
            continue;
        }
        let Some((_, kind, name)) = [
            ("refs/heads/", RefKind::Local),
            ("refs/remotes/", RefKind::Remote),
            ("refs/tags/", RefKind::Tag),
        ]
        .into_iter()
        .find_map(|(prefix, k)| fields[0].strip_prefix(prefix).map(|name| (prefix, k, name))) else {
            continue;
        };
        s.refs.push(Reference {
            kind,
            name: name.into(),
            oid: if fields[4].is_empty() { fields[1] } else { fields[4] }.into(),
            upstream: fields[2].into(),
            title: String::new(),
            tag_object: (kind == RefKind::Tag && !fields[4].is_empty()).then(|| fields[1].into()),
        });
    }
    s.remotes = read_remotes(r, &mut s.push_urls)?;
    let git_dir = PathBuf::from(r.text(Job::git(["rev-parse", "--absolute-git-dir"]))?);
    for (name, value) in [
        ("rebase-merge", "rebase"),
        ("rebase-apply/applying", "am"),
        ("rebase-apply", "rebase"),
        ("MERGE_HEAD", "merge"),
        ("CHERRY_PICK_HEAD", "cherry-pick"),
        ("REVERT_HEAD", "revert"),
        ("BISECT_LOG", "bisect"),
    ] {
        if git_dir.join(name).exists() {
            s.operation = value.into();
            break;
        }
    }
    if !bare {
        if !s.operation.is_empty() {
            let entries = r.bytes(Job::git(["ls-files", "--resolve-undo", "-z"]))?;
            for row in entries.split_terminator_zero() {
                let Some(path) = row.splitn(2, |b| *b == b'\t').nth(1) else { continue };
                let path = raw_path(path);
                if s.resolved.last() != Some(&path) {
                    s.resolved.push(path)
                }
            }
        }
        if matches!(s.operation.as_str(), "merge" | "cherry-pick" | "revert") {
            let path = git_dir.join("MERGE_MSG");
            if path.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() < 1_048_576) {
                s.operation_message = fs::read_to_string(path).unwrap_or_default();
            }
        }
        for line in r.text(Job::git(["stash", "list", "--format=%gd%x00%H%x00%gs%x00%cr"]))?.lines() {
            let f: Vec<_> = line.split('\0').collect();
            if f.len() >= 4 {
                s.refs.push(Reference {
                    kind: RefKind::Stash,
                    name: f[0].into(),
                    oid: f[1].into(),
                    title: format!("{} · {}", f[2], f[3]),
                    ..Default::default()
                });
            }
        }
        if r.dir.join(".gitmodules").is_file() {
            let modules = r.text(
                Job::git([
                    "config",
                    "-z",
                    "--file",
                    ".gitmodules",
                    "--get-regexp",
                    r"^submodule\..*\.path$",
                ])
                .allow(1),
            )?;
            for line in modules.split_terminator('\0') {
                if let Some((_, path)) = line.split_once('\n') {
                    s.refs.push(Reference {
                        kind: RefKind::Module,
                        name: path.into(),
                        ..Default::default()
                    });
                }
            }
        }
        let cfg=r.text(Job::git(["config","-z","--get-regexp",r"^(core\.(autocrlf|commentchar|commentstring)|user\.(name|email|signingkey)|gpg\.(format|ssh\.allowedsignersfile)|credential\.helper|push\.default|commit\.(template|gpgsign)|gitflow\.(branch|prefix)\..*|gitaa\.subtree\..*\.path)$"]).allow(1))?;
        let (mut name, mut email) = ("", "");
        for line in cfg.split_terminator('\0') {
            let Some((key, val)) = line.split_once('\n') else { continue };
            match key {
                "user.name" => name = val,
                "user.email" => email = val,
                "user.signingkey" => s.signing_key = val.to_owned(),
                "gpg.format" => s.signing_format = val.to_owned(),
                "gpg.ssh.allowedsignersfile" => s.allowed_signers = val.to_owned(),
                "credential.helper" => {
                    s.credentials_helper = if val.starts_with('!') {
                        "自定义凭据工具".into()
                    } else {
                        val.to_owned()
                    }
                }
                "push.default" => s.push_default = val.to_owned(),
                "core.commentchar" | "core.commentstring" => s.comment = val.to_string(),
                "core.autocrlf" => {
                    s.autocrlf = match val.to_ascii_lowercase().as_str() {
                        "true" | "1" | "on" | "yes" => "true",
                        "input" => "input",
                        _ => "false",
                    }
                    .to_owned()
                }
                "commit.gpgsign" => {
                    s.sign_commits =
                        matches!(val.to_ascii_lowercase().as_str(), "yes" | "true" | "on" | "1")
                }
                key if key.starts_with("gitflow.") => {
                    s.flow.insert(key[8..].to_owned(), val.into());
                }
                "commit.template" => {
                    s.template_path = val.to_owned();
                    let template = r.dir.join(crate::config::expand(val));
                    if fs::metadata(&template).is_ok_and(|m| m.is_file() && m.len() < 1_048_576) {
                        s.template = fs::read_to_string(template).unwrap_or_default()
                    }
                }
                _ => s.refs.push(Reference {
                    kind: RefKind::Subtree,
                    name: val.into(),
                    ..Default::default()
                }),
            }
        }
        s.identity = format!("{name} <{email}>");
    }
    Ok(s)
}
pub fn snapshot(r: &Runner, repo: &Repository) -> Result<Snapshot> {
    let mut s = if repo.is_git() { git_snapshot(r, repo.bare)? } else { super::hg::snapshot(r)? };
    if !repo.bare && r.config.list_tracked {
        let dirty = s.files.iter().flat_map(|f| f.paths()).collect::<std::collections::HashSet<_>>();
        s.clean = super::content::manifest(r, repo.is_git(), None)?
            .into_iter()
            .filter(|f| !dirty.contains(&f.path))
            .collect();
    }
    let mut stamp = None;
    for file in &s.files {
        for path in file.paths() {
            let entry = WorkEntry::inspect(&repo.root.join(path));
            if file.work != '!' && *path == file.path {
                stamp = stamp.max(entry.and_then(|s| s.modified));
            }
            s.work_entries.insert(path.clone(), entry);
        }
    }
    if let Some(time) = stamp.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()) {
        s.work_stamp = local_date(time.as_secs() as i64)
    }
    Ok(s)
}
pub fn history(
    r: &Runner,
    repo: &Repository,
    q: &Query,
    skip: usize,
    limit: usize,
) -> Result<Vec<Commit>> {
    if !repo.is_git() {
        return super::hg::history(r, q, skip, limit);
    }
    load_history(r, history_request(r, q, Some((skip, limit)))?)
}
fn history_request(r: &Runner, q: &Query, page: Option<(usize, usize)>) -> Result<Job> {
    if !q.branch.is_empty() && q.branch.starts_with('-') {
        return Err("无效分支名".into());
    }
    let mut job = if let Some((skip, limit)) = page {
        Job::git([
            "--literal-pathspecs",
            "log",
            "-z",
            "--no-color",
            "--no-show-signature",
            "--decorate=short",
            "--date=format-local:%Y-%m-%d %H:%M",
            "--format=%H%x00%P%x00%an%x00%ae%x00%ad%x00%s%x00%D",
        ])
        .arg(format!("--skip={skip}"))
        .arg(format!("--max-count={limit}"))
    } else {
        Job::git([
            "--literal-pathspecs",
            "log",
            "--format=%H",
            "--no-color",
            "--no-show-signature",
            "--no-decorate",
        ])
    };
    job = job.arg(if q.date_order { "--date-order" } else { "--topo-order" });
    if !q.search.is_empty() {
        match q.field {
            0 => job = job.args(["-i", "--fixed-strings"]).arg(format!("--grep={}", q.search)),
            1 => job = job.args(["-i", "--fixed-strings"]).arg(format!("--author={}", q.search)),
            3 => job = job.arg(format!("-S{}", q.search)),
            _ => {}
        }
    }
    if q.path.is_some() {
        job = job.arg("--follow");
    }
    if !q.branch.is_empty() {
        job = job.arg(&q.branch)
    } else {
        job = job.args(["--branches", "--tags"]);
        if q.all_remotes {
            job = job.arg("--remotes")
        }
        if r.execute(Job::git(["rev-parse", "--verify", "-q", "HEAD"]).allow(1))?.status == 0 {
            job = job.arg("HEAD")
        }
    }
    job = job.arg("--");
    if let Some(path) = &q.path {
        job = job.arg(path)
    } else if q.field == 2 && !q.search.is_empty() {
        // Use Git's glob matcher only for the explicitly requested filename search.
        job.args.remove(0);
        job = job.arg(format!(":(icase)*{}*", q.search));
    }
    Ok(job)
}
fn load_history(r: &Runner, job: Job) -> Result<Vec<Commit>> {
    let blob = r.bytes(job)?;
    let mut parts = blob.split_terminator_zero();
    let mut rows = Vec::new();
    while let Some(oid) = parts.next() {
        let mut field = || parts.next().map(str0).ok_or_else(|| "提交记录不完整".to_string());
        let parents = field()?.split_ascii_whitespace().map(String::from).collect();
        let author = field()?;
        let email = field()?;
        let date = field()?;
        let description = field()?;
        let refs = field()?
            .split(", ")
            .filter(|x| !x.is_empty())
            .map(|s| s.trim_start_matches("HEAD -> ").to_owned())
            .collect();
        rows.push(Commit { oid: str0(oid), parents, author, email, date, description, refs });
    }
    Ok(rows)
}
trait Records {
    fn split_terminator_zero(&self) -> impl Iterator<Item = &[u8]>;
}
impl Records for [u8] {
    fn split_terminator_zero(&self) -> impl Iterator<Item = &[u8]> {
        self.split(|&b| b == 0).take(self.iter().filter(|&&b| b == 0).count())
    }
}
pub fn valid_oid(oid: &str) -> bool {
    matches!(oid.len(), 40 | 64) && oid.bytes().all(|c| c.is_ascii_hexdigit())
}
/// Use the object selected in the snapshot, even if a reference moved afterwards.
pub fn signature_report(r: &Runner, oid: &str, tag: bool) -> Result<String> {
    if !valid_oid(oid) {
        return Err("请重新选择要验证的对象。".into());
    }
    let (verb, kind) = if tag { ("verify-tag", "标签") } else { ("verify-commit", "提交") };
    let check =
        r.execute(Job::git(["--no-replace-objects", verb, "--", oid]).allow(1).with_limit(256 * 1024))?;
    let outcome = if check.status == 0 {
        "Git 签名验证通过"
    } else {
        "签名未通过验证，请检查是否已签名及本机的验证配置。"
    };
    let detail = check.message();
    Ok(format!("{outcome}\n{kind}对象  {oid}\n\n{detail}"))
}

pub fn tag_report(r: &Runner, reference: &Reference) -> Result<String> {
    if reference.kind != RefKind::Tag || !valid_oid(&reference.oid) {
        return Err("请选择 Git 标签。".into());
    }
    let label = reference.qualified();
    let Some(object) = &reference.tag_object else {
        return Ok(format!("{label}\n轻量标签  {}\n轻量标签不含独立签名。", reference.oid));
    };
    if !valid_oid(object) {
        return Err("标签对象无效。".into());
    }
    let raw = r.execute(
        Job::git(["--no-replace-objects", "cat-file", "tag", object]).with_limit(256 * 1024),
    )?;
    let suffix = if raw.truncated { "\n\n已截断标签说明。" } else { "" };
    Ok(format!("{label}\n标签对象  {object}\n\n{}{suffix}", raw.text()))
}

fn revision_job(base: &str, oid: &str, options: &[&str]) -> Result<Job> {
    if !valid_oid(oid) || (!base.is_empty() && !valid_oid(base)) {
        return Err("提交标识不正确".into());
    }
    let job = if base.is_empty() {
        Job::git(["--literal-pathspecs", "diff-tree", "--root", "--no-commit-id", "-r"])
    } else {
        Job::git(["--literal-pathspecs", "diff"])
    };
    let job = job.args(options);
    Ok(if base.is_empty() { job.arg(oid) } else { job.args([base, oid]) })
}
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiffStat {
    pub added: u64,
    pub deleted: u64,
    pub binary: usize,
}
pub fn statistics(r: &Runner, base: &str, oid: &str) -> Result<DiffStat> {
    let job = revision_job(
        base,
        oid,
        &["--numstat", "-z", "--no-ext-diff", "--no-textconv", "--find-renames"],
    )?
    .arg("--");
    let data = r.bytes(job)?;
    let mut entries = data.split_terminator_zero();
    let mut stat = DiffStat::default();
    while let Some(record) = entries.next() {
        let mut parts = record.splitn(3, |&b| b == b'\t');
        let (Some(a), Some(d), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
            return Err("变更计数格式错误".into());
        };
        // -z places both raw paths in separate NUL records on rename or copy.
        if path.is_empty() {
            entries.next().and_then(|_| entries.next()).ok_or("缺少重命名的文件路径")?;
        }
        if (a, d) == (b"-".as_slice(), b"-".as_slice()) {
            stat.binary += 1;
            continue;
        }
        let number = |v: &[u8]| {
            std::str::from_utf8(v).ok().and_then(|s| s.parse::<u64>().ok()).ok_or("无法读取变更行数")
        };
        stat.added = stat.added.saturating_add(number(a)?);
        stat.deleted = stat.deleted.saturating_add(number(d)?);
    }
    Ok(stat)
}
pub fn detail(r: &Runner, repo: &Repository, commit: &Commit, compare: Option<&str>) -> Result<Detail> {
    if !repo.is_git() {
        return super::hg::detail(r, commit, compare);
    }
    let oid = &commit.oid;
    if !valid_oid(oid) {
        return Err("提交标识不正确".into());
    }
    let base = compare.or_else(|| commit.parents.first().map(String::as_str)).unwrap_or_default();
    let mut description = r.text(Job::git([
        "show",
        "-s",
        "--no-show-signature",
        "--abbrev=10",
        "--format=提交: %H [%h]%n父级: %p%n作者: %an <%ae>%n日期: %ad%n提交者: %cn%n%n%B",
        "--date=iso-local",
        oid,
        "--",
    ]))?;
    let tags = commit.refs.iter().filter_map(|name| name.strip_prefix("tag: ")).collect::<Vec<_>>();
    if !tags.is_empty()
        && let Some(pos) = description.find("\n\n")
    {
        description.insert_str(pos, &format!("\n标签: {}", tags.join(", ")));
    }
    let bytes =
        r.bytes(revision_job(base, oid, &["--name-status", "-z", "--find-renames"])?.arg("--"))?;
    let mut parts = bytes.split_terminator_zero();
    let mut files = vec![];
    while let Some(status) = parts.next() {
        let index = *status.first().ok_or("缺少状态")? as char;
        let previous = if matches!(index, 'R' | 'C') {
            Some(raw_path(parts.next().ok_or("缺少源路径")?))
        } else {
            None
        };
        let path = raw_path(parts.next().ok_or("缺少目标路径")?);
        files.push(File { index, path, previous, ..Default::default() });
    }
    Ok(Detail { description, oid: oid.clone(), base: base.into(), files, ..Default::default() })
}
pub fn diff(r: &Runner, repo: &Repository, file: &File, src: &Source) -> Result<Patch> {
    if file.whole() {
        return super::content::whole_file(r, repo, file, src);
    }
    if !repo.is_git() {
        return super::hg::diff(r, file, src);
    }
    let options = [
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "--no-renames",
    ];
    let is_new = src == &Source::Work && file.untracked();
    let mut job = match src {
        Source::Work if is_new => {
            Job::git(["--literal-pathspecs", "diff", "--no-index"]).args(options).allow(1)
        }
        Source::Work => Job::git(["--literal-pathspecs", "diff"]).args(options),
        Source::Index => Job::git(["--literal-pathspecs", "diff", "--cached"]).args(options),
        Source::Revision { base, oid } => revision_job(base, oid, &options)?,
    };
    job = job.arg(format!("-U{}", r.config.context));
    if r.config.ignore_spaces {
        job = job.arg("--ignore-all-space")
    }
    job = job.arg("--");
    if is_new {
        job = job.arg("/dev/null")
    }
    if src != &Source::Work && file.previous.is_some() {
        job.args.retain(|a| a != "--no-renames");
        let pos = job.args.iter().position(|a| a == "--").unwrap();
        job.args.insert(pos, "--find-renames".into());
        job = job.args(file.paths());
    } else {
        job = job.arg(&file.path)
    }
    let out = r.execute(job.with_limit(12 * 1024 * 1024))?;
    Ok(Patch::parse(out.stdout, out.truncated))
}
/// Locate a commit using the same ordering as the complete, unfiltered history.
pub fn locate(r: &Runner, repo: &Repository, oid: &str, date_order: bool) -> Result<Option<usize>> {
    if !valid_oid(oid) {
        return Err("提交标识不正确".into());
    }
    locate_in(r, repo, oid, &Query { date_order, all_remotes: true, ..Default::default() })
}
pub fn locate_in(r: &Runner, repo: &Repository, oid: &str, q: &Query) -> Result<Option<usize>> {
    if !valid_oid(oid) {
        return Ok(None);
    }
    let job = if repo.is_git()
        && (!q.all_remotes || !q.branch.is_empty() || !q.search.is_empty() || q.path.is_some())
    {
        history_request(r, q, None)?
    } else if repo.is_git() {
        let mut j = Job::git([
            "rev-list",
            if q.date_order { "--date-order" } else { "--topo-order" },
            "--branches",
            "--tags",
            "--remotes",
        ]);
        if r.execute(Job::git(["rev-parse", "--verify", "-q", "HEAD"]).allow(1))?.status == 0 {
            j = j.arg("HEAD")
        }
        j.arg("--")
    } else {
        super::hg::history_request(q, None)
    };
    let out = r.execute(job)?;
    Ok(out.stdout.split(|b| *b == b'\n').position(|v| v == oid.as_bytes()))
}
pub fn resolve(r: &Runner, repo: &Repository, spec: &str) -> Result<String> {
    let id = if repo.is_git() {
        r.text(Job::git(["rev-parse", "--verify", "--end-of-options", &format!("{spec}^{{commit}}")]))?
    } else {
        r.text(Job::hg(["log", "-r", spec, "-T", "{node}"]))?
    };
    if valid_oid(&id) { Ok(id) } else { Err("找不到唯一的提交".into()) }
}
pub fn stage(repo: &Repository, files: &[File], add: bool, unborn: bool) -> Result<Job> {
    if files.is_empty() {
        return Err("请先选择文件".into());
    }
    if !repo.is_git() {
        return Ok(
            Job::hg([if add { "add" } else { "forget" }, "--"]).args(files.iter().map(|f| &f.path))
        );
    }
    let mut job = if add {
        Job::git(["--literal-pathspecs", "add", "-A"])
    } else if unborn {
        Job::git(["--literal-pathspecs", "rm", "--cached", "-r", "-f"])
    } else {
        Job::git(["--literal-pathspecs", "restore", "--staged"])
    };
    if add && files.iter().any(|f| f.work == '!') {
        job = job.arg("--force")
    }
    let mut paths = Vec::new();
    for f in files {
        if !add && let Some(prev) = &f.previous {
            paths.push(prev)
        }
        paths.push(&f.path);
    }
    if paths.iter().any(|p| {
        p.as_os_str().is_empty()
            || p.components().any(|c| !matches!(c, std::path::Component::Normal(_)))
    }) {
        return Err("文件必须位于当前仓库中".into());
    }
    if paths.iter().map(|p| p.as_os_str().len() + 1).sum::<usize>() > 65536 {
        let mut data = vec![];
        for p in paths {
            data.extend_from_slice(p.as_os_str().as_encoded_bytes());
            data.push(0)
        }
        Ok(job.args(["--pathspec-from-file=-", "--pathspec-file-nul"]).input(data))
    } else {
        Ok(job.arg("--").args(paths))
    }
}
pub fn local_date(seconds: i64) -> String {
    // localtime_r fills the caller-provided buffer without global shared storage.
    let mut tm = std::mem::MaybeUninit::<libc::tm>::uninit();
    let ts = seconds as libc::time_t;
    let tm = unsafe {
        if libc::localtime_r(&ts, tm.as_mut_ptr()).is_null() {
            return String::new();
        }
        tm.assume_init()
    };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min
    )
}
pub fn stash_detail(r: &Runner, repo: &Repository, commit: &Commit) -> Result<Detail> {
    let mut info = detail(r, repo, commit, None)?;
    // In a stash made with -u, untracked paths live in a separate root commit.
    if let Some(id) = commit.parents.get(2).filter(|id| valid_oid(id)) {
        let paths = r.bytes(Job::git(["ls-tree", "-r", "-z", "--name-only", id, "--"]))?;
        info.untracked_oid = id.clone();
        for path in paths.split_terminator_zero() {
            info.files.push(File { index: '?', path: raw_path(path), ..Default::default() })
        }
    }
    Ok(info)
}
pub fn checked_stash(
    r: &Runner,
    repo: &Repository,
    name: &str,
    expected: &str,
    verb: &str,
) -> Result<String> {
    if !matches!(verb, "pop" | "apply" | "drop") || !name.starts_with("stash@{") || !valid_oid(expected)
    {
        return Err("贮藏信息无效".into());
    }
    let current = resolve(r, repo, name)?;
    if current != expected {
        return Err("贮藏列表已变化，请刷新后重新选择。".into());
    }
    let target = if verb == "apply" { expected } else { name };
    r.execute(Job::git(["stash", verb, target])).map(|out| out.message())
}
