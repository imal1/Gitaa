use super::{app::*, art::*, menu, native::*, tasks::Slot};
use gitaa::{
    Result,
    config::expand,
    vcs::repo::{self, File, Query, RefKind, Source},
};
use std::rc::Rc;

pub fn ask(
    title: &str,
    desc: &str,
    fields: &[(&str, &str)],
    ok: &str,
    p: Palette,
) -> Option<Vec<String>> {
    let view = panel(rect(0., 0., 545., (fields.len() * 37) as f64), p.bar);
    let mut inputs = vec![];
    for (i, (name, default)) in fields.iter().enumerate() {
        let y = i as f64 * 37.;
        text(&view, rect(2., y + 6., 139., 24.), name, 12., p.fg, false);
        let e = input(&view, rect(141., y + 2., 401., 27.), default, name, "", false);
        inputs.push(e);
    }
    if alert(title, desc, &[ok, "取消"], false, Some(&view)) != 0 {
        return None;
    }
    Some(inputs.iter().map(|v| v.value().trim().to_owned()).collect())
}
pub fn one(title: &str, name: &str, default: &str, p: Palette) -> Option<String> {
    ask(title, "", &[(name, default)], "确定", p).and_then(|v| v.into_iter().next())
}
pub fn index(s: &str) -> Result<usize> {
    s.parse().map_err(|_| "索引无效".into())
}
impl App {
    pub fn route(&mut self, key: &str) -> Result<()> {
        let (cmd, arg) = key.split_once(':').unwrap_or((key, ""));
        if matches!(cmd, "open_path" | "url") && !send!(self.window, isVisible) {
            self.show_window();
        }
        let redraw = match cmd {
            "relayout" => true,
            "showWindow" => {
                self.show_window();
                if matches!(arg, "open" | "status" | "settings") {
                    return self.route(arg);
                }
                false
            }
            "menuRepo" => {
                // The menu can outlive a tab reorder. Resolve the original root.
                if let Some(root) = self.cfg.open.iter().find(|p| p.to_str() == Some(arg)).cloned() {
                    self.show_window();
                    if self.repo.as_ref().is_none_or(|r| r.root != root) {
                        self.open(&root)?;
                    }
                }
                false
            }
            "refreshOverview" => {
                if let Some(bar) = &mut self.menu_bar {
                    bar.overview.refresh();
                }
                if let Some(repo) = &self.repo
                    && !self.tasks.has(Slot::Status, &repo.root)
                {
                    self.refresh()?;
                }
                false
            }
            "windowClosed" => {
                if self.menu_bar.is_some() {
                    self.close();
                } else {
                    self.quit();
                }
                false
            }
            "quit" => {
                self.quit();
                false
            }
            "cancelJob" => {
                self.tasks.cancel_active();
                true
            }
            "bgTasks" => {
                let items: Vec<(u64, String, String)> = self
                    .tasks
                    .active_list()
                    .into_iter()
                    .map(|t| {
                        let (summary, _) = self.task_progress_summary(t, false);
                        (t.id, summary, t.root.display().to_string())
                    })
                    .collect();
                if items.is_empty() {
                    self.notify("当前没有进行中的后台任务");
                    return Ok(());
                }
                let mut d = super::dialog::Dialog::wide(self.pal, 640.);
                let labels: Vec<String> =
                    items.iter().map(|(_, summary, root)| format!("{summary}  ({root})")).collect();
                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                d.note("后台任务在独立线程运行，可以继续在主窗口操作其他仓库。");
                d.choose("task", "进行中的任务", &refs, 0);
                if d.run("后台任务", "取消所选任务") {
                    if let Some((id, _, _)) = items.get(d.idx("task")) {
                        self.tasks.cancel(*id);
                        self.notify("已请求取消任务");
                    }
                    return Ok(());
                }
                false
            }
            "openReady" => {
                if let Some(path) = self.ready_repo.take() {
                    self.notice.clear();
                    self.open(&path)?;
                }
                true
            }
            "commands" => {
                self.display(
                    "命令历史",
                    &self.tasks.history.iter().rev().cloned().collect::<Vec<_>>().join("\n\n"),
                );
                false
            }
            "dismiss" => {
                self.notice.clear();
                self.ready_repo = None;
                true
            }
            "home" => {
                self.home(Page::Local);
                true
            }
            "importSourcetree" => {
                self.import_sourcetree(false)?;
                false
            }
            "remote" => {
                self.home(Page::Remote);
                self.load_hosted()?;
                true
            }
            "add" | "clone" | "create" => {
                self.tasks.retire(Slot::Probe);
                self.home(match cmd {
                    "clone" => Page::Clone,
                    "create" => Page::Create,
                    _ => Page::Add,
                });
                self.form =
                    Form { open: self.cfg.open_after_clone, recursive: true, ..Default::default() };
                true
            }
            "cancelFormJob" => {
                if let Some(cancel) = &self.form.pending {
                    cancel.stop();
                }
                true
            }
            "backgroundForm" => {
                if !matches!(self.page, Page::Clone | Page::Create) {
                    return Ok(());
                }
                self.tasks.retire(Slot::Probe);
                let (page, repo, group) = std::mem::take(&mut self.before_form);
                self.group = group;
                self.page = if page == Page::Remote { Page::Remote } else { Page::Local };
                self.form = Form::default();
                if let Some(path) = repo.filter(|p| self.cfg.open.contains(p)) {
                    self.open(&path)?;
                }
                self.notify("已转入后台运行，可在底部状态栏查看实时进度");
                true
            }
            "cancelForm" => {
                if !matches!(self.page, Page::Clone | Page::Create | Page::Add) {
                    return Ok(());
                }
                self.tasks.retire(Slot::Probe);
                let (page, repo, group) = std::mem::take(&mut self.before_form);
                self.group = group;
                self.page = if page == Page::Remote { Page::Remote } else { Page::Local };
                self.needs_redraw = true;
                if let Some(path) = repo.filter(|p| self.cfg.open.contains(p)) {
                    self.open(&path)?;
                }
                self.form = Form::default();
                true
            }
            "open" => {
                if let Some(path) = choose_path("打开本地仓库", true, false, "") {
                    self.open(&path)?
                }
                false
            }
            "open_path" => {
                self.open(&expand(arg))?;
                false
            }
            "theme" => {
                self.cfg.theme = arg.into();
                self.theme();
                self.save();
                true
            }
            "glass" => {
                self.cfg.material = Material::from_str(arg).key().into();
                self.theme();
                self.save();
                true
            }
            "appearance" => {
                let mark = |on: bool, label: &str| {
                    if on { format!("✓  {label}") } else { format!("　  {label}") }
                };
                let items = [
                    (mark(self.cfg.theme == "system", "跟随系统"), "theme:system"),
                    (mark(self.cfg.theme == "light", "浅色"), "theme:light"),
                    (mark(self.cfg.theme == "dark", "深色"), "theme:dark"),
                    ("-".into(), ""),
                    (
                        mark(
                            self.cfg.material == "standard" || self.cfg.material.is_empty(),
                            "标准玻璃",
                        ),
                        "glass:standard",
                    ),
                    (mark(self.cfg.material == "clear", "透亮玻璃"), "glass:clear"),
                    (mark(self.cfg.material == "solid", "降低透明度"), "glass:solid"),
                ];
                self.popup(
                    "appearance",
                    &items.iter().map(|(a, b)| (a.as_str(), *b)).collect::<Vec<_>>(),
                );
                false
            }
            "expand" => {
                self.s.full_diff = !self.s.full_diff;
                true
            }
            "tab" => {
                if let Some(p) = self.cfg.open.get(index(arg)?).cloned() {
                    self.open(&p)?
                } else {
                    self.home(Page::Local)
                }
                true
            }
            "tabName" | "tabLeft" | "tabRight" | "tabCopy" | "tabFinder" | "tabTerminal"
            | "tabOnly" | "tabCloseRight" => {
                let i = index(arg)?;
                let path = self.cfg.open.get(i).cloned().ok_or("未找到该仓库")?;
                match cmd {
                    "tabName" => {
                        let title = self.cfg.title(&path);
                        if let Some(s) = one("重命名仓库标签", "书签名称", &title, self.pal)
                            .filter(|s| !s.is_empty())
                        {
                            self.cfg.bookmark(&path).label = s;
                        }
                    }
                    "tabLeft" if i > 0 => self.cfg.open.swap(i, i - 1),
                    "tabRight" if i + 1 < self.cfg.open.len() => self.cfg.open.swap(i, i + 1),
                    "tabCopy" => clip(&path.to_string_lossy()),
                    "tabFinder" | "tabTerminal" => super::browser::open_with(
                        &path,
                        if cmd == "tabTerminal" { &self.cfg.terminal } else { "" },
                        false,
                    )?,
                    "tabOnly" | "tabCloseRight" => {
                        for n in (0..self.cfg.open.len()).rev() {
                            if n > i || cmd == "tabOnly" && n != i {
                                let previous = self.cfg.open.len();
                                self.close_tab(n)?;
                                if self.cfg.open.len() == previous {
                                    break;
                                }
                            }
                        }
                    }
                    _ => {}
                }
                self.save();
                true
            }
            "close" => {
                self.close_tab(index(arg)?)?;
                true
            }
            "closeTab" => {
                let idx = self
                    .cfg
                    .open
                    .iter()
                    .position(|p| Some(p) == self.cfg.current.as_ref())
                    .unwrap_or(self.cfg.open.len());
                if self.cfg.open.is_empty() {
                    self.quit()
                } else {
                    self.close_tab(idx)?
                }
                true
            }
            "prevTab" | "nextTab" => {
                let count = self.cfg.open.len() + usize::from(self.new_tab);
                if count > 0 {
                    let idx = self
                        .cfg
                        .open
                        .iter()
                        .position(|p| Some(p) == self.cfg.current.as_ref())
                        .unwrap_or(self.cfg.open.len());
                    let next =
                        if cmd == "prevTab" { (idx + count - 1) % count } else { (idx + 1) % count };
                    return self.route(&format!("tab:{next}"));
                }
                false
            }
            "tabs" => {
                let entries = self
                    .cfg
                    .open
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        (format!("{}   {}", self.cfg.title(p), p.display()), format!("tab:{i}"))
                    })
                    .collect::<Vec<_>>();
                self.popup(
                    "tabs",
                    &entries.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect::<Vec<_>>(),
                );
                false
            }
            "appmenu" => {
                self.popup(
                    "appmenu",
                    &[
                        ("打开仓库…", "open"),
                        ("新建标签页", "home"),
                        ("关闭标签页", "closeTab"),
                        ("-", ""),
                        ("设置…", "settings"),
                        ("Git 全局设置…", "globalGit"),
                        ("外部工具…", "tools"),
                        ("网络设置…", "networkSettings"),
                        ("后台任务…", "bgTasks"),
                        ("命令历史", "commands"),
                        ("-", ""),
                        ("使用帮助", "help"),
                        ("检查更新…", "checkUpdate"),
                        ("关于 Gitaa", "about"),
                        ("退出", "quit"),
                    ],
                );
                false
            }
            "refresh" => {
                if self.repo.is_some() {
                    self.refresh()?
                } else if self.page == Page::Remote {
                    self.load_hosted()?
                }
                true
            }
            "prepareCommit" => {
                self.route("status")?;
                if self.needs_redraw {
                    self.rebuild()
                }
                if let Some(draft) = self.layout.get("draft") {
                    let _: bool = send!(self.window,makeFirstResponder:&**draft);
                }
                false
            }
            "toggleStage" => {
                let file = self.file()?;
                let hg_selected = !self.git() && self.s.hg_selected.contains(&file.path);
                self.stage(self.s.source != Source::Index && !hg_selected, false)?;
                false
            }
            "history" | "search" | "status" | "cancelCommit" | "cancelSearch" => {
                if cmd == "cancelCommit" && self.page != Page::Status
                    || cmd == "cancelSearch" && self.page != Page::Search
                {
                    return Ok(());
                }
                if self.repo()?.bare && cmd == "status" {
                    return Err("裸仓库没有工作区，请先创建工作树。".into());
                }
                let (next, work_row) = match cmd {
                    "status" => (Page::Status, false),
                    "search" => (Page::Search, false),
                    "cancelCommit" => self.s.before_commit.unwrap_or((Page::History, false)),
                    "cancelSearch" => {
                        let Some(origin) = self.s.before_search.take() else {
                            return self.route("history");
                        };
                        self.s.query = origin.query;
                        self.s.log_start = origin.log_start;
                        self.s.revision = origin.revision;
                        (origin.page, origin.work_row)
                    }
                    _ => (Page::History, false),
                };
                if self.page == next {
                    if next == Page::Search
                        && let Some(query) = self.layout.get("findQuery")
                    {
                        set!(query,selectText:Option::<&objc2::runtime::AnyObject>::None)
                    }
                    return Ok(());
                }
                self.tasks.retire(Slot::Jump);
                self.s.compare_to.clear();
                self.s.browse_tree = false;
                let old = self.page;
                let from_search = old == Page::Search
                    || old == Page::Status && matches!(self.s.before_commit, Some((Page::Search, _)));
                if cmd == "search" {
                    self.s.before_search = Some(SearchOrigin {
                        page: old,
                        query: self.s.query.clone(),
                        log_start: self.s.log_start,
                        revision: self.s.revision.clone(),
                        work_row: self.s.work_row,
                    });
                } else if cmd == "status" {
                    self.s.before_commit = Some((old, self.s.work_row));
                } else if next == Page::History {
                    self.s.before_commit = None;
                    self.s.before_search = None;
                }
                self.page = next;
                self.s.work_row = work_row;
                self.s.filter.clear();
                self.reset_scroll = true;
                self.s.detail = Rc::default();
                self.s.clear_diff();
                self.tasks.retire(Slot::Log);
                self.s.focus_next_log = false;
                self.tasks.retire(Slot::Inspect);
                self.tasks.retire(Slot::Stats);
                self.tasks.retire(Slot::Diff);
                if next == Page::Status {
                    self.show_work_diff()?
                } else {
                    if cmd == "search" || cmd == "history" && from_search {
                        self.s.log_start = 0;
                        self.s.query = Query {
                            all_remotes: self.cfg.remote_branches,
                            date_order: self.cfg.sort_date,
                            ..Default::default()
                        };
                        self.s.revision.clear()
                    }
                    self.load_log(false)?;
                    // Locate the previous selection before asking the table to scroll to it.
                    if matches!(cmd, "cancelCommit" | "cancelSearch") {
                        self.s.focus_next_log = true;
                    }
                }
                true
            }
            "columnWidth" | "columnReset" | "columnSettings" => {
                let keys = super::history_header::KEYS;
                if cmd == "columnSettings" {
                    let mut panel = super::dialog::Dialog::new(self.pal);
                    panel.note("按点输入列宽，留空使用默认值。提交说明占用其余宽度。");
                    let names = ["图谱", "作者", "日期", "提交 ID"];
                    for (i, key) in keys.iter().enumerate() {
                        panel.field(
                            key,
                            names[i],
                            &self.cfg.splits.get(*key).map(ToString::to_string).unwrap_or_default(),
                        );
                    }
                    if !panel.run("历史记录列宽", "确定") {
                        return Ok(());
                    }
                    let mut splits = self.cfg.splits.clone();
                    for (i, key) in keys.iter().enumerate() {
                        let width = panel.val(key);
                        if width.is_empty() {
                            splits.remove(*key);
                            continue;
                        }
                        let n = width.parse::<u16>().map_err(|_| "请输入有效的整数列宽")?;
                        let min = [48, 72, 76, 64][i];
                        if !(min..=3000).contains(&n) {
                            return Err(format!("{}的宽度应在 {min} 到 3000 之间。", names[i]));
                        }
                        splits.insert((*key).to_string(), n.into());
                    }
                    self.cfg.splits = splits;
                } else if arg.is_empty() {
                    for k in keys {
                        self.cfg.splits.remove(k);
                    }
                } else {
                    let (i, value) = arg.split_once(':').unwrap_or((arg, ""));
                    let key = *keys.get(index(i)?).ok_or("没有找到历史列")?;
                    if cmd == "columnReset" {
                        self.cfg.splits.remove(key);
                    } else if let Ok(n) = value.parse::<f64>()
                        && n.is_finite()
                    {
                        self.cfg.splits.insert(key.into(), n);
                    }
                }
                self.save();
                true
            }
            "branchFilter" => {
                let pos = self.layout.choice("branchFilter");
                self.s.query.branch = match pos {
                    0 => String::new(),
                    1 => "HEAD".into(),
                    _ => {
                        let b = self.layout.get("branchFilter").ok_or("尚未打开历史")?;
                        let name: Str = send!(b, titleOfSelectedItem);
                        name.to_string()
                    }
                };
                self.reset_query()?;
                true
            }
            "withRemote" => {
                self.cfg.remote_branches = self.layout.checked(cmd);
                self.s.query.all_remotes = self.cfg.remote_branches;
                self.reset_query()?;
                true
            }
            "order" => {
                self.cfg.sort_date = self.layout.choice(cmd) == 0;
                self.s.query.date_order = self.cfg.sort_date;
                self.reset_query()?;
                true
            }
            "jump" | "showInLog" | "jumpTo" | "diffHead" => {
                let base = if cmd == "diffHead" { self.s.snapshot.head.clone() } else { String::new() };
                let input = if cmd == "jumpTo" || cmd == "diffHead" {
                    Some(arg.into())
                } else if cmd == "showInLog" {
                    self.s.revision.first().cloned()
                } else {
                    one("跳转到提交", "分支、标签或提交 ID", "", self.pal)
                };
                if let Some(spec) = input.filter(|x| !x.is_empty()) {
                    let repo = self.repo()?;
                    let date_order = self.cfg.sort_date;
                    self.tasks.submit(Slot::Jump, "定位提交", self.runner(), move |r| {
                        let oid = repo::resolve(r, &repo, &spec)?;
                        let idx = repo::locate(r, &repo, &oid, date_order)?;
                        Ok(super::tasks::Payload::Jump(oid, idx, base))
                    })?;
                }
                true
            }
            "more" => {
                if self.s.more {
                    self.load_log(true)?
                }
                false
            }
            "previousPage" | "latest" => {
                self.s.log_start =
                    if cmd == "latest" { 0 } else { self.s.log_start.saturating_sub(PAGE) };
                self.s.revision.clear();
                self.s.work_row = false;
                self.s.detail = Rc::default();
                self.s.clear_diff();
                self.reset_scroll = true;
                self.load_log(false)?;
                true
            }
            "findQuery" | "searchType" => {
                self.s.query.field = self.layout.choice("searchType");
                self.reset_query()?;
                true
            }
            "endFileLog" => {
                self.s.query.path = None;
                self.reset_query()?;
                true
            }
            "homeSearch" => true,
            "filter" => {
                if self.s.inspecting() {
                    let term = self.s.filter.to_lowercase();
                    let first = self
                        .s
                        .detail
                        .files
                        .iter()
                        .find(|f| f.name().to_lowercase().contains(&term))
                        .cloned();
                    self.tasks.retire(Slot::Diff);
                    self.s.clear_diff();
                    if let Some(file) = first {
                        let src = self.s.detail.source(&file);
                        self.preview(file, src)?
                    }
                } else {
                    self.show_work_diff()?
                }
                true
            }
            "statusFilter" => {
                let old = self.s.file_filter;
                self.s.file_filter = self.layout.choice("filesFilter");
                let ignored = self.s.file_filter == 4;
                if (old == 4) != ignored || (old == 6) != (self.s.file_filter == 6) {
                    self.s.clear_diff();
                    self.refresh()?
                } else {
                    self.show_work_diff()?
                }
                true
            }
            "sort" => {
                self.s.sort = self.layout.choice("filesFilter");
                true
            }
            "tree" => {
                let mode = self.layout.choice("tree");
                self.cfg.tree = mode % 2 == 1;
                if self.git() && !self.s.inspecting() {
                    self.cfg.staging_mode = mode / 2;
                }
                self.save();
                true
            }
            "toggleSidebar" => {
                if self.cfg.splits.remove("hide-sidebar").is_none() {
                    self.cfg.splits.insert("hide-sidebar".into(), 1.);
                }
                true
            }
            "navFilter" => true,
            "filterNav" => {
                if let Some(s) = one("筛选侧栏", "名称", &self.s.nav_filter, self.pal) {
                    self.s.nav_filter = s;
                }
                true
            }
            "clearNav" => {
                self.s.nav_filter.clear();
                true
            }
            "compareTo" | "viewTree" | "changesOnly" => {
                let commit =
                    self.s.selected_commit().filter(|_| self.s.inspecting()).ok_or("请选择历史提交")?;
                if cmd == "compareTo" {
                    let mut d = super::dialog::Dialog::new(self.pal);
                    d.note(&format!("目标版本    {}    {}", commit.short(), commit.description));
                    let mut labels = vec!["指定提交、分支或标签".to_string()];
                    labels.extend(
                        commit
                            .parents
                            .iter()
                            .enumerate()
                            .map(|(n, p)| format!("父提交 {}    {}", n + 1, p)),
                    );
                    d.choose(
                        "parent",
                        "比较基准",
                        &labels.iter().map(String::as_str).collect::<Vec<_>>(),
                        0,
                    );
                    d.field("base", "基准修订", if self.git() { "HEAD" } else { "." });
                    if !d.run("比较提交", "比较") {
                        return Ok(());
                    }
                    self.s.compare_to = if d.idx("parent") == 0 {
                        d.required("base")?
                    } else {
                        commit.parents[d.idx("parent") - 1].clone()
                    };
                } else {
                    self.s.compare_to.clear()
                }
                self.s.revision.truncate(1);
                self.s.browse_tree = cmd == "viewTree";
                self.s.filter.clear();
                self.s.detail = Rc::default();
                self.s.clear_diff();
                self.inspect()?;
                true
            }
            "verifyCommit" => {
                if !self.enabled("verifyCommit") {
                    return Err("请选择一条提交记录。".into());
                }
                let commit = self.s.selected_commit().ok_or("请选择一条提交记录。")?;
                if self.git() {
                    self.tasks.submit(Slot::Other, "验证提交签名", self.runner(), move |r| {
                        repo::signature_report(r, &commit.oid, false).map(super::tasks::Payload::Text)
                    })?;
                } else {
                    self.show_job(
                        "验证提交签名",
                        gitaa::vcs::hg::gpg(&self.cfg).arg("sigcheck").arg(&commit.oid),
                    )?;
                }
                false
            }
            "commitInfo" => {
                let commit = self.s.selected_commit().ok_or("请选择提交")?;
                let j = if self.git() {
                    gitaa::runner::Job::git([
                        "show",
                        "--stat",
                        "--summary",
                        "--no-ext-diff",
                        "--no-textconv",
                        "--format=fuller",
                        &commit.oid,
                        "--",
                    ])
                } else {
                    gitaa::runner::Job::hg(["log", "--stat", "-r", &commit.oid])
                };
                self.show_job("提交统计", j)?;
                false
            }
            cmd if cmd.starts_with("log.") => {
                let target = self.s.selected_commit().ok_or("请选择提交记录")?;
                if self.s.revision.len() != 1 || self.s.work_row {
                    return Err("请只选择一条提交记录".into());
                }
                self.branch_action(&cmd[4..], &target.oid)?;
                false
            }
            "log" | "compare" | "double.log" => {
                self.select_log(cmd == "double.log")?;
                false
            }
            "double.branch" => {
                let Some(idx) = self.s.snapshot.refs.iter().position(|r| {
                    matches!(r.kind, RefKind::Local | RefKind::Remote) && r.qualified() == arg
                }) else {
                    return Ok(());
                };
                let action = format!("ref:{idx}");
                if let Some(i) = self.nav.iter().position(|n| n.action == action) {
                    return self.nav_action("checkout", i);
                }
                false
            }
            "nav" | "double.nav" => {
                let t = self.layout.tables.get("nav").ok_or("未找到侧栏")?;
                let i = if cmd == "nav" { t.selected().first().copied() } else { t.clicked() };
                if let Some(index) = i
                    && let Some(n) = self.nav.get(index)
                {
                    let action = n.action.clone();
                    if action.starts_with("ref:") {
                        if cmd == "double.nav" {
                            return self.nav_action("checkout", index);
                        }
                        self.last_table = "nav".into();
                        if let Some(r) = action
                            .strip_prefix("ref:")
                            .and_then(|s| s.parse::<usize>().ok())
                            .and_then(|idx| self.s.snapshot.refs.get(idx))
                        {
                            match r.kind {
                                RefKind::Stash => return self.nav_action("history", index),
                                RefKind::Shelve => {
                                    return self.show_job(
                                        "搁置更改",
                                        gitaa::runner::Job::hg([
                                            "shelve", "--list", "--patch", "--", &r.name,
                                        ]),
                                    );
                                }
                                RefKind::Local | RefKind::Remote | RefKind::Tag | RefKind::Bookmark
                                    if !r.oid.is_empty() =>
                                {
                                    return self.route(&format!("jumpTo:{}", r.oid));
                                }
                                _ => {}
                            }
                        }
                    } else if !action.is_empty() {
                        return self.route(&action);
                    }
                }
                false
            }
            "ref" | "remoteInfo" => {
                self.nav_action("info", index(arg)?)?;
                false
            }
            cmd if cmd.starts_with("nav.") => {
                let t = self.layout.tables.get("nav").ok_or("未找到侧栏")?;
                let n = t
                    .selected()
                    .first()
                    .copied()
                    .or_else(|| t.clicked())
                    .ok_or("请选择一个分支或标签")?;
                self.nav_action(&cmd[4..], n)?;
                false
            }
            "revisionFiles" | "staged" | "pending" | "combined" => {
                self.select_file(cmd)?;
                false
            }
            "stageDrop" => {
                let mut fields = arg.split(':');
                let key = fields.next().unwrap_or("");
                let table = self.layout.tables.get(key).ok_or("文件列表已更新，请重试。")?;
                if !matches!(key, "staged" | "pending")
                    || fields.next() != Some(&format!("{:p}", &*table.view))
                {
                    return Err("文件列表已更新，请重试。".into());
                }
                let ids =
                    fields.next().unwrap_or("").split(',').map(index).collect::<Result<Vec<_>>>()?;
                table.select(&ids, false);
                return self.stage(key == "pending", false);
            }
            "mouse.combined" | "double.combined" => {
                if self.s.file.as_ref().is_some_and(File::whole)
                    || cmd == "double.combined" && self.cfg.file_double_click == "open"
                {
                    return self.route("openFile");
                }
                return self.route(if self.s.source == Source::Index { "unstage" } else { "stage" });
            }
            "mouse.staged" | "mouse.pending" | "double.staged" | "double.pending" => {
                if self.s.file.as_ref().is_some_and(File::whole)
                    || cmd.starts_with("double.") && self.cfg.file_double_click == "open"
                {
                    return self.route("openFile");
                }
                return self.route(if cmd.ends_with("pending") { "stage" } else { "unstage" });
            }
            "double.revisionFiles" => return self.route("openVersion"),
            "diff" => {
                self.last_table = cmd.into();
                false
            }
            "bookmarks" => {
                self.last_table = cmd.into();
                if self.page == Page::Local {
                    self.selected_bookmark = self
                        .layout
                        .selected("bookmarks")
                        .first()
                        .and_then(|&n| self.bookmark_ids.get(n))
                        .and_then(|&idx| self.cfg.bookmarks.get(idx))
                        .map(|b| b.root.clone());
                    self.update_bookmark_actions();
                }
                false
            }
            "double.bookmarks" => return self.route("bookmarkOpen"),
            "mouse.diff" => {
                if !arg.is_empty() && self.layout.selected("diff") != [index(arg)?] {
                    return Ok(());
                }
                let selected = self.diff_selection();
                if self.can_patch()
                    && selected.len() == 1
                    && selected.iter().any(|i| {
                        self.s
                            .patch
                            .lines
                            .get(*i)
                            .is_some_and(|l| l.kind == gitaa::vcs::patch::LineKind::Hunk)
                    })
                {
                    return self.route("applyHunk");
                }
                false
            }
            "double.diff" => false,
            "kind" => {
                self.form.verification = None;
                true
            }
            "" | "formName" | "commitPush" | "openCreated" => false,
            _ => return self.more_commands(cmd, arg),
        };
        self.needs_redraw |= redraw;
        Ok(())
    }
    pub fn popup(&self, key: &str, entries: &[(&str, &str)]) {
        if let Some(b) = self.layout.get(key) {
            menu::popup(&menu::context(entries), b)
        }
    }
    pub fn reset_query(&mut self) -> Result<()> {
        self.s.compare_to.clear();
        self.s.browse_tree = false;
        self.tasks.retire(Slot::Jump);
        self.s.log_start = 0;
        self.s.focus_next_log = false;
        self.s.revision.clear();
        self.s.work_row = false;
        self.s.detail = Rc::default();
        self.s.clear_diff();
        self.s.rows = Rc::default();
        self.reset_scroll = true;
        self.load_log(false)
    }
    fn select_log(&mut self, double: bool) -> Result<()> {
        self.last_table = "log".into();
        let indices = self.layout.selected("log");
        let skip = usize::from(self.s.show_work());
        self.tasks.retire(Slot::Jump);
        if indices.contains(&(self.s.rows.len() + skip)) {
            return self.load_log(true);
        }
        self.s.compare_to.clear();
        if indices.len() != 1 {
            self.s.browse_tree = false;
        }
        self.s.detail = Rc::default();
        self.selection_dirty = true;
        self.s.work_row = skip == 1 && indices == [0];
        self.s.revision = indices
            .iter()
            .filter_map(|i| i.checked_sub(skip))
            .filter_map(|i| self.s.rows.get(i))
            .map(|x| x.commit.oid.clone())
            .collect();
        self.s.clear_diff();
        self.inspect()?;
        if double {
            if self.s.work_row {
                return self.route("status");
            }
            let oid = self.s.revision.first().cloned().ok_or("请选择要检出的提交")?;
            return self.branch_action("checkout", &oid);
        }
        Ok(())
    }
    fn select_file(&mut self, key: &str) -> Result<()> {
        self.last_table = key.into();
        let entries = self.chosen_files(key, false);
        let Some(f) = entries.first() else {
            self.tasks.retire(Slot::Diff);
            self.s.clear_diff();
            self.needs_redraw = true;
            return Ok(());
        };
        let src = match key {
            "combined" if f.staged() => Source::Index,
            "staged" if self.git() => Source::Index,
            "revisionFiles" => self.s.detail.source(f),
            _ => Source::Work,
        };
        self.s.selected_paths = entries.iter().map(|f| f.path.clone()).collect();
        for other in ["staged", "pending"] {
            if key != other
                && let Some(t) = self.layout.tables.get(other)
            {
                t.select(&[], false)
            }
        }
        self.preview(f.clone(), src)
    }
    pub fn chosen_files(&self, key: &str, all: bool) -> Vec<File> {
        let target = if self.file_sets.contains_key("combined") && matches!(key, "staged" | "pending") {
            Some(key == "staged")
        } else {
            None
        };
        let key = if target.is_some() { "combined" } else { key };
        let Some(list) = self.file_sets.get(key) else { return vec![] };
        let appropriate = |f: &File| f.index != '/' && target.is_none_or(|staged| staged == f.staged());
        if all {
            return list.iter().filter(|f| appropriate(f)).cloned().collect();
        }
        let Some(t) = self.layout.tables.get(key) else { return vec![] };
        let sel = t.selected();
        let mut exact = std::collections::HashSet::new();
        let mut directories = std::collections::HashSet::new();
        for i in sel {
            if let Some(entry) = list.get(i) {
                if entry.index == '/' {
                    directories.insert(entry.path.as_path());
                } else {
                    exact.insert(i);
                }
            }
        }
        list.iter()
            .enumerate()
            .filter(|(i, f)| {
                appropriate(f)
                    && (exact.contains(i)
                        || !directories.is_empty()
                            && f.path.ancestors().any(|p| directories.contains(p)))
            })
            .map(|(_, f)| f.clone())
            .collect()
    }
    pub fn diff_selection(&self) -> std::collections::BTreeSet<usize> {
        if !self.layout.rendered_diff.as_ref().is_some_and(|p| Rc::ptr_eq(p, &self.s.patch)) {
            return Default::default();
        }
        self.layout
            .selected("diff")
            .into_iter()
            .filter_map(|row| self.layout.diff_rows.get(row))
            .flat_map(|row| row.indices())
            .collect()
    }
}

