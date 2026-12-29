use gitaa::{
    Result,
    runner::{Cancel, Job, Progress, ProgressReporter, Runner},
    vcs::{
        content::{AnnotatedLine, Images},
        patch::Patch,
        repo::{Commit, Detail, File, Snapshot, Source},
    },
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Instant,
};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Slot {
    Status,
    Log,
    Inspect,
    Stats,
    Diff,
    Write,
    Other,
    Preview,
    Host,
    Jump,
    Probe,
    Auth,
    Portrait,
    Update,
    Import,
    Ai,
}
pub enum Payload {
    Portrait(String, Option<Vec<u8>>),
    Update(bool, std::result::Result<gitaa::update::ReleaseInfo, String>),
    UpdateDownloaded(PathBuf, u64),
    Authorized(Box<super::oauth::Binding>),
    Previewed(Option<gitaa::vcs::content::PreviewFile>),
    Status(Box<Snapshot>),
    Log(usize, usize, Vec<Commit>),
    Detail(Detail),
    Stats(String, String, gitaa::vcs::repo::DiffStat),
    Diff(File, Source, Patch, Option<Images>),
    Blame(File, Source, Vec<AnnotatedLine>),
    Written(String),
    Paused(String),
    Committed(String, Option<String>),
    Created { root: PathBuf, label: String, group: String, account: String, open: bool },
    Text(String),
    Jump(String, Option<usize>, String),
    Scopes(String, Vec<String>),
    GlobalGit(String),
    SigningKeys(Vec<(String, String)>),
    BookmarkWeb(Vec<(String, String)>),
    Sourcetree(PathBuf, Result<gitaa::sourcetree::Import>),
    Hosted(Vec<(String, String)>),
    Probe(String, usize, String),
    OpenUrl(String),
    Action(String),
    Amend(String),
    AiPrepared(Box<super::ai::Generation>, gitaa::ai::Staged),
    AiGenerated(Box<super::ai::Generation>, String),
}
pub struct Task {
    pub id: u64,
    pub title: String,
    pub root: PathBuf,
    pub slot: Slot,
    token: Cancel,
    progress: ProgressReporter,
    pub since: Instant,
}
impl Task {
    pub fn progress(&self) -> Progress {
        self.progress.get()
    }
    pub fn matches_cancel(&self, cancel: &Cancel) -> bool {
        self.token.same(cancel)
    }
    pub fn elapsed_text(&self) -> String {
        let secs = self.since.elapsed().as_secs();
        if secs < 2 {
            return String::new();
        }
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        let s = secs % 60;
        if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") }
    }
}
type Completion = (u64, Result<Payload>);
pub struct Tasks {
    next: u64,
    tx: Sender<Completion>,
    rx: Receiver<Completion>,
    active: HashMap<u64, Task>,
    pub history: Vec<String>,
}
impl Default for Tasks {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self { next: 0, tx, rx, active: HashMap::new(), history: vec![] }
    }
}
impl Tasks {
    pub fn busy(&self, root: &Path) -> bool {
        self.active.values().any(|t| t.root == root && t.slot == Slot::Write)
    }
    pub fn is_idle(&self) -> bool {
        self.active.is_empty()
    }
    pub fn is_idle_for(&self, root: &Path) -> bool {
        !self.active.values().any(|t| t.root == root && t.slot != Slot::Portrait)
    }
    pub fn has(&self, slot: Slot, root: &Path) -> bool {
        self.active.values().any(|t| t.slot == slot && t.root == root)
    }
    pub fn active(&self) -> Option<&Task> {
        self.active
            .iter()
            .filter(|(_, t)| t.slot != Slot::Portrait && t.title != "后台检查更新")
            .max_by_key(|(n, t)| (t.slot == Slot::Write, **n))
            .map(|(_, t)| t)
    }
    pub fn visible_active(&self) -> Option<&Task> {
        self.active().filter(|t| t.slot == Slot::Write || t.since.elapsed().as_millis() > 350)
    }
    pub fn visible_signature(&self) -> Option<(u64, usize)> {
        self.visible_active().map(|t| (t.id, self.background_writes().len()))
    }
    pub fn background_writes(&self) -> Vec<&Task> {
        let mut list: Vec<&Task> = self.active.values().filter(|t| t.slot == Slot::Write).collect();
        list.sort_by_key(|t| t.id);
        list
    }
    pub fn active_list(&self) -> Vec<&Task> {
        let mut list: Vec<&Task> = self
            .active
            .values()
            .filter(|t| {
                t.slot != Slot::Portrait
                    && t.title != "后台检查更新"
                    && (t.slot == Slot::Write || t.since.elapsed().as_millis() > 350)
            })
            .collect();
        list.sort_by_key(|t| (t.slot != Slot::Write, t.id));
        list
    }
    pub fn find_cancel(&self, cancel: &Cancel) -> Option<&Task> {
        self.active.values().find(|t| t.matches_cancel(cancel))
    }
    pub fn cancel(&mut self, id: u64) -> bool {
        if let Some(task) = self.active.get(&id) {
            task.token.stop();
            true
        } else {
            false
        }
    }
    pub fn cancel_active(&mut self) {
        if let Some(task) = self.active() {
            task.token.stop();
        }
    }
    pub fn retire(&mut self, slot: Slot) {
        debug_assert_ne!(slot, Slot::Write);
        self.active.retain(|_, task| {
            if task.slot == slot {
                task.token.stop();
                false
            } else {
                true
            }
        });
    }
    pub fn leave(&mut self) {
        self.active.retain(|_, t| {
            if t.slot == Slot::Write {
                true
            } else {
                t.token.stop();
                false
            }
        });
    }
    pub fn submit(
        &mut self,
        slot: Slot,
        title: impl Into<String>,
        runner: Runner,
        f: impl FnOnce(&Runner) -> Result<Payload> + Send + 'static,
    ) -> Result<()> {
        let key = runner.dir.clone();
        self.submit_for(slot, title, key, runner, f)
    }
    pub fn submit_for(
        &mut self,
        slot: Slot,
        title: impl Into<String>,
        root: PathBuf,
        runner: Runner,
        f: impl FnOnce(&Runner) -> Result<Payload> + Send + 'static,
    ) -> Result<()> {
        if slot == Slot::Write {
            if self.busy(&root) {
                return Err("该仓库有操作正在进行，请等待完成或先取消。".into());
            }
            self.active.retain(|_, t| {
                if t.root == root && t.slot != Slot::Write {
                    t.token.stop();
                    false
                } else {
                    true
                }
            });
        } else {
            self.retire(slot)
        }
        let id = self.next;
        self.next += 1;
        let send = self.tx.clone();
        let token = runner.cancel.clone();
        let progress = ProgressReporter::default();
        let runner = runner.with_progress(progress.clone());
        thread::Builder::new()
            .name(format!("gitaa-{slot:?}"))
            .spawn(move || {
                let value = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&runner)))
                    .unwrap_or_else(|_| Err("后台任务异常退出".into()));
                let _ = send.send((id, value));
            })
            .map_err(|e| e.to_string())?;
        self.active.insert(
            id,
            Task { id, slot, title: title.into(), token, progress, root, since: Instant::now() },
        );
        Ok(())
    }
    pub fn take(&mut self) -> Option<(Task, Result<Payload>)> {
        while let Ok((id, value)) = self.rx.try_recv() {
            let Some(t) = self.active.remove(&id) else { continue };
            if t.slot == Slot::Ai && t.token.stopped() {
                return Some((t, Err("已取消".into())));
            }
            if t.slot == Slot::Portrait {
                return Some((t, value));
            }
            let result = match &value {
                Ok(Payload::Written(s) | Payload::Paused(s)) => s.as_str(),
                Err(e) => e.as_str(),
                _ => "完成",
            };
            self.history.push(format!(
                "{} · {} · {}\n{}",
                gitaa::vcs::repo::local_date(unsafe { libc::time(std::ptr::null_mut()) } as i64),
                t.root.display(),
                t.title,
                result.chars().take(8192).collect::<String>()
            ));
            if self.history.len() > 250 {
                self.history.remove(0);
            }
            return Some((t, value));
        }
        None
    }
}
impl Drop for Tasks {
    fn drop(&mut self) {
        for t in self.active.values() {
            t.token.stop()
        }
    }
}
pub fn sequence(r: &Runner, jobs: Vec<Job>) -> Result<String> {
    let mut log = String::new();
    for job in jobs {
        let heading = job.display();
        log.push_str(&format!("$ {heading}\n"));
        let result = r.execute(job).map_err(|e| format!("{log}{e}"))?;
        let output = result.message();
        if !output.is_empty() {
            log.push_str(&output);
            log.push('\n');
        }
    }
    Ok(log)
}
