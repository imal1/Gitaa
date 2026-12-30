use super::repo::{File, Source};
use crate::{
    Result,
    runner::{Job, Runner},
};
use std::collections::HashSet;

/// Git accepts a difftool name, while Mercurial extdiff takes a program.
pub fn diff_program(git: bool, choice: &str) -> &str {
    match (git, choice) {
        (_, "") => "opendiff",
        (false, "vscode") => "code",
        (false, "bc" | "bc3" | "bc4") => "bcomp",
        _ => choice,
    }
}

/// Preserve Git's configured tool names. For a custom executable, only a fixed
/// expression reaches git-difftool's shell; the path is a single quoted value.
pub fn external_diff(r: &Runner, git: bool, file: &File, source: &Source) -> Result<Job> {
    let tool = diff_program(git, &r.config.diff_tool);
    if file.whole() {
        return Err("当前显示的是完整文件，请先选择一项更改。".into());
    }
    let untracked = *source == Source::Work && file.untracked();
    if !git {
        let vscode = r.config.diff_tool == "vscode";
        if untracked {
            let mut direct = Job::new(tool, [] as [&str; 0]);
            if vscode {
                direct = direct.args(["--wait", "--diff"]);
            }
            return Ok(direct.arg("/dev/null").arg(r.dir.join(&file.path)));
        }
        let mut job =
            Job::hg(["--config", "extensions.extdiff=", "extdiff", "--program", tool]).allow(1);
        if vscode {
            job = job.args(["--option=--wait", "--option=--diff"]);
        }
        if let Source::Revision { base, oid } = source {
            job = if base.is_empty() {
                job.args(["--change", oid])
            } else {
                job.args(["--from", base, "--to", oid])
            };
        }
        return Ok(job.arg("--").arg(&file.path));
    }
    let mut job = Job::git(["--literal-pathspecs", "difftool", "--no-prompt", "--trust-exit-code"]);
    if std::path::Path::new(tool).is_absolute() {
        job = job.arg(r#"--extcmd="$GITAA_DIFF_PROGRAM""#).env("GITAA_DIFF_PROGRAM", tool);
    } else {
        job = job.arg(format!("--tool={}", operand(tool)?));
    }
    match source {
        Source::Work if untracked => {
            return Ok(job.args(["--no-index", "--", "/dev/null"]).arg(&file.path).allow(1));
        }
        Source::Work => {}
        Source::Index => job = job.arg("--cached"),
        Source::Revision { base, oid } => {
            // A single revision argument compares against the live worktree.
            // For a root commit derive the empty tree using this repo's object format.
            let before = if base.is_empty() {
                r.text(Job::git(["hash-object", "-t", "tree", "--stdin"]))?
            } else {
                base.clone()
            };
            job = job.args([operand(&before)?, operand(oid)?]);
        }
    }
    if *source != Source::Work && file.previous.is_some() {
        Ok(job.args(["--find-renames", "--"]).args(file.paths()))
    } else {
        Ok(job.arg("--").arg(&file.path))
    }
}

pub fn operand(s: &str) -> Result<&str> {
    let name = s.trim();
    if name.is_empty() || name.starts_with('-') || name.contains(['\0', '\r', '\n']) {
        Err(format!("无效的名称或版本 {s:?}"))
    } else {
        Ok(name)
    }
}
pub fn branch_name(s: &str) -> Result<&str> {
    let s = operand(s)?;
    if s.bytes().any(|b| b <= 0x20 || b == 0x7f)
        || s == "@"
        || s == "HEAD"
        || s.contains("..")
        || s.contains("@{")
        || s.contains(['~', '^', ':', '?', '*', '[', '\\'])
        || s.ends_with('.')
        || s.split('/').any(|p| p.is_empty() || p.starts_with('.') || p.ends_with(".lock"))
    {
        return Err(format!("分支或标签名无效 {s}"));
    }
    Ok(s)
}
#[derive(Clone, Debug)]
pub struct PushBranch {
    pub from: String,
    pub to: String,
    pub track: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Force {
    Off,
    Lease,
    Always,
}
pub fn push(remote: &str, branches: &[PushBranch], tags: bool, force: Force) -> Result<Vec<Job>> {
    let name = operand(remote)?;
    if branches.is_empty() && !tags {
        return Err("请至少选择一个分支或推送所有标签".into());
    }
    let mut cmd = Job::git(["push", "--porcelain", "--progress"]);
    if tags {
        cmd = cmd.arg("--tags")
    }
    if force == Force::Lease {
        cmd = cmd.arg("--force-with-lease")
    }
    if force == Force::Always {
        cmd = cmd.arg("--force")
    }
    if force != Force::Off && tags {
        return Err("请分别操作强制推送分支和标签，避免意外覆盖已有标签。".into());
    }
    let all_tracking = !branches.is_empty() && branches.iter().all(|b| b.track);
    if all_tracking {
        cmd = cmd.arg("--set-upstream")
    }
    cmd = cmd.args(["--", name]);
    let mut targets = HashSet::new();
    let mut after = vec![];
    for item in branches {
        let from = branch_name(&item.from)?;
        let to = branch_name(&item.to)?;
        if !targets.insert(to) {
            return Err(format!("远程分支 {to} 被重复选中"));
        }
        cmd = cmd.arg(format!("refs/heads/{from}:refs/heads/{to}"));
        if !all_tracking && item.track {
            after.push(Job::git(["branch", &format!("--set-upstream-to={name}/{to}"), "--", from]));
        }
    }
    after.insert(0, cmd);
    Ok(after)
}
pub fn fetch_or_pull(
    remote: &str,
    pull: Option<(&str, usize, bool)>,
    prune: bool,
    tags: usize,
    recursive: bool,
) -> Result<Job> {
    let mut j = Job::git([if pull.is_some() { "pull" } else { "fetch" }, "--progress"]);
    if prune {
        j = j.arg("--prune")
    }
    if recursive {
        j = j.arg("--recurse-submodules")
    }
    match tags {
        1 => j = j.arg("--tags"),
        2 => j = j.arg("--no-tags"),
        3 => j = j.args(["--tags", "--force"]),
        _ => {}
    }
    if let Some((branch, method, autostash)) = pull {
        j = match method {
            2 => j.arg("--rebase"),
            3 => j.args(["--no-rebase", "--ff-only"]),
            4 => j.args(["--no-rebase", "--no-ff"]),
            5 => j.args(["--no-rebase", "--no-ff", "--no-commit"]),
            6 => j.arg("--rebase=merges"),
            _ => j.arg("--no-rebase"),
        };
        if autostash {
            j = j.arg("--autostash")
        }
        j = j.args(["--", operand(remote)?]);
        if !branch.is_empty() {
            j = j.arg(branch_name(branch)?);
        }
    } else if remote.is_empty() {
        j = j.arg("--all")
    } else {
        j = j.args(["--", operand(remote)?])
    }
    Ok(j)
}
pub fn stash(name: &str, idx: usize, untracked: bool, files: &[super::repo::File]) -> Result<Job> {
    // A global --literal-pathspecs also changes Git's internal cleanup of untracked paths.
    let mut j = Job::git(["stash", "push"]);
    if !name.is_empty() {
        j = j.args(["--message", name])
    }
    if untracked && idx == 1 {
        return Err("仅贮藏暂存区时不能包含未跟踪文件".into());
    }
    if untracked {
        j = j.arg("--include-untracked")
    }
    match idx {
        1 => j = j.arg("--staged"),
        2 => {
            if files.is_empty() {
                return Err("请先选择要贮藏的文件".into());
            }
            j = j.arg("--");
            for path in files.iter().flat_map(|f| f.paths()) {
                let mut spec = std::ffi::OsString::from(":(literal)");
                spec.push(path);
                j = j.arg(spec);
            }
        }
        3 => j = j.arg("--keep-index"),
        _ => {}
    }
    Ok(j)
}
pub fn git_branch(name: &str, start: &str, switch: bool, track: bool) -> Result<Job> {
    let name = branch_name(name)?;
    let mut cmd = Job::git([if switch { "switch" } else { "branch" }]);
    cmd = cmd.arg(if track { "--track" } else { "--no-track" });
    if switch {
        cmd = cmd.arg("-c")
    }
    cmd = cmd.arg(name);
    if !start.is_empty() {
        cmd = cmd.arg(operand(start)?)
    }
    Ok(cmd)
}

/// git-lfs keeps attribute rules in insertion order and discards duplicate
/// lines. After an export, adding the original import rule again can leave
/// the exported !filter override in effect. A basename pattern and **/name
/// have identical Git wildmatch scope. Prefer the next unused spelling for
/// these pairs, leaving unrelated rules and anchored paths exactly as given.
pub fn lfs_patterns(attributes: &str, patterns: &str) -> Vec<String> {
    let lines: HashSet<_> = attributes.lines().collect();
    patterns
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut candidate = p.to_owned();
            let basename = p.trim_start_matches("**/");
            if !basename.is_empty()
                && !basename.contains('/')
                && !basename.starts_with(['!', '#'])
                && !basename.chars().any(|c| c.is_whitespace() || c == '\\')
            {
                while lines
                    .contains(format!("{candidate} filter=lfs diff=lfs merge=lfs -text").as_str())
                    && lines.contains(format!("{candidate} !text !filter !merge !diff").as_str())
                {
                    candidate.insert_str(0, "**/");
                }
            }
            candidate
        })
        .collect()
}