impl App {
    fn nav_action(&mut self, cmd: &str, i: usize) -> Result<()> {
        use gitaa::runner::Job;
        let Some(nav) = self.nav.get(i) else { return Ok(()) };
        let Some((kind, n)) = nav.action.split_once(':') else { return Ok(()) };
        let idx = index(n)?;
        if kind == "remoteInfo" {
            if let Some((name, url)) = self.s.snapshot.remotes.get(idx).cloned() {
                if matches!(cmd, "fetch" | "pull" | "push" | "remotes") {
                    return self.sync_for(cmd, Some(&name), None);
                }
                info(&name, &url)
            }
            return Ok(());
        }
        let rf = self.s.snapshot.refs.get(idx).ok_or("未找到引用")?.clone();
        let name = rf.name.as_str();
        let git = self.git();
        if rf.kind == RefKind::Stash && matches!(cmd, "apply" | "pop" | "delete") {
            let verb = match cmd {
                "pop" => {
                    if !confirm(
                        "弹出贮藏？",
                        &format!("在当前工作区应用 {name}，成功后删除这条贮藏。\n{}", rf.title),
                        "弹出",
                    ) {
                        return Ok(());
                    }
                    "pop"
                }
                "delete" => {
                    if !confirm(
                        "删除贮藏？",
                        &format!("删除 {name} 可能导致尚未保存的内容丢失。\n{}", rf.title),
                        "删除",
                    ) {
                        return Ok(());
                    }
                    "drop"
                }
                _ => "apply",
            };
            let repo = self.repo()?;
            return self.tasks.submit(Slot::Write, "处理贮藏", self.runner(), move |r| {
                let result = repo::checked_stash(r, &repo, &rf.name, &rf.oid, verb)?;
                Ok(super::tasks::Payload::Written(format!("$ git stash {verb} {}\n{result}", rf.name)))
            });
        }
        match cmd {
            "compare" if git && !rf.oid.is_empty() => self.route(&format!("diffHead:{}", rf.oid)),
            "pr" if git && rf.kind == RefKind::Local => self.services_for("pr", Some(name)),
            "pull" if git => {
                let reference = if rf.kind == RefKind::Remote { name } else { &rf.upstream };
                let Some((remote, branch)) = self.s.snapshot.remote_ref(reference) else {
                    return Err("未找到跟踪的远程分支。".into());
                };
                let (remote, branch) = (remote.to_owned(), branch.to_owned());
                self.sync_for("pull", Some(&remote), Some(&branch))
            }
            "copy" => {
                clip(name);
                Ok(())
            }
            "verifyTag" if git && rf.kind == RefKind::Tag => {
                let object = rf.tag_object.ok_or("轻量标签不含独立签名。")?;
                self.tasks.submit(Slot::Other, "验证标签签名", self.runner(), move |r| {
                    repo::signature_report(r, &object, true).map(super::tasks::Payload::Text)
                })
            }
            "info" if git && rf.kind == RefKind::Tag => {
                self.tasks.submit(Slot::Other, "标签详情", self.runner(), move |r| {
                    repo::tag_report(r, &rf).map(super::tasks::Payload::Text)
                })
            }
            "info" => {
                info(name, &format!("{}\n{}\n{}", rf.oid, rf.title, rf.upstream));
                Ok(())
            }
            "history" => {
                self.page = Page::History;
                let duplicate = self.s.snapshot.refs.iter().filter(|r| r.name == rf.name).count() > 1;
                let branch = if git && rf.kind == RefKind::Stash {
                    rf.oid
                } else if git && duplicate {
                    rf.qualified()
                } else {
                    rf.name
                };
                self.s.query = Query {
                    branch,
                    date_order: self.cfg.sort_date,
                    all_remotes: self.cfg.remote_branches,
                    ..Default::default()
                };
                self.needs_redraw = true;
                self.reset_query()
            }
            "checkout" => {
                if self.repo()?.bare {
                    return Err("裸仓库没有工作区，无法检出。".into());
                }
                if git && rf.kind == RefKind::Local && name == self.s.snapshot.branch {
                    return Ok(());
                }
                if rf.kind == RefKind::Module {
                    return self.open(&self.root().join(name));
                }
                if matches!(rf.kind, RefKind::Stash | RefKind::Shelve) {
                    return self.nav_action("apply", i);
                }
                let j = if !git {
                    Job::hg(["update", "-r", name])
                } else {
                    match rf.kind {
                        RefKind::Local => Job::git(["switch", "--", name]),
                        RefKind::Remote => return self.checkout_git(&rf.qualified(), name),
                        RefKind::Tag => Job::git(["switch", "--detach", "--", &rf.oid]),
                        _ => return Err("该条目不能检出".into()),
                    }
                };
                if alert(
                    &format!("检出「{name}」？"),
                    &format!(
                        "当前分支为「{}」。切换时会保留可合并的工作区更改。",
                        self.s.snapshot.branch
                    ),
                    &["检出", "取消"],
                    false,
                    None,
                ) == 0
                {
                    self.write("检出", vec![j])?
                }
                Ok(())
            }
            "branch" | "merge" | "rebase" => {
                let spec = if !git || matches!(rf.kind, RefKind::Local | RefKind::Remote) {
                    name
                } else {
                    &rf.oid
                };
                self.more_commands(cmd, spec)
            }
            "publish" | "removeRemoteTag" if git => self.publish_ref(&rf, cmd == "removeRemoteTag"),
            "rename" if rf.kind == RefKind::Local && git => {
                if let Some(new) =
                    one("重命名分支", "分支名称", name, self.pal).filter(|s| !s.is_empty())
                {
                    self.write("重命名分支", vec![Job::git(["branch", "-m", "--", name, &new])])?;
                }
                Ok(())
            }
            "track" if rf.kind == RefKind::Local && git => {
                let mut d = super::dialog::Dialog::new(self.pal);
                let mut choices = vec!["不跟踪远程分支"];
                choices.extend(
                    self.s
                        .snapshot
                        .refs
                        .iter()
                        .filter(|x| x.kind == RefKind::Remote)
                        .map(|x| x.name.as_str()),
                );
                if !rf.upstream.is_empty() && !choices.contains(&rf.upstream.as_str()) {
                    choices.push(&rf.upstream)
                }
                let index = choices.iter().position(|s| *s == rf.upstream).unwrap_or(0);
                d.note(&format!("本地分支    {name}"));
                d.choose("upstream", "跟踪远程分支", &choices, index);
                if !d.run("设置跟踪分支", "确定") || index == d.idx("upstream") {
                    return Ok(());
                }
                let option = if d.idx("upstream") == 0 {
                    "--unset-upstream".into()
                } else {
                    format!("--set-upstream-to=refs/remotes/{}", d.choice("upstream")?)
                };
                self.write("设置跟踪分支", vec![Job::git(["branch", &option, "--", name])])
            }
            "apply" | "pop" => {
                let j = match rf.kind {
                    RefKind::Shelve => {
                        let j = Job::hg(["unshelve", "--name", name]);
                        if cmd == "apply" { j.arg("--keep") } else { j }
                    }
                    _ => return Err("请先选择一个贮藏条目".into()),
                };
                if cmd == "pop"
                    && !confirm(
                        "弹出贮藏？",
                        &format!("在当前工作区应用 {name} 并在成功后移除贮藏。"),
                        "弹出",
                    )
                {
                    return Ok(());
                }
                self.write("应用贮藏", vec![j])
            }
            "delete" => {
                let j = match rf.kind {
                    RefKind::Shelve => Job::hg(["shelve", "--delete", name]),
                    RefKind::Tag if git => Job::git(["tag", "-d", "--", name]),
                    RefKind::Tag => Job::hg(["tag", "--remove", "--", name]),
                    RefKind::Bookmark => Job::hg(["bookmark", "--delete", "--", name]),
                    RefKind::Remote => self.remote_delete_job(&rf)?,
                    RefKind::Local if git => {
                        let c = alert(
                            "删除分支",
                            &format!("分支 {name}\n强制删除会使未合并的提交失去分支引用。"),
                            &["删除已合并分支", "强制删除…", "取消"],
                            false,
                            None,
                        );
                        if c > 1 || c == 1 && !confirm("强制删除分支？", name, "强制删除") {
                            return Ok(());
                        }
                        return self.write(
                            "删除分支",
                            vec![Job::git(["branch", if c == 0 { "-d" } else { "-D" }, "--", name])],
                        );
                    }
                    _ => return Err("此类型不支持直接删除，请使用对应的管理入口。".into()),
                };
                let note = if rf.kind == RefKind::Remote {
                    "远程服务器上的分支也将被删除。"
                } else {
                    "此操作无法直接撤销。"
                };
                if confirm("确认删除？", &format!("{name}\n{note}"), "删除") {
                    self.write("删除引用", vec![j])?
                }
                Ok(())
            }
            _ => Err("请先选择合适的分支或贮藏。".into()),
        }
    }
    pub fn load_hosted(&mut self) -> Result<()> {
        self.tasks.retire(Slot::Host);
        self.hosted.clear();
        let Some(acct) = self.cfg.accounts.get(self.account).cloned() else { return Ok(()) };
        let scope = self.browse_scope(&acct);
        if scope.is_empty() && super::hosting::requires_scope(&acct) {
            return self.load_scopes();
        }
        self.tasks.submit(Slot::Host, "浏览远程仓库", self.runner(), move |r| {
            super::hosting::list(r, &acct, &scope).map(super::tasks::Payload::Hosted)
        })
    }
    pub fn more_commands(&mut self, cmd: &str, arg: &str) -> Result<()> {
        match cmd {
            "url" | "pickSource" | "pickDir" | "cloneSource" | "formDir" | "dstGroup"
            | "submitForm" | "cloneOptions" | "checkSource" | "newGroup" | "groupEdit" | "group"
            | "bookmarkUp" | "bookmarkDown" | "bookmarkSort" | "account" | "bookmarkOpen"
            | "bookmarkInfo" | "bookmarkWeb" | "bookmarkCopy" | "bookmarkRemove" | "bookmarkEdit"
            | "bookmarkFinder" | "bookmarkTerminal" | "copyUrl" => self.browser_action(cmd, arg),
            "browseScope" => self.load_scopes(),
            "help" => {
                self.display("Gitaa 使用帮助", include_str!("../../resources/Help.txt"));
                Ok(())
            }
            "gitDocs" => {
                open_url("https://git-scm.com/docs");
                Ok(())
            }
            "checkUpdate" => self.check_for_updates(true),
            "showUpdate" => {
                if let Some(release) = self.available_update.clone() {
                    self.show_update_dialog(&release)
                } else {
                    self.check_for_updates(true)
                }
            }
            "about" => {
                info(
                    &format!("Gitaa {}", gitaa::update::CURRENT_VERSION),
                    "原生 macOS 版本控制客户端\nApple Silicon · Rust + AppKit",
                );
                Ok(())
            }
            _ => self.operation(cmd, arg),
        }
    }
}
