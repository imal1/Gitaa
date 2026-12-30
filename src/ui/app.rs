use super::{
    art::*,
    layout::Layout,
    menu,
    native::*,
    tasks::{self, Payload, Slot, Tasks},
};
use gitaa::{
    Result,
    config::{Config, SavedView},
    runner::{Job, Runner},
    vcs::{
        content::{self, AnnotatedLine, Images},
        graph::{Graph, GraphRow},
        patch::Patch,
        repo::{self, *},
    },
};
use objc2::{class, msg_send, runtime::AnyObject};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};
pub const PAGE: usize = 500;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Page {
    #[default]
    Local,
    Remote,
    Clone,
    Add,
    Create,
    Status,
    History,
    Search,
}
impl Page {
    pub fn repository(self) -> bool {
        matches!(self, Self::Status | Self::History | Self::Search)
    }
    pub fn history(self) -> bool {
        matches!(self, Self::History | Self::Search)
    }
}
#[derive(Clone, Default)]
pub struct Form {
    pub pending: Option<gitaa::runner::Cancel>,
    pub url: String,
    pub dir: String,
    pub name: String,
    pub account: String,
    pub kind: usize,
    pub recursive: bool,
    pub open: bool,
    pub branch: String,
    pub depth: String,
    pub expanded: bool,
    pub bare: bool,
    pub readme: bool,
    pub ignore: bool,
    pub no_checkout: bool,
    pub skip_lfs: bool,
    pub single: bool,
    pub verification: Option<(String, String)>,
    pub destination_suggestion: String,
}
#[derive(Clone, Default)]
pub struct LogRow {
    pub commit: Commit,
    pub graph: GraphRow,
}
pub struct SearchOrigin {
    pub page: Page,
    pub query: Query,
    pub log_start: usize,
    pub revision: Vec<String>,
    pub work_row: bool,
}
#[derive(Default)]
pub struct Session {
    pub page: Page,
    pub before_commit: Option<(Page, bool)>,
    pub before_search: Option<SearchOrigin>,
    pub snapshot: Rc<Snapshot>,
    // The table still owns the preceding page when appending. Share old rows
    // without copying their commit messages, references and graph edges.
    pub rows: Rc<Vec<Rc<LogRow>>>,
    pub graph: Graph,
    pub query: Query,
    pub more: bool,
    pub log_start: usize,
    pub focus_next_log: bool,
    pub browse_tree: bool,
    pub compare_to: String,
    pub revision: Vec<String>,
    pub work_row: bool,
    pub detail: Rc<Detail>,
    pub stats: Option<DiffStat>,
    pub file: Option<File>,
    pub source: Source,
    pub patch: Rc<Patch>,
    pub selected_paths: Vec<PathBuf>,
    pub images: Option<Rc<Images>>,
    pub image_mode: usize,
    pub annotations: Option<Rc<Vec<AnnotatedLine>>>,
    pub draft: String,
    pub draft_view: Option<(Obj, Obj)>,
    pub amend: bool,
    pub push: bool,
    pub sign: bool,
    pub signoff: bool,
    pub skip_hooks: bool,
    pub close_branch: bool,
    pub clean_message: bool,
    pub author: String,
    pub filter: String,
    pub file_filter: usize,
    pub sort: usize,
    pub full_diff: bool,
    pub nav_filter: String,
    pub collapsed: HashSet<String>,
    pub initialized: bool,
    pub status_failed: bool,
    pub manual_focus: bool,
    pub last_log_height: f64,
    pub hg_selected: HashSet<PathBuf>,
    pub scroll: std::collections::BTreeMap<String, (f64, f64)>,
}
impl Session {
    fn new(cfg: &Config) -> Self {
        Self {
            page: Page::History,
            query: Query {
                date_order: cfg.sort_date,
                all_remotes: cfg.remote_branches,
                ..Default::default()
            },
            sign: cfg.sign,
            collapsed: ["标签", "远程仓库", "贮藏", "子模块", "子树"]
                .into_iter()
                .chain(cfg.collapse_branches.then_some("分支"))
                .map(String::from)
                .collect(),
            ..Default::default()
        }
    }
    fn restore(cfg: &Config, root: &Path) -> Self {
        let mut s = Self::new(cfg);
        if let Some(v) = cfg.views.get(root) {
            s.page = match v.page.as_str() {
                "status" => Page::Status,
                "search" => Page::Search,
                _ => Page::History,
            };
            s.sort = v.sort.min(2);
            s.file_filter = v.file_filter.min(6);
            s.log_start = v.log_start;
            s.draft = v.draft.clone();
            s.amend = v.amend;
            s.revision = v.revision.clone();
            s.work_row = v.work;
            s.query.branch = v.branch.clone();
            s.query.search = v.search.clone();
            if s.page == Page::Status && !s.query.search.is_empty() {
                s.before_commit = Some((Page::Search, false));
            }
            s.query.field = v.field.min(3);
            s.query.path = v.file_history.clone();
            s.selected_paths = v.paths.clone();
            if let Some(path) = v.paths.first() {
                s.file = Some(File { path: path.clone(), ..Default::default() });
            }
            if v.staged {
                s.source = Source::Index
            }
            s.collapsed = v.collapsed.iter().cloned().collect();
            s.scroll = v.scroll.clone();
        }
        s
    }
    pub fn visible(&self, f: &File, term: &str) -> bool {
        (match self.file_filter {
            1 => !f.untracked(),
            2 => f.work == '?',
            3 => f.conflict,
            4 => f.work == '!',
            5 => f.staged(),
            _ => f.work != '!',
        }) && (term.is_empty() || f.name().to_lowercase().contains(term))
    }
    pub fn changed(&self) -> bool {
        self.snapshot.files.iter().any(|f| f.work != '!')
    }
    pub fn show_work(&self) -> bool {
        self.log_start == 0
            && self.page == Page::History
            && self.changed()
            && self.query.branch.is_empty()
            && self.query.path.is_none()
    }
    pub fn inspecting(&self) -> bool {
        self.page.history() && !self.work_row
    }
    pub fn selected_commit(&self) -> Option<Commit> {
        self.revision
            .first()
            .and_then(|oid| self.rows.iter().find(|r| r.commit.oid == *oid))
            .map(|r| r.commit.clone())
    }
    pub fn clear_diff(&mut self) {
        self.file = None;
        self.selected_paths.clear();
        self.patch = Rc::default();
        self.images = None;
        self.annotations = None
    }
}
#[derive(Debug, Clone)]
pub struct Nav {
    pub title: String,
    pub glyph: String,
    pub action: String,
    pub header: bool,
    pub active: bool,
    pub badge: String,
}
pub struct App {
    pub window: Obj,
    pub(super) menu_bar: Option<super::menu_bar::MenuBar>,
    pub cfg: Config,
    pub watch: Option<super::watch::Watch>,
    pub pal: Palette,
    pub layout: Layout,
    pub tasks: Tasks,
    pub portraits: super::portrait::Portraits,
    pub previews: Vec<content::PreviewFile>,
    pub repo: Option<Repository>,
    pub s: Session,
    pub sessions: HashMap<PathBuf, Session>,
    pub page: Page,
    pub form: Form,
    pub before_form: (Page, Option<PathBuf>, String),
    pub search: String,
    pub group: String,
    pub bookmark_ids: Vec<usize>,
    pub browsing: HashMap<String, String>,
    pub selected_bookmark: Option<PathBuf>,
    pub hosted: Vec<(String, String)>,
    pub account: usize,
    pub nav: Rc<Vec<Nav>>,
    pub file_sets: HashMap<String, Rc<Vec<File>>>,
    pub selection_dirty: bool,
    pub last_table: String,
    pub notice: String,
    pub notice_at: Instant,
    pub ready_repo: Option<PathBuf>,
    pub needs_redraw: bool,
    pub reset_scroll: bool,
    pub last_refresh: Instant,
    pub next_fetch: Instant,
    pub config_valid: bool,
    pub screen: Option<String>,
    pub test_seq: Vec<String>,
    pub progress_visible: Option<(u64, usize)>,
    pub ticks: u32,
    pub tab_offset: usize,
    pub new_tab: bool,
    pub available_update: Option<gitaa::update::ReleaseInfo>,
}
impl App {
    pub fn new() -> Self {
        let (cfg, config_valid) = match Config::load() {
            Ok(c) => (c, true),
            Err(e) => {
                info("无法载入 Gitaa 设置", &format!("{e}\n本次会话不会覆盖原设置。"));
                (Config::default(), false)
            }
        };
        let window = make_window("Gitaa", 1368., 856.);
        let now = Instant::now();
        let mut a = Self {
            window,
            menu_bar: None,
            cfg,
            config_valid,
            watch: None,
            pal: Palette::new(false),
            layout: Layout::default(),
            tasks: Tasks::default(),
            repo: None,
            portraits: Default::default(),
            previews: Vec::new(),
            s: Session::default(),
            sessions: HashMap::new(),
            page: Page::Local,
            form: Form { open: true, recursive: true, ..Default::default() },
            before_form: Default::default(),
            browsing: HashMap::new(),
            selected_bookmark: None,
            search: String::new(),
            group: String::new(),
            bookmark_ids: vec![],
            hosted: vec![],
            account: 0,
            nav: Rc::default(),
            file_sets: HashMap::new(),
            selection_dirty: false,
            last_table: String::new(),
            notice: String::new(),
            notice_at: now,
            ready_repo: None,
            needs_redraw: false,
            reset_scroll: true,
            last_refresh: now,
            next_fetch: now,
            screen: std::env::var("GITAA_CAPTURE").ok(),
            test_seq: vec![],
            progress_visible: None,
            ticks: 0,
            tab_offset: 0,
            new_tab: true,
            available_update: None,
        };
        a.cfg.open.retain(|p| p.is_dir());
        a.apply_icon_placement();
        a.theme();
        menu::install(&a.cfg);
        let arg = std::env::args_os()
            .skip(1)
            .find(|s| !s.to_string_lossy().starts_with('-'))
            .map(PathBuf::from);
        let candidate = arg.or_else(|| a.cfg.current.clone().filter(|p| p.is_dir()));
        if let Some(dir) = candidate
            && let Err(err) = a.open(&dir)
        {
            a.notify(err)
        }
        a.rebuild();
        if a.screen.is_none() {
            let _: bool = send!(a.window,setFrameAutosaveName:&*ns("GitaaMain"));
        }
        set!(a.window,makeKeyAndOrderFront:Option::<&AnyObject>::None);
        if a.cfg.check_updates
            && a.screen.is_none()
            && std::env::var_os("GITAA_TEST_SCENARIO").is_none()
        {
            let _ = a.check_for_updates(false);
        }
        if a.screen.is_some()
            && let Ok(test) = std::env::var("GITAA_CAPTURE_VIEWS")
        {
            a.test_seq = test
                .split(',')
                .filter(|action| {
                    cfg!(debug_assertions)
                        || matches!(
                            *action,
                            "home"
                                | "status"
                                | "history"
                                | "search"
                                | "theme:dark"
                                | "theme:light"
                                | "clone"
                                | "create"
                                | "add"
                                | "more"
                        )
                })
                .map(String::from)
                .rev()
                .collect();
        }
        a
    }
    pub fn theme(&mut self) {
        let application: Obj = unsafe { msg_send![class!(NSApplication), sharedApplication] };
        let name = match self.cfg.theme.as_str() {
            "dark" => Some("NSAppearanceNameDarkAqua"),
            "light" => Some("NSAppearanceNameAqua"),
            _ => None,
        };
        let appearance: Option<Obj> =
            name.and_then(|n| unsafe { msg_send![class!(NSAppearance),appearanceNamed:&*ns(n)] });
        set!(application,setAppearance:appearance.as_deref());
        let current: Obj = send!(application, effectiveAppearance);
        let name: Str = send!(current, name);
        let material = Material::from_str(&self.cfg.material).effective(reduce_transparency());
        self.pal = Palette::with_material(name.to_string().contains("Dark"), material);
        apply_window_material(&self.window, material != Material::Solid, self.pal.bar);
    }
    pub fn log_row_height(&self) -> f64 {
        let root: Obj = send!(self.window, contentView);
        if root.h() <= 785. { 29. } else { 33. }
    }
    pub fn root(&self) -> PathBuf {
        self.repo.as_ref().map(|repo| repo.root.clone()).unwrap_or_else(std::env::temp_dir)
    }
    pub fn git(&self) -> bool {
        self.repo.as_ref().is_none_or(Repository::is_git)
    }
    pub fn repo(&self) -> Result<Repository> {
        self.repo.clone().ok_or_else(|| "请先打开仓库".into())
    }
    pub fn runner(&self) -> Runner {
        let mut cfg = self.cfg.clone();
        cfg.ignored_files = self.s.file_filter == 4;
        cfg.list_tracked = self.s.file_filter == 6;
        let mut runner = Runner::new(self.root(), cfg);
        runner.explicit_bare = self.repo.as_ref().is_some_and(|repo| repo.bare);
        runner
    }
    pub fn save(&self) {
        if self.config_valid
            && let Err(e) = self.cfg.save()
        {
            eprintln!("无法保存配置 {e}")
        }
    }
    fn save_view(&mut self) {
        let Some(repo) = &self.repo else { return };
        let s = &mut self.s;
        let page = match self.page {
            Page::Status => "status",
            Page::Search => "search",
            _ => "history",
        };
        for (k, t) in &self.layout.tables {
            let p = t.origin();
            s.scroll.insert(k.clone(), (p.x, p.y));
        }
        let mut collapsed = s.collapsed.iter().cloned().collect::<Vec<_>>();
        collapsed.sort();
        let saved = SavedView {
            page: page.into(),
            file_filter: s.file_filter,
            sort: s.sort,
            log_start: s.log_start,
            draft: if s.draft == s.snapshot.initial_message() {
                String::new()
            } else {
                s.draft.clone()
            },
            amend: s.amend,
            revision: s.revision.clone(),
            branch: s.query.branch.clone(),
            search: s.query.search.clone(),
            field: s.query.field,
            file_history: s.query.path.clone(),
            paths: s.selected_paths.clone(),
            staged: s.source == Source::Index,
            work: s.work_row,
            collapsed,
            scroll: s.scroll.clone(),
        };
        self.cfg.views.insert(repo.root.clone(), saved);
    }
    pub fn close(&mut self) {
        self.previews.clear();
        self.capture_fields();
        self.save_view();
        self.layout.save(&mut self.cfg);
        self.save();
    }
    pub fn notify(&mut self, s: impl Into<String>) {
        self.notice = s.into();
        self.notice_at = Instant::now();
        self.ready_repo = None;
        self.needs_redraw = true
    }
    pub fn remember(&mut self) {
        self.capture_fields();
        self.save_view();
        self.tasks.leave();
        if let (Some(bar), Some(repo)) = (&mut self.menu_bar, &self.repo)
            && self.cfg.menu_bar_scope == gitaa::config::MenuBarScope::Open
            && self.s.initialized
            && !self.s.status_failed
        {
            bar.overview.remember(repo, &self.s.snapshot, self.watch.take());
        }
        self.watch = None;
        if let Some(repo) = self.repo.take() {
            self.s.page = self.page;
            self.sessions.insert(repo.root, std::mem::take(&mut self.s));
        }
        self.layout.save(&mut self.cfg);
        self.layout = Layout::default();
        self.reset_scroll = true;
        self.last_table.clear();
        self.notice.clear();
        self.ready_repo = None;
    }
    pub fn home(&mut self, route: Page) {
        if matches!(route, Page::Clone | Page::Create | Page::Add)
            && !matches!(self.page, Page::Clone | Page::Create | Page::Add)
        {
            self.before_form =
                (self.page, self.repo.as_ref().map(|r| r.root.clone()), self.group.clone());
        }
        if self.repo.is_some() {
            self.remember()
        }
        if matches!(route, Page::Local | Page::Remote) && route != self.page {
            self.search.clear();
        }
        self.cfg.current = None;
        self.page = route;
        self.new_tab = true;
        self.needs_redraw = true;
        self.save()
    }
    pub fn allow_repository(&mut self, repo: &Repository) -> bool {
        if !self.cfg.confirm_trust {
            return true;
        }
        let identity = match gitaa::config::RepositoryIdentity::read(&repo.root) {
            Ok(id) => id,
            Err(e) => {
                self.error(&e);
                return false;
            }
        };
        let prior = self.cfg.bookmarks.iter().find(|b| b.root == repo.root && b.trusted);
        if prior.and_then(|b| b.trusted_identity.as_ref()) != Some(&identity) {
            let changed = if prior.is_some() {
                "此路径对应的仓库目录已更换，需要重新确认。\n\n"
            } else {
                ""
            };
            let msg = format!(
                "{changed}{}    {}\n\n仓库的配置、过滤器和钩子可以在你的账户下执行命令。请仅打开来源可信的仓库。",
                repo.kind.name(),
                repo.root.display()
            );
            if alert("信任此仓库？", &msg, &["信任并打开", "取消"], false, None) != 0 {
                return false;
            }
            let b = self.cfg.bookmark(&repo.root);
            b.trusted = true;
            b.trusted_identity = Some(identity);
            self.save()
        }
        true
    }
    pub fn open(&mut self, path: &Path) -> Result<()> {
        let repo = Repository::discover(path)?;
        if !self.allow_repository(&repo) {
            return Ok(());
        }
        self.remember();
        self.s =
            self.sessions.remove(&repo.root).unwrap_or_else(|| Session::restore(&self.cfg, &repo.root));
        if repo.bare && self.s.page == Page::Status {
            self.s.page = Page::History
        }
        self.page = self.s.page;
        self.cfg.opened(&repo.root);
        self.new_tab = false;
        self.cfg.bookmark(&repo.root).vcs = repo.kind.name().to_owned();
        self.watch = super::watch::Watch::start(&repo.root);
        self.repo = Some(repo);
        self.save();
        menu::install(&self.cfg);
        self.needs_redraw = true;
        self.refresh()
    }
    pub fn close_tab(&mut self, index: usize) -> Result<()> {
        if index == self.cfg.open.len() {
            self.new_tab = false;
            if let Some(p) = self.cfg.open.last().cloned() {
                self.open(&p)?
            } else {
                self.home(Page::Local)
            }
            return Ok(());
        }
        let Some(p) = self.cfg.open.get(index).cloned() else { return Ok(()) };
        let current = self.cfg.current.as_ref() == Some(&p);
        let draft = if current { Some(&self.s) } else { self.sessions.get(&p) };
        let unsaved = draft.map_or_else(
            || self.cfg.views.get(&p).is_some_and(|v| !v.draft.trim().is_empty()),
            |s| !s.draft.trim().is_empty() && s.draft != s.snapshot.initial_message(),
        );
        if unsaved
            && !confirm("关闭仓库标签？", "尚未提交的说明将会丢失，工作区和暂存区保持不变。", "关闭")
        {
            return Ok(());
        }
        self.cfg.open.remove(index);
        if current {
            self.remember();
            if let Some(n) =
                self.cfg.open.get(index.min(self.cfg.open.len().saturating_sub(1))).cloned()
            {
                self.open(&n)?
            } else {
                self.home(Page::Local)
            }
        }
        self.sessions.remove(&p);
        self.cfg.views.remove(&p);
        self.save();
        self.needs_redraw = true;
        Ok(())
    }
    pub fn refresh(&mut self) -> Result<()> {
        let repo = self.repo()?;
        if self.tasks.busy(&repo.root) {
            return Ok(());
        }
        self.last_refresh = Instant::now();
        self.tasks.submit(Slot::Status, "正在刷新仓库", self.runner(), move |r| {
            Ok(Payload::Status(Box::new(repo::snapshot(r, &repo)?)))
        })
    }
    pub fn load_log(&mut self, append: bool) -> Result<()> {
        let repo = self.repo()?;
        let q = self.s.query.clone();
        let skip = if append { self.s.rows.len() } else { 0 };
        let pos = self.s.log_start.saturating_add(skip);
        let anchor = if append || self.s.work_row || self.s.focus_next_log {
            None
        } else {
            self.s.revision.first().cloned()
        };
        self.tasks.submit(Slot::Log, "载入提交历史", self.runner(), move |r| {
            let mut rows = repo::history(r, &repo, &q, pos, PAGE + 1)?;
            let mut start = pos;
            // A fetch can prepend enough remote commits to move the selection outside
            // this page. Look up the object using exactly the current log filters.
            if let Some(oid) = anchor
                && !rows.iter().take(PAGE).any(|c| c.oid == oid)
                && let Some(index) = repo::locate_in(r, &repo, &oid, &q)?
            {
                start = index.saturating_sub(PAGE / 2);
                rows = repo::history(r, &repo, &q, start, PAGE + 1)?;
            }
            Ok(Payload::Log(skip, start, rows))
        })
    }
    pub fn inspect(&mut self) -> Result<()> {
        self.tasks.retire(Slot::Diff);
        self.tasks.retire(Slot::Inspect);
        self.tasks.retire(Slot::Stats);
        self.s.stats = None;
        if self.s.work_row && self.s.file.is_none() && self.page.history() {
            self.needs_redraw = true;
            return Ok(());
        }
        if self.s.work_row || !self.page.history() {
            return self.show_work_diff();
        }
        let Some(c) = self.s.selected_commit() else {
            self.s.detail = Rc::default();
            self.s.clear_diff();
            return Ok(());
        };
        let repo = self.repo()?;
        let compare = self.s.revision.last().filter(|id| **id != c.oid).cloned();
        let custom = self.s.compare_to.clone();
        let browse = self.s.browse_tree;
        let is_stash = compare.is_none()
            && custom.is_empty()
            && self.s.snapshot.refs.iter().any(|rf| rf.kind == RefKind::Stash && rf.oid == c.oid);
        self.tasks.submit(Slot::Inspect, "读取提交详情", self.runner(), move |r| {
            let compare =
                if custom.is_empty() { compare } else { Some(repo::resolve(r, &repo, &custom)?) };
            let mut detail = if is_stash {
                repo::stash_detail(r, &repo, &c)?
            } else {
                repo::detail(r, &repo, &c, compare.as_deref())?
            };
            if browse {
                detail.files = content::manifest(r, repo.is_git(), Some(&c.oid))?;
                detail.description.insert_str(0, &format!("完整版本: {} 个文件\n", detail.files.len()));
            } else if let Some(id) = compare {
                detail.description.insert_str(
                    0,
                    &format!(
                        "比较: {} → {}    ·    {} 个文件\n",
                        id.get(..10).unwrap_or(&id),
                        c.short(),
                        detail.files.len()
                    ),
                );
            }
            Ok(Payload::Detail(detail))
        })
    }
    pub fn show_work_diff(&mut self) -> Result<()> {
        let old = self.s.file.clone();
        let term = self.s.filter.to_lowercase();
        let files = self
            .s
            .snapshot
            .files
            .iter()
            .chain(self.s.snapshot.clean.iter().filter(|_| self.s.file_filter == 6))
            .filter(|f| self.s.visible(f, &term));
        let mut f = files.clone().find(|f| old.as_ref().is_some_and(|o| o.path == f.path)).cloned();
        if f.is_none() {
            f = files
                .clone()
                .find(|f| f.pending() && f.work != '!')
                .or_else(|| files.clone().next())
                .cloned()
        }
        if let Some(f) = f {
            let src = if f.staged() && (!f.pending() || self.s.source == Source::Index) {
                Source::Index
            } else {
                Source::Work
            };
            let keep = files
                .filter(|f| !self.git() || if src == Source::Index { f.staged() } else { f.pending() })
                .map(|f| &f.path)
                .collect::<HashSet<_>>();
            self.s.selected_paths.retain(|p| keep.contains(p));
            self.preview(f, src)
        } else {
            self.tasks.retire(Slot::Diff);
            self.s.clear_diff();
            Ok(())
        }
    }
    pub fn annotate(&mut self) -> Result<()> {
        let repo = self.repo()?;
        let file = self.file()?;
        let src = self.s.source.clone();
        if self.s.patch.binary {
            return Err("二进制文件没有可追溯的文本行。".into());
        }
        self.tasks.submit(Slot::Diff, "逐行追溯", self.runner(), move |r| {
            let lines = content::blame(r, &repo, &file, &src)?;
            Ok(Payload::Blame(file, src, lines))
        })
    }
    pub fn preview(&mut self, file: File, src: Source) -> Result<()> {
        let repo = self.repo()?;
        if self.s.file.as_ref() != Some(&file) || self.s.source != src {
            self.selection_dirty = true;
            self.s.patch = Rc::default();
            self.s.images = None;
            self.s.annotations = None;
            self.s.image_mode = 0
        }
        if !self.s.selected_paths.contains(&file.path) {
            self.s.selected_paths = vec![file.path.clone()]
        }
        self.s.file = Some(file.clone());
        self.s.source = src.clone();
        if self.s.annotations.is_some() {
            return self.annotate();
        }
        self.tasks.submit(Slot::Diff, "读取文件差异", self.runner(), move |r| {
            let p = repo::diff(r, &repo, &file, &src)?;
            let images = if p.binary { content::images(r, &repo, &file, &src) } else { None };
            Ok(Payload::Diff(file, src, p, images))
        })
    }
}

