//! Read the bookmark tree in Sourcetree for Mac's browser.plist as data only.
use crate::{
    Result,
    config::{Bookmark, RepositoryIdentity, expand, repo_name},
    runner::Cancel,
    vcs::repo::Repository,
};
use plist::{Dictionary, Value};
use std::{collections::HashSet, fs, io::Cursor, path::Path};

const INVALID: &str = "无法识别 Sourcetree 的书签格式，请选择有效的 browser.plist。";

#[derive(Default)]
pub struct Import {
    pub bookmarks: Vec<Bookmark>,
    pub duplicates: usize,
    pub unavailable: usize,
}

// NSKeyedArchiver stores references as binary UIDs, or CF$UID in an XML export.
// Follow only the root's ordered children. Parent pointers point back up the tree.
struct Archive<'a> {
    objects: &'a [Value],
}

impl<'a> Archive<'a> {
    fn uid(value: &Value) -> Option<u64> {
        value
            .as_uid()
            .map(|id| id.get())
            .or_else(|| value.as_dictionary()?.get("CF$UID")?.as_unsigned_integer())
    }

    fn resolve(&self, value: &'a Value) -> Option<&'a Value> {
        match Self::uid(value) {
            Some(0) => None,
            Some(i) => self.objects.get(usize::try_from(i).ok()?),
            None => Some(value),
        }
    }

    fn field(&self, node: &'a Dictionary, key: &str) -> Option<&'a Value> {
        self.resolve(node.get(key)?)
    }

    fn children(&self, value: &'a Value) -> Result<&'a [Value]> {
        let list = match value.as_dictionary() {
            Some(dict) => self.field(dict, "NS.objects").ok_or(INVALID)?,
            None => value,
        };
        list.as_array().map(Vec::as_slice).ok_or_else(|| INVALID.into())
    }
}

pub fn read(file: &Path, existing: &[Bookmark], cancel: &Cancel) -> Result<Import> {
    let meta = file.metadata().map_err(|e| format!("无法读取 {} · {e}", file.display()))?;
    if !meta.is_file() || meta.len() > 8 * 1024 * 1024 {
        return Err("请选择不超过 8 MB 的 Sourcetree 书签文件。".into());
    }
    let data = fs::read(file).map_err(|e| format!("无法读取 {} · {e}", file.display()))?;
    let plist = Value::from_reader(Cursor::new(data)).map_err(|_| INVALID)?;
    let header = plist.as_dictionary().ok_or(INVALID)?;
    if header.get("$archiver").and_then(Value::as_string) != Some("NSKeyedArchiver") {
        return Err(INVALID.into());
    }
    let objects = header.get("$objects").and_then(Value::as_array).ok_or(INVALID)?;
    let archive = Archive { objects };
    let top = header.get("$top").and_then(Value::as_dictionary).ok_or(INVALID)?;
    let root = archive.field(top, "root").ok_or(INVALID)?;
    let mut folders = HashSet::new();
    let mut stack = vec![(archive.children(root)?.iter(), String::new())];
    let mut seen = existing.iter().filter_map(|b| b.root.canonicalize().ok()).collect::<HashSet<_>>();
    let mut result = Import::default();
    while let Some((items, group)) = stack.last_mut() {
        if cancel.stopped() {
            return Err("已取消".into());
        }
        let Some(item) = items.next() else {
            stack.pop();
            continue;
        };
        let node = archive.resolve(item).and_then(Value::as_dictionary).ok_or(INVALID)?;
        let name = archive.field(node, "name").and_then(Value::as_string).unwrap_or("");
        let name = name.trim().replace(['\r', '\n', '\0'], " ");
        let leaf = archive.field(node, "isLeaf").and_then(Value::as_boolean).ok_or(INVALID)?;
        if !leaf {
            let Some(link) = node.get("children") else { continue };
            if Archive::uid(link) == Some(0) {
                continue;
            }
            let children = archive.resolve(link).ok_or(INVALID)?;
            if !folders.insert(std::ptr::from_ref(node)) {
                return Err(INVALID.into());
            }
            let mut folder = name.replace('/', "／");
            if matches!(folder.as_str(), "." | ".." | "全部分组" | "未分组" | "根目录") {
                folder.push_str("（Sourcetree）");
            }
            let path = if group.is_empty() || folder.is_empty() {
                format!("{group}{folder}")
            } else {
                format!("{group}/{folder}")
            };
            if path.len() > 4096 {
                return Err(INVALID.into());
            }
            stack.push((archive.children(children)?.iter(), path));
            continue;
        }
        let path = archive.field(node, "path").and_then(Value::as_string).unwrap_or("");
        let Some(repo) = local_repository(path) else {
            result.unavailable += 1;
            continue;
        };
        if !seen.insert(repo.root.clone()) {
            result.duplicates += 1;
            continue;
        }
        result.bookmarks.push(Bookmark {
            label: if name.is_empty() { repo_name(&repo.root) } else { name },
            group: group.clone(),
            vcs: repo.kind.name().into(),
            root: repo.root,
            ..Default::default()
        });
    }
    Ok(result)
}

fn local_repository(path: &str) -> Option<Repository> {
    let candidate = expand(path);
    if !candidate.is_absolute() {
        return None;
    }
    // A stale bookmark for a subdirectory must not import its parent repository.
    let root = candidate.canonicalize().ok()?;
    let repo = Repository::discover(&root).ok()?;
    if repo.root != root || root.to_str().is_none() {
        return None;
    }
    RepositoryIdentity::read(&root).ok()?;
    Some(repo)
}
