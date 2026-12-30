//! Inactive tabs need their own local reads. They must never replace an active
//! status task, open a trust dialog, or mutate an editor session.
use super::{Brief, Status, short};
use crate::ui::{tasks::Tasks, watch::Watch};
use gitaa::{
    Result,
    config::{Config, RepositoryIdentity},
    runner::{Cancel, Job, Runner},
    vcs::{
        hg,
        repo::{self, Repository, Snapshot},
    },
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[derive(PartialEq)]
pub(super) struct Row {
    pub root: PathBuf,
    pub title: String,
    pub tip: String,
    pub selected: bool,
    conflict: bool,
}

pub(super) enum Reading {
    Loading,
    Ready(Brief),
    NeedsTrust,
    Unavailable,
}

fn accepted<'a>(cfg: &'a Config, root: &Path) -> Option<&'a RepositoryIdentity> {
    cfg.bookmarks.iter().find(|b| b.root == root && b.trusted)?.trusted_identity.as_ref()
}

fn read(mut runner: Runner) -> Result<Reading> {
    let root = &runner.dir;
    let repo = Repository::discover(root)?;
    if repo.root != *root {
        return Ok(Reading::Unavailable);
    }
    if runner.config.confirm_trust
        && accepted(&runner.config, root) != Some(&RepositoryIdentity::read(root)?)
    {
        return Ok(Reading::NeedsTrust);
    }
    runner.explicit_bare = repo.bare;
    let snapshot = if !repo.is_git() {
        hg::snapshot(&runner)?
    } else if repo.bare {
        Snapshot {
            branch: runner.text(Job::git(["symbolic-ref", "--short", "HEAD"]).allow(1))?,
            head: runner.text(Job::git(["rev-parse", "-q", "--verify", "HEAD"]).allow(1))?,
            ..Snapshot::default()
        }
    } else {
        // A single porcelain read gives us file, branch and local upstream
        // counts without loading logs, refs, remotes, stashes or tracked files.
        let job = Job::git([
            "status",
            "--porcelain=v2",
            "-z",
            "--branch",
            "--untracked-files=all",
            "--renames",
        ])
        .env("GIT_NO_LAZY_FETCH", "1");
        repo::parse_status(&runner.bytes(job)?)?
    };
    Ok(Reading::Ready(Brief::new(&snapshot, repo.bare)))
}

struct Entry {
    reading: Reading,
    watch: Option<Watch>,
    checked: Option<Instant>,
    due: bool,
}

struct Pending {
    root: PathBuf,
    cancel: Cancel,
    started: Instant,
    handle: JoinHandle<Reading>,
}

#[derive(Default)]
pub(in crate::ui) struct Overview {
    entries: HashMap<PathBuf, Entry>,
    pending: Option<Pending>,
}

impl Drop for Overview {
    fn drop(&mut self) {
        if let Some(job) = &self.pending {
            job.cancel.stop();
        }
    }
}

impl Overview {
    // Keep the row and its event stream alive across a tab switch. A fresh
    // read will still run in case the foreground refresh was interrupted.
    pub(in crate::ui) fn remember(
        &mut self,
        repo: &Repository,
        snapshot: &Snapshot,
        watch: Option<Watch>,
    ) {
        self.entries.insert(
            repo.root.clone(),
            Entry {
                reading: Reading::Ready(Brief::new(snapshot, repo.bare)),
                watch,
                checked: Some(Instant::now()),
                due: true,
            },
        );
    }

    pub(in crate::ui) fn refresh(&mut self) {
        for entry in self.entries.values_mut() {
            entry.due = true;
        }
    }

    // Run at most one background read at a time, even when restoring many tabs.
    pub(in crate::ui) fn poll(&mut self, cfg: &Config, tasks: &Tasks) -> bool {
        if let Some(job) = &self.pending {
            if !job.handle.is_finished() {
                if job.started.elapsed() > Duration::from_secs(15) {
                    job.cancel.stop();
                }
                return false;
            }
            let job = self.pending.take().unwrap();
            if let Some(entry) = self.entries.get_mut(&job.root) {
                entry.reading = job.handle.join().unwrap_or(Reading::Unavailable);
                entry.checked = Some(Instant::now());
                if matches!(entry.reading, Reading::Ready(_)) {
                    if entry.watch.is_none() {
                        entry.watch = Watch::start(&job.root);
                    }
                } else {
                    entry.watch = None;
                }
            }
            return true;
        }
        // Record every event before choosing the oldest due tab so a noisy
        // worktree cannot starve the rest of the overview.
        let next = self
            .entries
            .iter_mut()
            .filter_map(|(root, entry)| {
                if let Some(time) = entry.checked
                    && time.elapsed() >= Duration::from_millis(650)
                {
                    entry.due |= entry
                        .watch
                        .as_ref()
                        .map_or_else(|| time.elapsed() >= Duration::from_secs(15), Watch::take);
                }
                (entry.due && !tasks.busy(root)).then_some((root, entry))
            })
            .min_by_key(|(_, entry)| entry.checked);
        let Some((root, entry)) = next else { return false };
        entry.due = false;
        let runner = Runner::new(root, cfg.clone());
        let cancel = runner.cancel.clone();
        let task = thread::Builder::new()
            .name("menu-status".into())
            .spawn(move || read(runner).unwrap_or(Reading::Unavailable));
        let Ok(handle) = task else {
            entry.reading = Reading::Unavailable;
            entry.checked = Some(Instant::now());
            return true;
        };
        self.pending = Some(Pending { root: root.clone(), cancel, started: Instant::now(), handle });
        false
    }