impl App {
    pub fn write(&mut self, title: &str, jobs: Vec<Job>) -> Result<()> {
        if jobs.is_empty() {
            return Ok(());
        }
        self.repo()?;
        self.needs_redraw = true;
        self.tasks.submit(Slot::Write, title, self.runner(), move |r| {
            tasks::sequence(r, jobs).map(Payload::Written)
        })
    }
    pub fn show_job(&mut self, title: &str, j: Job) -> Result<()> {
        self.tasks.submit(Slot::Other, title, self.runner(), move |r| {
            Ok(Payload::Text(r.execute(j)?.message()))
        })
    }
    pub fn result(&mut self, t: tasks::Task, result: Result<Payload>) -> Result<()> {
        let current = self.repo.as_ref().is_some_and(|r| r.root == t.root);
        if self.repo.is_some() && !current && t.slot != Slot::Write {
            return Ok(());
        }
        self.needs_redraw = true;
        if current && t.slot == Slot::Status {
            self.s.status_failed = result.is_err();
        }
        let form_matched = self.form.pending.as_ref().is_some_and(|c| t.matches_cancel(c));
        if form_matched {
            self.form.pending = None;
        }
        let payload = match result {
            Ok(value) => value,
            Err(e) => {
                if t.slot == Slot::Write && current {
                    self.refresh()?;
                }
                if e == "已取消" {
                    if form_matched || t.title.starts_with("克隆") || t.title.starts_with("创建") {
                        self.notify(format!("{}已取消，可能留下部分文件", t.title));
                    } else {
                        self.notify(e);
                    }
                    return Ok(());
                }
                if matches!(t.slot, Slot::Status | Slot::Diff | Slot::Log | Slot::Inspect | Slot::Stats)
                {
                    self.notify(format!("{}失败 · {e}", t.title));
                    return Ok(());
                }
                return Err(format!("{}\n{e}", t.title));
            }
        };
        match payload {
            Payload::Status(snapshot) => {
                self.last_refresh = Instant::now();
                let first = !self.s.initialized;
                let refs_changed = self.s.snapshot.head != snapshot.head
                    || self.s.snapshot.refs != snapshot.refs
                    || self.s.snapshot.branch != snapshot.branch;
                self.s.hg_selected.retain(|p| snapshot.files.iter().any(|f| &f.path == p));
                if !first
                    && self.s.snapshot.head != snapshot.head
                    && self.s.revision.len() == 1
                    && self.s.revision[0] == self.s.snapshot.head
                    && !self.s.work_row
                    && self.page == Page::History
                    && self.s.query.path.is_none()
                    && matches!(self.s.query.branch.as_str(), "" | "HEAD")
                {
                    self.s.detail = Rc::default();
                    self.s.revision = vec![snapshot.head.clone()];
                    self.s.focus_next_log = true;
                    self.s.log_start = 0;
                    self.s.clear_diff();
                }
                if first || self.s.snapshot.sign_commits != snapshot.sign_commits {
                    self.s.sign = self.cfg.sign || snapshot.sign_commits;
                }
                if first || self.s.snapshot.initial_message() != snapshot.initial_message() {
                    // Do not reset an edited merge description when the index changes.
                    let replace =
                        self.s.draft.is_empty() || self.s.draft == self.s.snapshot.initial_message();
                    if replace || first {
                        self.s.clean_message = !snapshot.initial_message().is_empty()
                    }
                    if replace {
                        self.s.draft = snapshot.initial_message().to_owned()
                    }
                }
                if !self.s.query.branch.is_empty() {
                    let is_filter = |r: &Reference| {
                        if r.kind == RefKind::Stash {
                            r.oid == self.s.query.branch
                        } else {
                            r.name == self.s.query.branch
                                || self.s.query.branch.starts_with("refs/")
                                    && r.qualified() == self.s.query.branch
                        }
                    };
                    if self.s.snapshot.refs.iter().any(is_filter)
                        && !snapshot.refs.iter().any(is_filter)
                    {
                        self.s.query.branch.clear();
                        self.s.log_start = 0;
                        self.s.revision.clear();
                        self.s.clear_diff();
                    }
                }
                let old_work = self.s.work_row;
                self.s.snapshot = Rc::new(*snapshot);
                self.s.initialized = true;
                if first
                    && self.s.snapshot.head.is_empty()
                    && self.s.snapshot.refs.is_empty()
                    && self.enabled("status")
                {
                    self.page = Page::Status
                }
                if self.page.history() {
                    if !self.s.changed() {
                        self.s.work_row = false
                    }
                    if first
                        || refs_changed
                        || self.s.rows.is_empty() && !self.tasks.has(Slot::Log, &t.root)
                    {
                        self.load_log(false)?;
                    } else if self.s.work_row
                        || old_work != self.s.work_row
                        || self.s.inspecting() && self.s.detail.oid.is_empty()
                    {
                        self.inspect()?;
                    }
                } else {
                    self.show_work_diff()?
                }
            }
            Payload::Log(skip, start, mut rows) => {
                if !self.page.history() {
                    return Ok(());
                }
                if skip == 0 && rows.is_empty() && self.s.log_start > 0 {
                    self.s.log_start = 0;
                    return self.load_log(false);
                }
                if skip == 0 {
                    if !self.s.focus_next_log
                        && !self.s.work_row
                        && let Some(oid) = self.s.revision.first()
                        && let Some(previous) =
                            self.s.rows.iter().position(|row| row.commit.oid == *oid)
                        && let Some(index) = rows.iter().take(PAGE).position(|c| c.oid == *oid)
                        && let Some(table) = self.layout.tables.get("log")
                    {
                        let pos = table.origin();
                        let delta = index as f64 - previous as f64;
                        let row_h = self.log_row_height();
                        self.s.scroll.insert("log".into(), (pos.x, (pos.y + delta * row_h).max(0.)));
                    }
                    self.s.log_start = start;
                    self.s.rows = Rc::default();
                    self.s.graph = Graph::default();
                }
                if skip != self.s.rows.len() {
                    return Ok(());
                }
                self.s.more = rows.len() > PAGE;
                rows.truncate(PAGE);
                // Search matches need not include a commit's parents. Do not keep
                // an unbounded lane for each parent omitted by the filter.
                let matching = if self.s.query.search.is_empty() && self.s.query.path.is_none() {
                    None
                } else {
                    Some(rows.iter().map(|c| c.oid.clone()).collect::<HashSet<_>>())
                };
                for c in rows {
                    let graph = if let Some(matches) = &matching {
                        let parents = c
                            .parents
                            .iter()
                            .filter(|p| matches.contains(*p))
                            .cloned()
                            .collect::<Vec<_>>();
                        self.s.graph.push(&c.oid, &parents)
                    } else {
                        self.s.graph.push(&c.oid, &c.parents)
                    };
                    Rc::make_mut(&mut self.s.rows).push(Rc::new(LogRow { commit: c, graph }));
                }
                if skip == 0 {
                    self.s.manual_focus = std::mem::take(&mut self.s.focus_next_log);
                    if !self.s.show_work() {
                        self.s.work_row = false
                    }
                    if !self.s.work_row && self.s.selected_commit().is_none() {
                        self.s.revision =
                            self.s.rows.first().map(|r| vec![r.commit.oid.clone()]).unwrap_or_default();
                        self.s.work_row = self.s.revision.is_empty() && self.s.show_work();
                    }
                    self.inspect()?;
                }
            }
            Payload::Detail(d) => {
                if !self.s.inspecting() || self.s.revision.first() != Some(&d.oid) {
                    return Ok(());
                }
                let term = self.s.filter.to_lowercase();
                let mut filtered = d
                    .files
                    .iter()
                    .filter(|f| term.is_empty() || f.name().to_lowercase().contains(&term));
                let file = filtered
                    .clone()
                    .find(|f| self.s.file.as_ref().is_some_and(|o| o.path == f.path))
                    .or_else(|| filtered.next())
                    .cloned();
                // Computing line counts may require reading large blobs. Keep it off
                // the critical path for showing the file list and selected diff.
                if self.git()
                    && !self.s.browse_tree
                    && d.untracked_oid.is_empty()
                    && !d.files.is_empty()
                {
                    let (base, oid) = (d.base.clone(), d.oid.clone());
                    self.tasks.submit(Slot::Stats, "统计提交规模", self.runner(), move |r| {
                        let counts = repo::statistics(r, &base, &oid)?;
                        Ok(Payload::Stats(base, oid, counts))
                    })?;
                }
                self.s.detail = Rc::new(d);
                if let Some(f) = file {
                    let src = self.s.detail.source(&f);
                    self.preview(f, src)?
                } else {
                    self.s.clear_diff()
                }
            }
            Payload::Stats(base, oid, counts) => {
                if self.s.inspecting() && self.s.detail.oid == oid && self.s.detail.base == base {
                    self.s.stats = Some(counts)
                }
            }
            Payload::Diff(f, src, p, images) => {
                if self.s.file.as_ref() == Some(&f) && self.s.source == src {
                    if self.s.patch.raw != p.raw
                        || self.s.patch.truncated != p.truncated
                        || self.s.patch.binary != p.binary
                    {
                        self.s.patch = Rc::new(p);
                    }
                    self.s.images = images.map(Rc::new);
                    if f.whole() && self.s.images.is_some() {
                        self.s.image_mode = 3
                    }
                    self.last_refresh = Instant::now();
                }
            }
            Payload::Blame(f, src, lines) => {
                if self.s.file.as_ref() == Some(&f) && self.s.source == src {
                    self.s.annotations = Some(Rc::new(lines));
                    self.last_refresh = Instant::now();
                }
            }
            Payload::Portrait(key, image) => self.portraits.insert(key, image),
            Payload::Update(manual, outcome) => self.handle_update_result(manual, outcome)?,
            Payload::UpdateDownloaded(path, bytes) => self.update_downloaded(path, bytes),
            Payload::GlobalGit(source) => self.global_git(source)?,
            Payload::SigningKeys(keys) => self.choose_signer(keys)?,
            Payload::Sourcetree(path, outcome) => self.preview_sourcetree(&path, outcome)?,
            Payload::BookmarkWeb(urls) => {
                if self.page == Page::Local {
                    self.open_bookmark_remote(urls)?
                }
            }
            Payload::Previewed(preview) => {
                if let Some(file) = preview {
                    self.previews.push(file)
                }
            }
            Payload::Paused(_) => {
                self.notify("历史编辑已暂停，处理更改后可以继续或终止。");
                if current {
                    self.page = Page::Status;
                    self.refresh()?;
                }
            }
            Payload::Written(log) => {
                self.notify(format!("{} · 已完成", t.title));
                if current {
                    self.refresh()?
                }
                if !log.is_empty() {
                    self.notice = format!("{} · 已完成  ·  查看命令输出", t.title);
                }
            }
            Payload::Committed(message, push_failure) => {
                self.cfg.record_commit(&message);
                if let Some(v) = self.cfg.views.get_mut(&t.root) {
                    if v.draft.trim() == message.trim() {
                        v.draft.clear();
                    }
                    v.amend = false;
                }
                if let Some(s) =
                    if current { Some(&mut self.s) } else { self.sessions.get_mut(&t.root) }
                {
                    if s.draft.trim() == message.trim() {
                        s.draft = s.snapshot.template.clone();
                        s.clean_message = !s.draft.is_empty();
                    }
                    s.amend = false;
                    s.skip_hooks = false;
                    s.revision.clear();
                    s.work_row = false;
                    s.close_branch = false;
                    s.author.clear();
                    s.sign = self.cfg.sign || s.snapshot.sign_commits;
                }
                self.save();
                if current {
                    self.refresh()?;
                }
                if let Some(e) = push_failure {
                    return Err(format!("本地提交已成功，推送失败。请直接重试推送。\n{e}"));
                }
                self.notify("提交成功")
            }
            Payload::Created { root, label, group, account, open } => {
                let b = self.cfg.bookmark(&root);
                if let Ok(repo) = Repository::discover(&root) {
                    b.vcs = repo.kind.name().to_string();
                }
                if !label.is_empty() {
                    b.label = label
                }
                b.group = group;
                b.account = account;
                let title = b.label.clone();
                self.save();
                if form_matched && matches!(self.page, Page::Clone | Page::Create) {
                    if open { self.open(&root)? } else { self.home(Page::Local) }
                } else {
                    self.notify(format!("仓库已就绪 · {title}  ·  点击打开"));
                    self.ready_repo = Some(root);
                }
            }
            Payload::Text(s) => self.display(&t.title, if s.is_empty() { "没有输出" } else { &s }),
            Payload::Action(output) => {
                if current {
                    self.refresh()?
                }
                self.display(&t.title, if output.is_empty() { "操作完成" } else { &output })
            }
            Payload::OpenUrl(s) => {
                self.notify(format!("{} · 已完成", t.title));
                open_url(&s);
                if self.page == Page::Remote {
                    self.load_hosted()?
                }
            }
            Payload::Probe(address, kind, message) => {
                if self.page == Page::Clone && self.form.url.trim() == address {
                    self.form.kind = kind;
                    self.form.verification = Some((address, message));
                }
            }
            Payload::Authorized(binding) => self.save_account(*binding)?,
            Payload::Scopes(id, scopes) => {
                if self.page == Page::Remote
                    && self.cfg.accounts.get(self.account).is_some_and(|a| a.id() == id)
                {
                    self.select_scope(scopes)?
                }
            }
            Payload::Hosted(list) => {
                self.hosted = list;
                if self.hosted.is_empty() {
                    self.notify("当前账户没有可见仓库")
                }
            }
            Payload::Jump(oid, index, base) => {
                self.s.compare_to = base;
                self.s.browse_tree = false;
                self.s.filter.clear();
                self.page = Page::History;
                self.s.detail = Rc::default();
                self.s.revision = vec![oid.clone()];
                self.s.work_row = false;
                self.s.clear_diff();
                if self.s.selected_commit().is_none()
                    || !self.s.query.search.is_empty()
                    || !self.s.query.branch.is_empty()
                    || self.s.query.path.is_some()
                {
                    self.s.query = Query {
                        branch: if index.is_some() { String::new() } else { oid },
                        all_remotes: true,
                        date_order: self.cfg.sort_date,
                        ..Default::default()
                    };
                    self.s.log_start = index.unwrap_or(0).saturating_sub(PAGE / 2);
                    self.s.focus_next_log = true;
                    self.load_log(false)?
                } else {
                    self.s.manual_focus = true;
                    self.inspect()?
                }
            }
            Payload::AiPrepared(request, staged) => self.confirm_ai(request, staged)?,
            Payload::AiGenerated(request, message) => self.apply_ai(request, message)?,
            Payload::Amend(msg) => {
                if self.s.amend
                    && (self.s.draft.is_empty()
                        || confirm("替换提交说明？", "当前说明将替换为上次提交说明。", "替换"))
                {
                    self.s.draft = msg
                }
            }
        }
        Ok(())
    }
    pub fn display(&self, title: &str, msg: &str) {
        let view = panel(rect(0., 0., 735., 405.), self.pal.paper);
        let (_, e) = editor(&view, view.bounds(), msg, false, true, self.pal.fg, self.pal.paper);
        set!(e,setAccessibilityLabel:&*ns(title));
        if alert(title, "", &["关闭", "复制全部"], false, Some(&view)) == 1 {
            clip(msg)
        }
    }
    // Replacing an NSTextInputClient while its IME is showing candidates
    // commits the unconverted text. Process queued events after composition.
    pub fn composing(&self) -> bool {
        let responder: Option<Obj> = send!(self.window, firstResponder);
        responder.is_some_and(|v| {
            let supported: bool = send!(v,respondsToSelector:objc2::sel!(hasMarkedText));
            supported && send!(v, hasMarkedText)
        })
    }
    pub fn tick(&mut self) {
        self.ticks = self.ticks.wrapping_add(1);
        if self.ticks.is_multiple_of(30) {
            let dark = self.pal.dark;
            let material = self.pal.material;
            self.theme();
            if dark != self.pal.dark || material != self.pal.material {
                self.capture_fields();
                self.needs_redraw = true
            }
        }
        let expired = !self.notice.is_empty() && self.notice_at.elapsed() > Duration::from_secs(8);
        // Splitters run their own mouse tracking loop. When it ends, refresh
        // measured rows even when no Git results or window events have arrived.
        let reflow = ["diff", "annotation", "log"]
            .iter()
            .any(|key| self.layout.tables.get(*key).is_some_and(|t| t.needs_reflow()));
        if !self.tasks.is_idle() || expired || reflow {
            self.capture_fields()
        }
        self.needs_redraw |= reflow;
        while let Some((t, result)) = self.tasks.take() {
            if let Err(e) = self.result(t, result) {
                self.error(&e)
            }
        }
        if let Some(repo) = &self.repo
            && self.tasks.is_idle_for(&repo.root)
            && self.last_refresh.elapsed() >= Duration::from_millis(650)
            && self.watch.as_ref().map_or_else(
                || self.last_refresh.elapsed() > Duration::from_secs(15),
                super::watch::Watch::take,
            )
            && let Err(e) = self.refresh()
        {
            self.notify(e)
        }
        if expired && self.notice_at.elapsed() > Duration::from_secs(8) {
            self.notice.clear();
            self.ready_repo = None;
            self.needs_redraw = true;
        }
        if self.repo.is_some()
            && self.cfg.auto_fetch_minutes > 0
            && self.next_fetch.elapsed().as_secs() > u64::from(self.cfg.auto_fetch_minutes) * 60
            && !self.tasks.busy(&self.root())
        {
            self.next_fetch = Instant::now();
            let j = if self.git() {
                let cmd = Job::git(["fetch", "--all", "--progress"]);
                // Never overwrite local tags on an unattended background refresh.
                if self.cfg.fetch_tags { cmd.arg("--tags") } else { cmd }
            } else {
                Job::hg(["pull"])
            };
            if let Err(e) = self.write("自动抓取", vec![j]) {
                self.notify(e)
            }
        }
        let busy = self.tasks.visible_signature();
        if busy != self.progress_visible {
            self.progress_visible = busy;
            self.needs_redraw = true
        }
        // Process all queued mouse and drag events against their original
        // tables before replacing the file and diff views.
        self.needs_redraw |= std::mem::take(&mut self.selection_dirty);
        if self.needs_redraw {
            self.rebuild()
        } else {
            self.refresh_progress_views();
        }
        if let Some(bar) = &mut self.menu_bar
            && bar.overview.poll(&self.cfg, &self.tasks)
        {
            self.update_menu_bar();
        }
        #[cfg(test)]
        if super::testing::drive(self) {
            return;
        }
        if self.screen.is_some() && self.tasks.is_idle() && self.ticks >= 12 {
            self.ticks = 0;
            if let Some(action) = self.test_seq.pop() {
                self.handle(&action)
            } else {
                let file = self.screen.take().unwrap();
                let content: Obj = send!(self.window, contentView);
                let ok = capture(&content, &file);
                eprintln!(
                    "Capture {:?} {}x{}: {ok}, {}",
                    self.page,
                    content.w(),
                    content.h(),
                    self.notice
                );
                self.handle("quit");
            }
        }
    }
    pub fn error(&mut self, s: &str) {
        #[cfg(test)]
        if super::testing::expected_error(s) {
            return;
        }
        if self.screen.is_some() {
            eprintln!("Gitaa: {s}");
            self.notify(s);
        } else if s.len() > 450 {
            self.display("操作失败", s)
        } else {
            info("操作失败", s)
        }
    }
    pub fn handle(&mut self, key: &str) {
        self.capture_fields();
        if let Err(e) = self.route(key) {
            self.error(&e)
        }
        let busy = self.tasks.visible_signature();
        if busy != self.progress_visible {
            self.progress_visible = busy;
            self.needs_redraw = true
        }
        if self.needs_redraw {
            self.rebuild()
        }
    }
    pub fn task_progress_summary(
        &self,
        task: &tasks::Task,
        include_count: bool,
    ) -> (String, Option<u8>) {
        let p = task.progress();
        let elapsed = task.elapsed_text();
        let detail = if !p.text.is_empty() {
            p.text
        } else if task.since.elapsed().as_secs() >= 2 {
            "处理中…".into()
        } else {
            String::new()
        };
        let mut parts = vec![task.title.clone()];
        if !detail.is_empty() {
            parts.push(detail);
        }
        if !elapsed.is_empty() {
            parts.push(elapsed);
        }
        let mut line = parts.join(" · ");
        if include_count {
            let writes = self.tasks.background_writes().len();
            if writes > 1 {
                line.push_str(&format!(" (+{} 项后台)", writes - 1));
            }
        }
        (line, p.percent)
    }
    pub fn form_progress_summary(&self) -> (String, Option<u8>) {
        let Some(task) = self.form.pending.as_ref().and_then(|c| self.tasks.find_cancel(c)) else {
            return ("正在准备…".into(), None);
        };
        let p = task.progress();
        let elapsed = task.elapsed_text();
        let detail =
            if p.text.is_empty() { "正在连接远程并准备传输…".into() } else { p.text };
        let text = if elapsed.is_empty() { detail } else { format!("{detail} · {elapsed}") };
        (text, p.percent)
    }
    fn refresh_progress_views(&self) {
        if self.layout.progress_views.is_empty() {
            return;
        }
        let phase = f64::from(self.ticks % 60) / 60.;
        let status_info = self.tasks.visible_active().map(|t| self.task_progress_summary(t, true));
        let form_info = self.form.pending.is_some().then(|| self.form_progress_summary());
        for view in &self.layout.progress_views {
            let Some((text, percent)) = (if view.for_form { &form_info } else { &status_info }) else {
                continue;
            };
            if view.label.value() != *text {
                view.label.set_value(text);
                view.label.tip(text);
            }
            let (old_percent, _) = view.state.get();
            if *percent != old_percent || (percent.is_none() && self.ticks.is_multiple_of(2)) {
                view.state.set((*percent, phase));
                set!(view.bar, setNeedsDisplay: true);
            }
        }
    }
    pub fn quit(&mut self) {
        if self.tasks.active().is_some_and(|t| t.slot == Slot::Write) {
            self.show_window();
            info("操作尚未完成", "请先完成或取消进行中的仓库操作。");
            return;
        }
        self.close();
        unsafe {
            let app: Obj = msg_send![class!(NSApplication), sharedApplication];
            let _: () = msg_send![&*app,terminate:Option::<&AnyObject>::None];
        }
    }
}
pub fn capture(view: &Obj, path: &str) -> bool {
    set!(view, layoutSubtreeIfNeeded);
    set!(view, displayIfNeeded);
    let bounds = view.bounds();
    let rep: Option<Obj> = send!(view,bitmapImageRepForCachingDisplayInRect:bounds);
    let Some(rep) = rep else { return false };
    set!(view,cacheDisplayInRect:bounds,toBitmapImageRep:&*rep);
    let dict: Obj = unsafe { msg_send![class!(NSDictionary), dictionary] };
    let data: Option<Obj> = send!(rep,representationUsingType:4usize,properties:&*dict);
    data.is_some_and(|d| send!(d,writeToFile:&*ns(path),atomically:true))
}
