use crate::{Result, runner::Job};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Hunk,
    Context,
    Added,
    Deleted,
    Note,
    Meta,
}
#[derive(Debug, Clone)]
pub struct Line {
    pub kind: LineKind,
    pub old: Option<usize>,
    pub new: Option<usize>,
    pub range: std::ops::Range<usize>,
}
#[derive(Debug, Clone, Default)]
pub struct Patch {
    pub raw: Vec<u8>,
    pub lines: Vec<Line>,
    pub binary: bool,
    pub truncated: bool,
}

/// A displayed row points into the original patch. Shared context is copied
/// once, while a paired replacement selects both sides in patch order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiffRow {
    pub old: Option<usize>,
    pub new: Option<usize>,
}
impl DiffRow {
    pub fn indices(self) -> impl Iterator<Item = usize> {
        self.old.into_iter().chain(self.new.filter(|_| self.old != self.new))
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Apply {
    Stage,
    Unstage,
    Discard,
    ReverseCommit,
}
impl Apply {
    pub fn command(self, bytes: Vec<u8>) -> Job {
        let mut cmd = Job::git(["apply", "--whitespace=nowarn", "--unidiff-zero"]);
        if self != Self::Stage {
            cmd = cmd.arg("--reverse");
        }
        if matches!(self, Self::Stage | Self::Unstage) {
            cmd = cmd.arg("--cached");
        }
        cmd.arg("-").input(bytes)
    }
}
fn starts(line: &[u8]) -> Option<(usize, usize)> {
    let mut parts =
        std::str::from_utf8(line.splitn(2, |b| *b == b'\n').next()?).ok()?.split_whitespace();
    if parts.next()? != "@@" {
        return None;
    }
    let mut coordinate = |prefix: char| -> Option<usize> {
        parts.next()?.strip_prefix(prefix)?.split(',').next()?.parse().ok()
    };
    Some((coordinate('-')?, coordinate('+')?))
}
impl Patch {
    pub fn parse(raw: Vec<u8>, truncated: bool) -> Self {
        let mut pos = 0;
        let mut count = None;
        let mut lines = Vec::new();
        let mut binary = false;
        let mut truncated = truncated;
        for s in raw.split_inclusive(|c| *c == b'\n') {
            if lines.len() >= 150_000 {
                truncated = true;
                break;
            }
            if s.len() > 16384 {
                truncated = true
            }
            let (mut old, mut new) = (None, None);
            let kind = if let Some((a, b)) = starts(s) {
                count = Some((a, b));
                LineKind::Hunk
            } else if s.starts_with(b"diff --git ") || s.starts_with(b"diff --cc ") {
                count = None;
                LineKind::Meta
            } else if let Some((a, b)) = count.as_mut() {
                if s.starts_with(b"\\") {
                    LineKind::Note
                } else {
                    if s.first() != Some(&b'+') {
                        old = Some(*a);
                        *a += 1;
                    }
                    if s.first() != Some(&b'-') {
                        new = Some(*b);
                        *b += 1;
                    }
                    match s.first() {
                        Some(b'+') => LineKind::Added,
                        Some(b'-') => LineKind::Deleted,
                        _ => LineKind::Context,
                    }
                }
            } else {
                if s.starts_with(b"Binary files ") || s.starts_with(b"GIT binary patch") {
                    binary = true;
                }
                LineKind::Meta
            };
            lines.push(Line { kind, old, new, range: pos..pos + s.len() });
            pos += s.len();
        }
        Self { raw, lines, binary, truncated }
    }
    pub fn line(&self, n: usize) -> &[u8] {
        &self.raw[self.lines[n].range.clone()]
    }
    pub fn text(&self, n: usize) -> String {
        let bytes = self.line(n);
        let s = String::from_utf8_lossy(&bytes[..bytes.len().min(16384)]);
        s.trim_end_matches(['\r', '\n']).to_owned()
    }
    pub fn changes(&self) -> impl Iterator<Item = usize> + '_ {
        self.lines
            .iter()
            .enumerate()
            .filter(|(_, l)| matches!(l.kind, LineKind::Added | LineKind::Deleted))
            .map(|(i, _)| i)
    }
    pub fn display_rows(&self, split: bool) -> Vec<DiffRow> {
        let hunks = self.lines.iter().any(|l| l.kind == LineKind::Hunk);
        let mut rows = Vec::with_capacity(self.lines.len());
        let kind = |i: usize| self.lines.get(i).map(|l| l.kind);
        let mut i = 0;
        while let Some(line) = kind(i) {
            if hunks && line == LineKind::Meta {
                i += 1;
                continue;
            }
            if !split || !hunks || !matches!(line, LineKind::Deleted | LineKind::Added) {
                let shared = split && hunks && matches!(line, LineKind::Context | LineKind::Note);
                rows.push(DiffRow { old: Some(i), new: shared.then_some(i) });
                i += 1;
                continue;
            }
            // Zip only the adjacent -/+ runs. A missing final newline belongs
            // to the preceding side and must not break a replacement pair.
            let mut pair = rows.len();
            while kind(i) == Some(LineKind::Deleted) {
                rows.push(DiffRow { old: Some(i), new: None });
                i += 1;
            }
            let old_note = (kind(i) == Some(LineKind::Note)).then_some(i);
            i += usize::from(old_note.is_some());
            while kind(i) == Some(LineKind::Added) {
                if let Some(row) = rows.get_mut(pair) {
                    row.new = Some(i);
                } else {
                    rows.push(DiffRow { old: None, new: Some(i) });
                }
                pair += 1;
                i += 1;
            }
            let new_note = (kind(i) == Some(LineKind::Note)).then_some(i);
            i += usize::from(new_note.is_some());
            if old_note.is_some() || new_note.is_some() {
                rows.push(DiffRow { old: old_note, new: new_note });
            }
        }
        rows
    }
    pub fn hunk(&self, n: usize) -> BTreeSet<usize> {
        let Some(start) = (0..=n.min(self.lines.len().saturating_sub(1)))
            .rev()
            .find(|&i| self.lines.get(i).is_some_and(|l| l.kind == LineKind::Hunk))
        else {
            return BTreeSet::new();
        };
        (start + 1..self.lines.len())
            .take_while(|&i| !matches!(self.lines[i].kind, LineKind::Hunk | LineKind::Meta))
            .filter(|&i| matches!(self.lines[i].kind, LineKind::Added | LineKind::Deleted))
            .collect()
    }
    // A partial patch must describe the side git-apply will *read*. Unselected
    // source lines become context; unselected destination lines disappear.
    pub fn select(&self, selected: &BTreeSet<usize>, mode: Apply) -> Result<Vec<u8>> {
        self.select_for_view(selected, mode, false)
    }
    pub fn select_for_view(
        &self,
        selected: &BTreeSet<usize>,
        mode: Apply,
        split: bool,
    ) -> Result<Vec<u8>> {
        if self.truncated || self.binary {
            return Err("二进制或截断的差异只能整文件处理".into());
        }
        let reverse = mode != Apply::Stage;
        let header =
            self.lines.iter().position(|l| l.kind == LineKind::Hunk).ok_or("没有可操作的文本块")?;
        if self.lines[header..].iter().any(|l| l.kind == LineKind::Meta) {
            return Err("请只选择一个文件".into());
        }
        let mut out = Vec::new();
        let mut old = None;
        let mut new = None;
        let mut create_mode = None;
        let mut delete_mode = None;
        let mut renamed = false;
        for i in 0..header {
            let s = self.line(i);
            if s.starts_with(b"diff --git ") {
                out.extend_from_slice(s)
            }
            if s.starts_with(b"--- ") {
                old = Some(s)
            }
            if s.starts_with(b"+++ ") {
                new = Some(s)
            }
            if s.starts_with(b"rename from ") || s.starts_with(b"copy from ") {
                renamed = true;
            }
            if s.starts_with(b"new file mode ") {
                create_mode = Some(s)
            }
            if s.starts_with(b"deleted file mode ") {
                delete_mode = Some(s)
            }
        }
        let old = old.ok_or("无法解析源路径")?;
        let new = new.ok_or("无法解析目标路径")?;
        let all = self.changes().all(|i| selected.contains(&i));
        // Unified patches group deletions before additions. For a partial
        // replacement, emit each pair before the next unselected context line,
        // or replacing A in [A, B] with X would stage [B, X].
        let order = (split && !all).then(|| {
            let mut order: Vec<_> = (0..header).collect();
            for i in self.display_rows(true).into_iter().flat_map(DiffRow::indices) {
                if self.lines[i].kind == LineKind::Note {
                    continue;
                }
                order.push(i);
                if self.lines.get(i + 1).is_some_and(|l| l.kind == LineKind::Note) {
                    order.push(i + 1);
                }
            }
            order
        });
        if order.as_ref().is_some_and(|indices| indices.len() != self.lines.len()) {
            return Err("差异中包含无法配对的行，请刷新后重试。".into());
        }
        let convert = |s: &[u8], prefix: &[u8], letter: u8| -> Result<Vec<u8>> {
            let mut result = prefix.to_vec();
            let mut path = s[4..].to_vec();
            let idx = usize::from(path.first() == Some(&b'"'));
            if path.get(idx + 1) != Some(&b'/') {
                return Err("差异路径格式不受支持".into());
            }
            path[idx] = letter;
            result.extend(path);
            Ok(result)
        };
        if (!reverse || all)
            && let Some(line) = create_mode
        {
            out.extend_from_slice(line)
        }
        if (reverse || all)
            && let Some(line) = delete_mode
        {
            out.extend_from_slice(line)
        }
        if reverse && renamed {
            // Applying a content-only selection must not reverse the rename.
            // Use the new path on both sides of an ordinary unified diff.
            out.clear();
            out.extend(convert(new, b"--- ", b'a')?)
        } else if reverse && !all && old.starts_with(b"--- /dev/null") {
            out.extend(convert(new, b"--- ", b'a')?)
        } else {
            out.extend(old)
        }
        if !reverse && !all && new.starts_with(b"+++ /dev/null") {
            out.extend(convert(old, b"+++ ", b'b')?)
        } else {
            out.extend(new)
        }
        let mut delta = 0_i64;
        let mut wrote = false;
        let mut i = header;
        while i < self.lines.len() {
            let (old_start, new_start) = starts(self.line(i)).ok_or("块头已失效")?;
            let mut content = vec![];
            let (mut old_count, mut new_count) = (0i64, 0i64);
            let mut used = false;
            let mut kept = false;
            i += 1;
            while i < self.lines.len() && self.lines[i].kind != LineKind::Hunk {
                let idx = order.as_ref().map_or(i, |rows| rows[i]);
                let line = self.line(idx);
                let kind = self.lines[idx].kind;
                if kind == LineKind::Note {
                    if kept {
                        content.extend_from_slice(line)
                    }
                    i += 1;
                    continue;
                }
                let change = matches!(kind, LineKind::Added | LineKind::Deleted);
                let include = change && selected.contains(&idx);
                used |= include;
                let source_side = if reverse { LineKind::Added } else { LineKind::Deleted };
                kept = !change || include || kind == source_side;
                if kept {
                    let prefix = if include { line[0] } else { b' ' };
                    content.push(prefix);
                    content.extend_from_slice(&line[1..]);
                    if prefix != b'+' {
                        old_count += 1
                    }
                    if prefix != b'-' {
                        new_count += 1
                    }
                }
                i += 1;
            }
            if !used {
                continue;
            }
            let (src_start, src_count, dst_count) = if reverse {
                (new_start as i64, new_count, old_count)
            } else {
                (old_start as i64, old_count, new_count)
            };
            let dst_start =
                (src_start + delta + i64::from(src_count == 0) - i64::from(dst_count == 0)).max(0);
            let (a, b) = if reverse { (dst_start, src_start) } else { (src_start, dst_start) };
            out.extend_from_slice(format!("@@ -{a},{old_count} +{b},{new_count} @@\n").as_bytes());
            out.extend(content);
            delta += dst_count - src_count;
            wrote = true;
        }
        if !wrote {
            return Err("请选择有修改的行或完整的差异块".into());
        }
        Ok(out)
    }
}