    pub(super) fn populate(
        &mut self,
        cfg: &Config,
        active: Option<(&Path, Reading)>,
        status: &mut Status,
    ) {
        let current = active.as_ref().map(|(root, _)| *root);
        self.entries.retain(|root, _| {
            Some(root.as_path()) != current
                && cfg.open.contains(root)
                && (!cfg.confirm_trust || accepted(cfg, root).is_some())
        });
        if let Some(job) = &self.pending
            && !self.entries.contains_key(&job.root)
        {
            job.cancel.stop();
            self.pending = None;
        }
        let (mut changed, mut conflicts, mut ahead, mut behind) = (0, 0, 0, 0);
        let (mut loading, mut unknown, mut ongoing) = (0, 0, 0);
        let names: Vec<_> = cfg.open.iter().map(|root| short(&cfg.title(root), 22)).collect();
        for (root, name) in cfg.open.iter().zip(&names) {
            let selected = Some(root.as_path()) == current;
            let reading = if let Some((_, reading)) = active.as_ref().filter(|_| selected) {
                reading
            } else if cfg.confirm_trust && accepted(cfg, root).is_none() {
                &Reading::NeedsTrust
            } else {
                &self
                    .entries
                    .entry(root.clone())
                    .or_insert_with(|| Entry {
                        reading: Reading::Loading,
                        watch: None,
                        checked: None,
                        due: true,
                    })
                    .reading
            };
            let mut label = name.clone();
            if names.iter().filter(|s| *s == name).count() > 1
                && let Some(parent) = root.parent().and_then(Path::file_name)
            {
                label.push_str(&format!(" ({})", short(&parent.to_string_lossy(), 12)));
            }
            let mut tip = root.display().to_string();
            let mut conflict = false;
            let detail = match reading {
                Reading::Ready(b) => {
                    changed += usize::from(b.changed);
                    conflict = b.conflicts;
                    conflicts += usize::from(conflict);
                    ongoing += usize::from(b.in_progress && !conflict);
                    ahead += b.ahead;
                    behind += b.behind;
                    tip.push_str(&format!("\n{}\n{}", b.branch, b.details.join("\n")));
                    let suffix = if b.bare { "  裸仓库" } else { &b.suffix };
                    format!("{}{}", short(&b.branch, 21), suffix)
                }
                Reading::Loading => {
                    loading += 1;
                    "读取中…".into()
                }
                Reading::NeedsTrust => {
                    unknown += 1;
                    "待确认信任".into()
                }
                Reading::Unavailable => {
                    unknown += 1;
                    "无法读取".into()
                }
            };
            status.rows.push(Row {
                root: root.clone(),
                title: format!("{label}  ·  {detail}"),
                tip,
                selected,
                conflict,
            });
        }
        status.rows.sort_by_key(|row| !row.conflict);
        let total = status.rows.len();
        let mut heading = format!("已打开 {total} 个仓库");
        let mut title = format!("{total} 个仓库");
        if changed > 0 {
            title = format!("{changed} 个有改动");
            heading.push_str(&format!("  ·  {title}"));
        } else if loading + unknown + ongoing == 0 {
            title.push_str(" ✓");
        }
        status.lines.push(heading);
        let mut details = Vec::new();
        if conflicts > 0 {
            title = format!("!{conflicts} · {title}");
            details.push(format!("{conflicts} 个仓库有冲突"));
        }
        for (count, mark, label) in [(ahead, "↑", "领先"), (behind, "↓", "落后")] {
            if count > 0 {
                title.push_str(&format!(" {mark}{count}"));
                details.push(format!("{label} {count} 个提交"));
            }
        }
        if ongoing + loading > 0 {
            title.push_str(" …");
        }
        if unknown > 0 {
            title.push_str(&format!(" ?{unknown}"));
            details.push(format!("{unknown} 个状态未知"));
        }
        if !details.is_empty() {
            status.lines.push(details.join("  ·  "));
        }
        status.title = title;
    }
}
