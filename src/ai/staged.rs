use crate::{
    Result,
    runner::{Job, Runner},
    vcs::repo::File,
};
use std::{ffi::OsString, os::unix::ffi::OsStringExt, path::PathBuf};

/// The approved text is kept in memory and sent as-is. Never read working-tree paths.
pub struct Staged {
    pub files: Vec<String>,
    pub skipped: Vec<String>,
    pub patch: String,
}

impl Staged {
    pub fn read(r: &Runner) -> Result<Self> {
        // One Git invocation keeps the confirmation list and patch on the same index.
        let mut raw = r.bytes(
            Job::git([
                "diff",
                "--cached",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
                "--no-relative",
                "--ignore-submodules=none",
                "--submodule=short",
                "--find-renames",
                "--diff-filter=u",
                "--numstat",
                "-z",
                "--patch",
                "--unified=3",
                "--src-prefix=a/",
                "--dst-prefix=b/",
                "--",
            ])
            .with_limit(usize::MAX),
        )?;
        if raw.is_empty() {
            return Err("请先暂存更改。".into());
        }
        const INVALID: &str = "无法核对暂存文件与差异，未发送任何内容。";
        let end = raw.windows(2).position(|s| s == [0, 0]).ok_or(INVALID)?;
        let mut entries = raw[..end].split(|&b| b == 0);
        let mut files = vec![];
        let mut skipped = vec![];
        let mut text = vec![];
        let path_buf = |s: &[u8]| PathBuf::from(OsString::from_vec(s.to_vec()));
        while let Some(row) = entries.next() {
            let mut parts = row.splitn(3, |&b| b == b'\t');
            let (Some(added), Some(deleted), Some(path)) = (parts.next(), parts.next(), parts.next())
            else {
                return Err(INVALID.into());
            };
            // With -z a rename has an empty path followed by the two raw paths.
            let (previous, path) = if path.is_empty() {
                let old = entries.next().ok_or(INVALID)?;
                let new = entries.next().ok_or(INVALID)?;
                (Some(path_buf(old)), path_buf(new))
            } else {
                (None, path_buf(path))
            };
            let name = File { previous, path, ..File::default() }.name();
            let binary = added == b"-" || deleted == b"-";
            text.push(!binary);
            if binary {
                skipped.push(name);
            } else {
                files.push(name);
            }
        }
        if files.is_empty() {
            return Err("暂存区只有二进制文件，没有可发送的文本差异。".into());
        }

        // Git emits one patch per numstat entry, in order. Omit even binary filenames.
        let bytes = if skipped.is_empty() {
            raw.drain(..end + 2);
            raw
        } else {
            let mut entries = text.into_iter();
            let mut include = false;
            let mut bytes = Vec::new();
            for line in raw[end + 2..].split_inclusive(|&b| b == b'\n') {
                if line.starts_with(b"diff --git ") {
                    include = entries.next().ok_or(INVALID)?;
                }
                if include {
                    bytes.extend_from_slice(line);
                }
            }
            if entries.next().is_some() {
                return Err(INVALID.into());
            }
            bytes
        };
        if !bytes.starts_with(b"diff --git ") || bytes.contains(&0) {
            return Err(INVALID.into());
        }
        let patch = String::from_utf8(bytes)
            .map_err(|_| "暂存差异包含非 UTF-8 文本，无法完整生成提交说明。")?;
        Ok(Self { files, skipped, patch })
    }
}
