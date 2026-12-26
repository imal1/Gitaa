//! Read the two exact file versions represented by a diff, and annotate source
//! lines without depending on locale-specific, human-readable command output.
use super::repo::{File, Repository, Source, local_date, valid_oid};
use crate::{
    Result,
    runner::{Job, Runner},
};
use std::{
    collections::HashMap, ffi::OsString, fs, io::Read, os::unix::fs::OpenOptionsExt, path::Path,
    sync::Arc,
};

const IMAGE_LIMIT: usize = 16 * 1024 * 1024;
#[derive(Debug, Default)]
pub struct Images {
    pub before: Option<Vec<u8>>,
    pub after: Option<Vec<u8>>,
}

pub fn blob(git: bool, revision: &str, path: &Path) -> Job {
    if git {
        let mut name = OsString::from(format!("{revision}:"));
        name.push(path);
        Job::git(["cat-file", "blob"]).arg(name)
    } else {
        Job::hg(["cat", "-r", revision, "--"]).arg(path)
    }
}

fn checked_read(root: &Path, path: &Path, cap: usize, clip: bool) -> Result<Vec<u8>> {
    let full = root.join(path);
    if !full.canonicalize().map_err(|e| e.to_string())?.starts_with(root) {
        return Err("文件不在仓库内".into());
    }
    let f = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(full)
        .map_err(|e| e.to_string())?;
    let metadata = f.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() || (!clip && metadata.len() > cap as u64) {
        return Err("文件类型或大小不适合预览".into());
    }
    let mut data = Vec::with_capacity(metadata.len() as usize);
    f.take(cap as u64 + 1).read_to_end(&mut data).map_err(|e| e.to_string())?;
    if !clip && data.len() > cap {
        return Err("文件太大".into());
    }
    Ok(data)
}
pub fn images(r: &Runner, repo: &Repository, file: &File, source: &Source) -> Option<Images> {
    let extension = file.path.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(
        &*extension,
        "png"
            | "jpg"
            | "jpeg"
            | "tiff"
            | "tif"
            | "webp"
            | "heif"
            | "heic"
            | "bmp"
            | "gif"
            | "ico"
            | "icns"
            | "avif"
    ) {
        return None;
    }
    let git = repo.is_git();
    let old = file.previous.as_deref().unwrap_or(&file.path);
    let read = |rev: &str, path: &Path| r.bytes(blob(git, rev, path).with_limit(IMAGE_LIMIT)).ok();
    let (before, after) = match source {
        Source::Work => {
            let left =
                if file.untracked() { None } else { read(if git { "" } else { "." }, &file.path) };
            (left, checked_read(&repo.root, &file.path, IMAGE_LIMIT, false).ok())
        }
        Source::Index => (read("HEAD", old), read("", &file.path)),
        Source::Revision { base, oid } => {
            let left = if !base.is_empty() {
                read(base, old)
            } else if git {
                None
            } else {
                read(&format!("p1({oid})"), old)
            };
            (left, read(oid, &file.path))
        }
    };
    (before.is_some() || after.is_some()).then_some(Images { before, after })
}

#[derive(Debug, Default)]
pub struct Attribution {
    pub id: String,
    pub author: String,
    pub date: String,
    pub summary: String,
}
#[derive(Debug)]
pub struct AnnotatedLine {
    pub commit: Arc<Attribution>,
    pub original: usize,
    pub code: String,
}
fn parse_git(data: &[u8]) -> Result<Vec<AnnotatedLine>> {
    let mut out = vec![];
    let mut cache = HashMap::new();
    let string = String::from_utf8_lossy(data);
    let mut lines = string.split_terminator('\n');
    while let Some(header) = lines.next() {
        let mut fields = header.split_ascii_whitespace();
        let id = fields.next().filter(|s| valid_oid(s)).ok_or("无法读取逐行追溯的提交信息")?;
        let original = fields.next().and_then(|n| n.parse().ok()).ok_or("无法读取原始行号")?;
        let mut item = Attribution::default();
        let mut text = None;
        for v in lines.by_ref() {
            if let Some(code) = v.strip_prefix('\t') {
                text = Some(code.trim_end_matches('\r').to_string());
                break;
            }
            if let Some(name) = v.strip_prefix("author ") {
                item.author = name.to_owned()
            }
            if let Some(time) = v.strip_prefix("author-time ") {
                item.date = local_date(time.parse().unwrap_or_default())
            }
            if let Some(subject) = v.strip_prefix("summary ") {
                item.summary = subject.to_owned()
            }
        }
        let info = cache.entry(id).or_insert_with(|| {
            if id.bytes().all(|c| c == b'0') {
                item.author = "未提交的更改".to_owned();
                item.date.clear();
                item.summary.clear()
            } else {
                item.id = id.into()
            }
            Arc::new(item)
        });
        out.push(AnnotatedLine {
            commit: Arc::clone(info),
            original,
            code: text.ok_or("逐行追溯结果不完整")?,
        });
    }
    Ok(out)
}
pub fn blame(
    r: &Runner,
    repo: &Repository,
    file: &File,
    source: &Source,
) -> Result<Vec<AnnotatedLine>> {
    let rev = if let Source::Revision { oid, .. } = source { Some(oid.as_str()) } else { None };
    if repo.is_git() {
        let mut job = Job::git(["--literal-pathspecs", "blame", "--porcelain", "--encoding=UTF-8"]);
        if r.config.ignore_spaces {
            job = job.arg("-w")
        }
        if let Some(id) = rev {
            job = job.arg(id)
        } else if *source == Source::Index {
            let data = r.bytes(blob(true, "", &file.path).with_limit(12 * 1024 * 1024))?;
            job = job.args(["--contents", "-"]).input(data)
        }
        let data = r.bytes(job.arg("--").arg(&file.path))?;
        parse_git(&data)
    } else {
        let mut job = Job::hg(["annotate", "-u", "-c", "-d", "-l", "-Tjson"]);
        if let Some(id) = rev {
            job = job.args(["-r", id])
        }
        let data = r.bytes(job.arg("--").arg(&file.path))?;
        let json: serde_json::Value = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
        let mut result = vec![];
        for line in json[0]["lines"].as_array().ok_or("Mercurial 未返回逐行信息")? {
            let node = line["node"].as_str().unwrap_or_default();
            let author =
                line["user"].as_str().unwrap_or_default().split(" <").next().unwrap_or_default();
            let date = local_date(line["date"][0].as_f64().unwrap_or_default() as i64);
            let code =
                line["line"].as_str().unwrap_or_default().trim_end_matches(['\r', '\n']).to_owned();
            let commit = Arc::new(Attribution {
                id: node.into(),
                author: author.into(),
                date,
                summary: String::new(),
            });
            result.push(AnnotatedLine {
                commit,
                original: line["lineno"].as_u64().unwrap_or_default() as usize,
                code,
            });
        }
        Ok(result)
    }
}

/// The repository browser deliberately requests path names only. Git blobs
/// and working files are fetched for the current selection, never the whole tree.
pub fn manifest(r: &Runner, git: bool, revision: Option<&str>) -> Result<Vec<File>> {
    use std::os::unix::ffi::OsStringExt;
    let job = match (git, revision) {
        (true, Some(oid)) => Job::git(["ls-tree", "--name-only", "-r", "-z", oid, "--"]),
        (true, None) => Job::git(["ls-files", "--cached", "-z", "--"]),
        (false, Some(oid)) => Job::hg(["files", "-0", "-r", oid]),
        (false, None) => Job::hg(["files", "-0"]).allow(1),
    };
    Ok(r.bytes(job)?
        .split(|b| *b == 0)
        .filter(|s| !s.is_empty())
        .map(|path| File {
            path: OsString::from_vec(path.to_vec()).into(),
            index: '=',
            work: '=',
            ..Default::default()
        })
        .collect())
}

pub fn whole_file(
    r: &Runner,
    repo: &Repository,
    file: &File,
    source: &Source,
) -> Result<super::patch::Patch> {
    use super::patch::{Line, LineKind, Patch};
    const LIMIT: usize = 12 * 1024 * 1024;
    let (raw, mut truncated) = match source {
        Source::Revision { oid, .. } => {
            let out = r.execute(blob(repo.is_git(), oid, &file.path).with_limit(LIMIT))?;
            (out.stdout, out.truncated)
        }
        _ => {
            let path = repo.root.join(&file.path);
            if path.is_symlink() {
                use std::os::unix::ffi::OsStringExt;
                (fs::read_link(path).map_err(|e| e.to_string())?.into_os_string().into_vec(), false)
            } else {
                let mut data = checked_read(&repo.root, &file.path, LIMIT, true)?;
                let long = data.len() > LIMIT;
                data.truncate(LIMIT);
                (data, long)
            }
        }
    };
    let binary = raw.iter().take(8192).any(|c| *c == 0);
    let mut lines = vec![];
    if !binary {
        let mut start = 0;
        for row in raw.split_inclusive(|c| *c == b'\n') {
            if lines.len() >= 150_000 {
                truncated = true;
                break;
            }
            let end = start + row.len();
            if row.len() > 16384 {
                truncated = true
            }
            lines.push(Line {
                kind: LineKind::Context,
                old: None,
                new: Some(lines.len() + 1),
                range: start..end,
            });
            start = end;
        }
    }
    Ok(Patch { raw, lines, binary, truncated })
}

/// Pick the bytes at the right-hand side of the selection, falling back to the
/// last version that actually contained a deleted file.
pub fn selected_blob(git: bool, file: &File, source: &Source) -> Result<Job> {
    let old = file.previous.as_deref().unwrap_or(&file.path);
    match source {
        Source::Index if file.index == 'D' => Ok(blob(true, "HEAD", old)),
        Source::Index => Ok(blob(true, "", &file.path)),
        Source::Revision { base, oid } if file.index == 'D' || file.work == 'D' => {
            if !base.is_empty() {
                Ok(blob(git, base, old))
            } else if !git {
                Ok(blob(false, &format!("p1({oid})"), old))
            } else {
                Err("这个版本中没有该文件".into())
            }
        }
        Source::Revision { oid, .. } => Ok(blob(git, oid, &file.path)),
        Source::Work if file.work == 'D' => Ok(blob(git, if git { "" } else { "." }, &file.path)),
        _ => Err("请选择已暂存文件或历史版本".into()),
    }
}

pub struct PreviewFile(std::path::PathBuf);
impl PreviewFile {
    pub fn new(r: &Runner, git: bool, file: &File, src: &Source) -> Result<Self> {
        use std::{
            os::unix::fs::{DirBuilderExt, PermissionsExt},
            sync::atomic::{AtomicU64, Ordering},
        };
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let job = selected_blob(git, file, src)?;
        let filename = file.path.file_name().ok_or("无效文件名")?;
        let dir = std::env::temp_dir().join(format!(
            "gitaa-version-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::DirBuilder::new().mode(0o700).create(&dir).map_err(|e| e.to_string())?;
        let preview = Self(dir.join(filename));
        r.export(job, preview.path(), true)?;
        fs::set_permissions(preview.path(), fs::Permissions::from_mode(0o400))
            .map_err(|e| e.to_string())?;
        Ok(preview)
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for PreviewFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        if let Some(dir) = self.0.parent() {
            let _ = fs::remove_dir(dir);
        }
    }
}
