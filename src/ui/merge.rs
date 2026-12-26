//! Native commit selector in merge and checkout dialogs. Its Git reads are independent
//! of the enclosing workspace, which is suspended during the modal run loop.
use super::{
    app::{App, LogRow, PAGE},
    art::*,
    dialog::Dialog,
    files::file_badge,
    native::*,
    table::Table,
    tasks::{Payload, Slot, Tasks},
    workspace::draw_log_row,
};
use gitaa::{
    Result,
    runner::{Job, Runner},
    vcs::{
        commands::operand,
        graph::Graph,
        patch::{LineKind, Patch},
        repo::{self, Commit, Detail, Query, RefKind, Repository},
    },
};
use std::{cell::RefCell, rc::Rc};

struct Picker {
    runner: Runner,
    repo: Repository,
    tasks: Tasks,
    p: Palette,
    head: String,
    log: Table,
    files: Table,
    lines: Table,
    summary: Obj,
    path: Obj,
    status: Obj,
    branch: Obj,
    remote: Obj,
    order: Obj,
    custom: Obj,
    prev: Obj,
    next: Obj,
    query: Query,
    offset: usize,
    rows: Rc<Vec<LogRow>>,
    detail: Rc<Detail>,
    visible: Vec<usize>,
    filter: Obj,
    sort: Obj,
    pending: String,
    requested: String,
    show_tags: bool,
    checkout: bool,
}
impl Picker {
    fn reader(&self) -> Runner {
        Runner { cancel: Default::default(), ..self.runner.clone() }
    }
    fn load(&mut self, start: usize) -> Result<()> {
        self.tasks.leave();
        self.offset = start;
        self.requested = self.custom.value();
        self.status.set_value("正在读取提交…");
        self.prev.enable(false);
        self.next.enable(false);
        let repo = self.repo.clone();
        let q = self.query.clone();
        self.tasks.submit(Slot::Log, "加载历史", self.reader(), move |r| {
            Ok(Payload::Log(0, start, repo::history(r, &repo, &q, start, PAGE + 1)?))
        })
    }
    fn update_log(&mut self, mut commits: Vec<Commit>) -> Result<()> {
        self.prev.enable(self.offset > 0);
        self.next.enable(commits.len() > PAGE);
        commits.truncate(PAGE);
        let mut graph = Graph::default();
        self.rows = Rc::new(
            commits
                .into_iter()
                .map(|commit| {
                    let drawing = graph.push(&commit.oid, &commit.parents);
                    LogRow { commit, graph: drawing }
                })
                .collect(),
        );
        let p = self.p;
        let list = self.rows.clone();
        let names = list.clone();
        let head = self.head.clone();
        let tags = self.show_tags;
        let columns = super::history_header::Columns::new(
            list.iter().map(|r| r.graph.width).max().unwrap_or(1),
            Some(if self.checkout { 81. } else { 72. }),
        );
        self.log.load(
            list.len(),
            None,
            move |i| format!("{} {}", names[i].commit.short(), names[i].commit.description),
            move |i, r, on| {
                if on {
                    fill(r, p.select)
                }
                draw_log_row(&list[i], r, on, p, columns, (&head, ""), tags);
            },
        );
        let id =
            if self.pending.is_empty() { String::new() } else { std::mem::take(&mut self.pending) };
        if !id.is_empty()
            && repo::valid_oid(&id)
            && self.query.branch != id
            && !self.rows.iter().any(|r| r.commit.oid == id)
        {
            // A context-menu target can be outside the first page, hidden by
            // the remote filter or reachable only from an unreferenced parent.
            self.query.branch = id.clone();
            self.pending = id;
            return self.load(0);
        }
        if let Some(i) = self
            .rows
            .iter()
            .position(|r| r.commit.oid == id)
            .or_else(|| (!self.rows.is_empty()).then_some(0))
        {
            self.log.select(&[i], true);
            let set_target =
                id.is_empty() && self.requested == self.custom.value() && self.query.branch.is_empty();
            self.inspect(i, set_target)
        } else {
            self.status.set_value("没有可选的提交");
            self.detail = Rc::default();
            self.update_files()
        }
    }
    fn inspect(&mut self, i: usize, update: bool) -> Result<()> {
        let Some(row) = self.rows.get(i) else { return Ok(()) };
        let commit = row.commit.clone();
        if update {
            self.custom.set_value(&commit.oid)
        }
        self.tasks.retire(Slot::Diff);
        self.status.set_value("正在读取提交…");
        self.detail = Rc::default();
        self.update_files()?;
        let repo = self.repo.clone();
        self.tasks.submit(Slot::Inspect, "读取提交", self.reader(), move |r| {
            Ok(Payload::Detail(repo::detail(r, &repo, &commit, None)?))
        })
    }
    fn update_files(&mut self) -> Result<()> {
        self.tasks.retire(Slot::Diff);
        set!(self.summary,setString:&*ns(&self.detail.description));
        set!(self.summary,scrollRangeToVisible:objc2_foundation::NSRange::new(0,0));
        let term = self.filter.value().to_lowercase();
        let files = &self.detail.files;
        self.visible = (0..files.len())
            .filter(|&i| term.is_empty() || files[i].name().to_lowercase().contains(&term))
            .collect();
        if self.sort.picked() == 0 {
            self.visible.sort_by_key(|&i| &files[i].path)
        } else {
            self.visible.sort_by_key(|&i| files[i].index)
        }
        let entries = Rc::new(
            self.visible.iter().map(|&i| (files[i].index, files[i].name())).collect::<Vec<_>>(),
        );
        let labels = entries.clone();
        let p = self.p;
        let subtle = self.checkout && !p.dark;
        self.files.load(
            entries.len(),
            None,
            move |i| labels[i].1.clone(),
            move |i, r, on| {
                if on {
                    fill(r, if subtle { 0xbfcddb } else { p.select })
                }
                file_badge(6., (r.size.height - 14.) / 2., entries[i].0);
                print(
                    rect(26., 0., r.size.width - 30., r.size.height),
                    &entries[i].1,
                    &font(11.5, false),
                    if on && !subtle { p.selected_text } else { p.fg },
                    0,
                );
            },
        );
        self.lines.load(0, None, |_| String::new(), |_, _, _| {});
        self.path.set_value("");
        if self.visible.is_empty() {
            if !self.detail.oid.is_empty() {
                self.status.set_value("没有匹配的变更文件")
            }
            return Ok(());
        }
        self.files.select(&[0], true);
        self.preview(0)
    }
    fn preview(&mut self, row: usize) -> Result<()> {
        let Some(&idx) = self.visible.get(row) else { return Ok(()) };
        let file = self.detail.files[idx].clone();
        let src = self.detail.source(&file);
        let repo = self.repo.clone();
        self.path.set_value(&file.name());
        self.status.set_value("正在读取差异…");
        self.lines.load(0, None, |_| String::new(), |_, _, _| {});
        self.tasks.submit(Slot::Diff, "查看差异", self.reader(), move |r| {
            let patch = repo::diff(r, &repo, &file, &src)?;
            Ok(Payload::Diff(file, src, patch, None))
        })
    }
    fn show_lines(&self, patch: Patch) {
        let p = self.p;
        let indices = Rc::new(
            patch
                .lines
                .iter()
                .enumerate()
                .filter(|(_, row)| row.kind != LineKind::Meta)
                .map(|(i, _)| i)
                .collect::<Vec<_>>(),
        );
        let widest =
            indices.iter().map(|&i| patch.lines[i].range.len().min(16384)).max().unwrap_or_default();
        self.lines.width((widest as f64 * 6.5 + 72.).max(430.));
        let data = Rc::new(patch);
        let descriptions = data.clone();
        let order = indices.clone();
        let status = if data.binary {
            "二进制文件".into()
        } else if data.truncated {
            "差异预览已截断".into()
        } else {
            format!("{} 个变更文件    ·    第 {} 页", self.detail.files.len(), self.offset / PAGE + 1)
        };
        self.status.set_value(&status);
        self.lines.load(
            indices.len(),
            None,
            move |i| descriptions.text(order[i]),
            move |i, r, on| {
                let idx = indices[i];
                let row = &data.lines[idx];
                let h = r.size.height;
                let fg = if on { p.selected_text } else { p.fg };
                let bg = match row.kind {
                    LineKind::Added => p.added,
                    LineKind::Deleted => p.removed,
                    LineKind::Hunk => p.bar,
                    _ => p.code,
                };
                fill(r, if on { p.select } else { bg });
                fill(rect(60., 0., 1., h), p.line);
                for (n, num) in [row.old, row.new].into_iter().enumerate() {
                    if let Some(v) = num {
                        print(
                            rect(30. * n as f64, 0., 29., h),
                            &v.to_string(),
                            &mono(9.5),
                            if on { fg } else { p.muted },
                            1,
                        )
                    }
                }
                print(
                    rect(64., 0., r.size.width - 65., h),
                    &data.text(idx).replace('\t', "    "),
                    &mono(10.5),
                    fg,
                    0,
                );
            },
        );
    }
    fn event(&mut self, key: &str) -> Result<()> {
        match key {
            "tick" => {
                while let Some((_, result)) = self.tasks.take() {
                    match result? {
                        Payload::Log(_, _, rows) => self.update_log(rows)?,
                        Payload::Detail(d) => {
                            self.detail = Rc::new(d);
                            self.update_files()?
                        }
                        Payload::Diff(_, _, patch, _) => self.show_lines(patch),
                        Payload::Jump(id, _, _) => {
                            self.query.branch = id.clone();
                            self.pending = id;
                            set!(self.branch,selectItemAtIndex:0isize);
                            self.load(0)?
                        }
                        _ => {}
                    }
                }
            }
            "pickLog" => {
                if let Some(&row) = self.log.selected().first() {
                    self.inspect(row, true)?
                }
            }
            "pickFile" => {
                if let Some(&row) = self.files.selected().first() {
                    self.preview(row)?
                }
            }
            "pickFilter" | "pickSort" => self.update_files()?,
            "pickPrev" => self.load(self.offset.saturating_sub(PAGE))?,
            "pickNext" => self.load(self.offset + PAGE)?,
            "pickBranch" | "pickRemote" | "pickOrder" => {
                let name: Option<Str> = send!(self.branch, titleOfSelectedItem);
                let name = if self.branch.picked() == 0 {
                    String::new()
                } else {
                    name.map(|s| s.to_string()).unwrap_or_default()
                };
                if !name.is_empty() {
                    self.custom.set_value(&name);
                }
                self.query = Query {
                    branch: name,
                    all_remotes: self.remote.on(),
                    date_order: self.order.picked() == 0,
                    ..Default::default()
                };
                self.load(0)?
            }
            "pickJump" => {
                let dest = operand(&self.custom.value())?.to_string();
                self.tasks.leave();
                self.status.set_value("正在定位…");
                let repo = self.repo.clone();
                self.tasks.submit(Slot::Jump, "定位提交", self.reader(), move |r| {
                    Ok(Payload::Jump(repo::resolve(r, &repo, &dest)?, None, String::new()))
                })?
            }
            _ => {}
        }
        Ok(())
    }
}

impl App {
    pub(super) fn merge_picker(&mut self, arg: &str, target: &str) -> Result<()> {
        let mut p = self.pal;
        if !p.dark {
            p.bar = 0xf0f0f0;
        }
        let snapshot = &self.s.snapshot;
        let mut d = Dialog::wide(p, 874.);
        d.position_actions(rect(736., 506., 63., 22.), rect(803., 506., 63., 22.));
        let panel = d.container();
        let bar = child(&panel, rect(8., 8., 858., 18.), if p.dark { p.line } else { 0xd4d4d4 }, 0);
        let heading = text(&bar, bar.bounds(), "选择要合并到当前分支的提交", 11.5, p.fg, true);
        set!(heading,setAlignment:1isize);
        let root = child(&panel, rect(0., 23., 874., 480.), p.bar, 0);
        let branches = snapshot
            .refs
            .iter()
            .filter(|r| matches!(r.kind, RefKind::Local | RefKind::Remote))
            .collect::<Vec<_>>();
        let origin = if !arg.is_empty() {
            target
        } else {
            branches
                .iter()
                .find(|r| r.name != snapshot.branch && r.oid != snapshot.head)
                .map_or(target, |r| r.name.as_str())
        };
        let initial = branches.iter().find(|rf| rf.name == origin || rf.qualified() == origin);
        let mut names = vec!["所有分支"];
        let mut duplicates = std::collections::HashMap::new();
        for rf in &snapshot.refs {
            *duplicates.entry(&rf.name).or_insert(0usize) += 1;
        }
        let choices = branches
            .iter()
            .map(|r| {
                if duplicates[&r.name] > 1 || r.name == "所有分支" {
                    r.qualified()
                } else {
                    r.name.clone()
                }
            })
            .collect::<Vec<_>>();
        names.extend(choices.iter().map(String::as_str));
        let branch = popup(&root, rect(9., 6., 102., 24.), &names, 0, "dialog.pickBranch");
        set!(branch,setAccessibilityLabel:&*ns("分支筛选"));
        let remote = check(
            &root,
            rect(117., 6., 133., 23.),
            "显示远程分支",
            self.cfg.remote_branches,
            "dialog.pickRemote",
        );
        let order = popup(
            &root,
            rect(254., 6., 94., 24.),
            &["日期顺序", "拓扑顺序"],
            usize::from(!self.cfg.sort_date),
            "dialog.pickOrder",
        );
        set!(order,setAccessibilityLabel:&*ns("提交排序"));
        let prev = button(&root, rect(356., 6., 49., 24.), "上页", "dialog.pickPrev");
        let next = button(&root, rect(409., 6., 49., 24.), "下页", "dialog.pickNext");
        text(&root, rect(487., 10., 69., 20.), "合并来源", 12., p.fg, false);
        let custom = input(
            &root,
            rect(553., 6., 243., 24.),
            origin,
            "提交 ID、分支或标签",
            "dialog.pickJump",
            false,
        );
        button(&root, rect(800., 6., 65., 24.), "跳转", "dialog.pickJump");
        let top = child(&root, rect(8., 32., 858., 164.), p.paper, 0);
        for (x, width, name) in [
            (0., 72., "图谱"),
            (72., 482., "提交说明"),
            (554., 115., "日期"),
            (669., 110., "作者"),
            (779., 62., "提交"),
        ] {
            let v = text(&top, rect(x, 2., width, 18.), name, 11.5, p.muted, false);
            set!(v,setAlignment:1isize);
            line(&top, x, 0., 1., 17., p.line, 0);
        }
        line(&top, 0., 17., 858., 1., p.line, 0);
        let log =
            Table::new(&top, rect(0., 18., 858., 146.), "dialog.pickLog", 18., p.paper, false, false);
        set!(log.scroll,setScrollerStyle:0isize);
        set!(log.scroll,setHasHorizontalScroller:false);
        set!(log.scroll,setAutohidesScrollers:false);
        set!(log.view,setAccessibilityLabel:&*ns("要合并的提交"));
        let sort = popup(
            &root,
            rect(9., 197., 134., 23.),
            &["按路径排序", "按文件状态排序"],
            0,
            "dialog.pickSort",
        );
        set!(sort,setAccessibilityLabel:&*ns("文件排序"));
        let filter =
            input(&root, rect(691., 197., 173., 23.), "", "搜索变更文件", "dialog.pickFilter", true);
        let path = text(&root, rect(424., 200., 250., 20.), "", 12., p.fg, true);
        let (_, summary) = editor(&root, rect(8., 222., 412., 80.), "", false, false, p.fg, p.paper);
        set!(summary,setTextContainerInset:size(2.,1.));
        set!(summary,setFont:&*font(11.,false));
        set!(summary,setAccessibilityLabel:&*ns("提交详情"));
        let files =
            Table::new(&root, rect(8., 303., 412., 82.), "dialog.pickFile", 20., p.paper, false, false);
        let lines = Table::new(
            &root,
            rect(421., 222., 445., 163.),
            "dialog.pickDiff",
            14.,
            p.paper,
            false,
            true,
        );
        set!(files.view,setAccessibilityLabel:&*ns("此提交更改的文件"));
        set!(lines.view,setAccessibilityLabel:&*ns("所选文件的差异"));
        line(&root, 8., 302., 412., 1., p.line, 0);
        line(&root, 420., 222., 1., 163., p.line, 0);
        for x in [9., 864.] {
            line(&root, x, 397., 1., 82., p.line, 0)
        }
        line(&root, 9., 478., 856., 1., p.line, 0);
        line(&root, 9., 397., 5., 1., p.line, 0);
        line(&root, 199., 397., 276., 1., p.line, 0);
        let status = text(&root, rect(492., 390., 367., 21.), "", 11.5, p.muted, false);
        let title = text(
            &root,
            rect(14., 390., 183., 21.),
            &format!("合并到当前分支  {}", snapshot.branch),
            12.,
            p.fg,
            true,
        );
        title.tip(&snapshot.branch);
        let mode = popup(
            &root,
            rect(16., 411., 160., 24.),
            &["默认合并", "总是创建合并提交", "仅快进", "压缩合并"],
            0,
            "",
        );
        set!(mode,setAccessibilityLabel:&*ns("合并策略"));
        let no = check(&root, rect(185., 411., 157., 24.), "合并后暂不提交", false, "");
        let log_messages =
            check(&root, rect(344., 411., 246., 24.), "在合并说明中包含提交摘要", false, "");
        let rebase = check(
            &root,
            rect(596., 411., 264., 24.),
            "改用变基（重写当前提交）",
            false,
            "dialog.asRebase",
        );
        let message = input(&root, rect(16., 440., 473., 24.), "", "合并提交说明（可选）", "", false);
        let rename =
            check(&root, rect(501., 440., 179., 24.), "检测重命名，相似度", false, "dialog.similarity");
        let percent = input(&root, rect(682., 440., 61., 24.), "90", "相似度百分比", "", false);
        percent.enable(false);
        text(&root, rect(748., 444., 42., 20.), "%", 12., p.fg, false);
        for (id, field) in [
            ("target", &branch),
            ("custom", &custom),
            ("remote", &remote),
            ("order", &order),
            ("logTable", &log.view),
            ("files", &files.view),
            ("filter", &filter),
            ("path", &path),
            ("state", &status),
            ("mode", &mode),
            ("noCommit", &no),
            ("logMessages", &log_messages),
            ("rebase", &rebase),
            ("message", &message),
            ("rename", &rename),
            ("percent", &percent),
        ] {
            d.at(id.into(), field.clone())
        }
        let pending = initial.map(|r| r.oid.clone()).unwrap_or_else(|| {
            if origin == "HEAD" { snapshot.head.clone() } else { origin.to_owned() }
        });
        let mut picker = Picker {
            runner: self.runner(),
            repo: self.repo()?,
            tasks: Tasks::default(),
            p,
            head: snapshot.head.clone(),
            log,
            files,
            lines,
            summary,
            path,
            status,
            branch,
            remote,
            order,
            custom,
            prev,
            next,
            query: Query {
                all_remotes: self.cfg.remote_branches,
                date_order: self.cfg.sort_date,
                ..Default::default()
            },
            offset: 0,
            requested: String::new(),
            rows: Rc::default(),
            detail: Rc::default(),
            visible: vec![],
            filter,
            sort,
            pending,
            checkout: false,
            show_tags: self.cfg.show_tag_labels,
        };
        if !arg.is_empty() && repo::valid_oid(arg) && self.s.log_start > 0 {
            picker.event("pickJump")?
        } else {
            picker.load(0)?
        }
        let picker = RefCell::new(picker);
        d.tick_during_modal();
        d.on_change(move |event| {
            if event == "asRebase" {
                for input in [&mode, &no, &log_messages, &message] {
                    input.enable(!rebase.on())
                }
                Dialog::accept_title(&panel, if rebase.on() { "变基" } else { "合并" });
            } else if event == "similarity" {
                percent.enable(rename.on())
            } else if let Ok(mut browser) = picker.try_borrow_mut()
                && let Err(e) = browser.event(event)
            {
                browser.status.set_value(&e);
                browser.status.tip(&e);
            }
        });
        d.cursor(487.);
        if !d.run("合并 · 选择要合并到当前分支的提交", "合并") {
            return Ok(());
        }
        let dest = d.required("custom")?;
        operand(&dest)?;
        let mut job = if d.on("rebase") {
            let text = format!("即将把 {} 变基到 {dest}。本地分支上的提交将被重写。", snapshot.branch);
            if !confirm("使用变基整合更改？", &text, "开始变基") {
                return Ok(());
            }
            Job::git(["rebase"])
        } else {
            let mut j = Job::git(["merge", "--no-edit"]);
            match d.idx("mode") {
                1 => j = j.arg("--no-ff"),
                2 if d.on("noCommit") => return Err("仅快进会直接移动分支，无法在提交前暂停。".into()),
                2 => j = j.arg("--ff-only"),
                3 => j = j.arg("--squash"),
                _ if d.on("noCommit") => j = j.arg("--no-ff"),
                _ => {}
            }
            if d.on("noCommit") {
                j = j.arg("--no-commit")
            }
            if d.on("logMessages") {
                j = j.arg("--log")
            }
            if !d.val("message").is_empty() {
                j = j.args(["-m", &d.val("message")])
            }
            j
        };
        if d.on("rename") {
            let percent = d
                .val("percent")
                .parse::<u8>()
                .ok()
                .filter(|n| (1..=100).contains(n))
                .ok_or("相似度应在 1 至 100 之间。")?;
            job = job.arg(format!("-Xfind-renames={percent}%"))
        }
        let repo = self.repo()?;
        let head = snapshot.head.clone();
        let current = snapshot.branch.clone();
        let expected =
            branches.iter().find(|r| r.name == dest || r.qualified() == dest).map(|r| r.oid.clone());
        let title = if d.on("rebase") { "变基" } else { "合并" };
        self.tasks.submit(Slot::Write, title, self.runner(), move |r| {
            let state = repo::snapshot(r, &repo)?;
            if state.head != head || state.branch != current {
                return Err("合并期间当前分支已变化，请重新选择。".into());
            }
            if let Some(oid) = expected
                && repo::resolve(r, &repo, &dest)? != oid
            {
                return Err("合并来源已经移动，请刷新并重新选择。".into());
            }
            super::tasks::sequence(r, vec![job.arg(dest)]).map(Payload::Written)
        })
    }
}

impl App {
    /// The repository menu can start without a branch or even a selected row.
    /// Context-menu checkouts already have a target and keep their compact form.
    pub(super) fn checkout_picker(
        &self,
        target: &str,
        refs: &[&repo::Reference],
        defaults: Vec<Option<String>>,
    ) -> Result<Option<(Dialog, bool)>> {
        let snapshot = &self.s.snapshot;
        let mut p = self.pal;
        if !p.dark {
            p.bar = 0xf0f0f0;
        }
        let mut d = Dialog::wide(p, 982.);
        d.position_actions(rect(826., 498., 70., 22.), rect(900., 498., 70., 22.));
        d.cursor(488.);
        let panel = d.container();
        let bar = child(&panel, rect(9., 9., 964., 20.), if p.dark { p.line } else { 0xd4d4d4 }, 0);
        let title = text(&bar, rect(0., 1., 964., 19.), "检出", 12., p.fg, true);
        set!(title,setAlignment:1isize);
        let tabs = new_view!(NSSegmentedControl, rect(329., 32., 325., 42.));
        set!(tabs,setSegmentCount:2isize);
        for (i, (label, symbol)) in
            [("检出现有版本", "arrow.turn.up.right"), ("检出新分支", "arrow.triangle.branch")]
                .into_iter()
                .enumerate()
        {
            set!(tabs,setLabel:&*ns(label),forSegment:i as isize);
            set!(tabs,setWidth:if i==0{146f64}else{161f64},forSegment:i as isize);
            let image: Option<Obj> = unsafe {
                objc2::msg_send![objc2::class!(NSImage),imageWithSystemSymbolName:&*ns(symbol),accessibilityDescription:&*ns(label)]
            };
            if let Some(image) = image {
                set!(tabs,setImage:&*image,forSegment:i as isize)
            }
        }
        set!(tabs,setSelectedSegment:0isize);
        tabs.action("dialog.checkoutMode");
        panel.add(&tabs);
        let border = if p.dark { p.line } else { 0xacacac };
        line(&panel, 9., 72., 964., 1., border, 0);
        line(&panel, 9., 73., 1., 449., border, 0);
        line(&panel, 972., 73., 1., 449., border, 0);
        line(&panel, 9., 523., 964., 1., border, 0);
        child(&panel, rect(10., 493., 962., 30.), p.paper, 0);
        let mut counts = std::collections::HashMap::new();
        for rf in refs {
            *counts.entry(&rf.name).or_insert(0usize) += 1;
        }
        let mut names = vec!["所有分支".to_owned()];
        for r in refs {
            names.push(if counts[&r.name] > 1 || r.name == "所有分支" || r.kind == RefKind::Tag {
                r.qualified()
            } else {
                r.name.clone()
            });
        }
        let branch = popup(
            &panel,
            rect(12., 77., 99., 23.),
            &names.iter().map(String::as_str).collect::<Vec<_>>(),
            0,
            "dialog.pickBranch",
        );
        set!(branch,setAccessibilityLabel:&*ns("选择分支或标签"));
        let remote = check(
            &panel,
            rect(123., 77., 134., 22.),
            "显示远程分支",
            self.cfg.remote_branches,
            "dialog.pickRemote",
        );
        let order = popup(
            &panel,
            rect(262., 77., 94., 23.),
            &["日期顺序", "拓扑顺序"],
            usize::from(!self.cfg.sort_date),
            "dialog.pickOrder",
        );
        set!(order,setAccessibilityLabel:&*ns("提交排序"));
        let prev = button(&panel, rect(365., 77., 51., 23.), "上页", "dialog.pickPrev");
        let next = button(&panel, rect(420., 77., 51., 23.), "下页", "dialog.pickNext");
        let caption = text(
            &panel,
            rect(482., 81., 161., 19.),
            &format!("当前分支   {}", snapshot.branch),
            12.,
            p.muted,
            false,
        );
        caption.tip(&snapshot.branch);
        let origin = if target == snapshot.head
            && !snapshot.branch.is_empty()
            && snapshot.at(RefKind::Local, &snapshot.branch).is_some()
        {
            &snapshot.branch
        } else {
            target
        };
        let custom = input(
            &panel,
            rect(646., 77., 247., 23.),
            origin,
            "提交 ID、分支或标签",
            "dialog.pickJump",
            false,
        );
        button(&panel, rect(899., 77., 71., 23.), "跳转", "dialog.pickJump");
        let top = child(&panel, rect(12., 102., 960., 182.), p.paper, 0);
        for (x, width, name) in [
            (0., 81., "图谱"),
            (81., 577., "提交说明"),
            (658., 115., "日期"),
            (773., 110., "作者"),
            (883., 60., "提交"),
        ] {
            let heading = text(&top, rect(x, 2., width, 18.), name, 11.5, p.muted, false);
            set!(heading,setAlignment:1isize);
            line(&top, x, 0., 1., 19., p.line, 0);
        }
        line(&top, 0., 19., 960., 1., p.line, 0);
        let log =
            Table::new(&top, rect(0., 20., 960., 162.), "dialog.pickLog", 19., p.paper, false, false);
        set!(log.scroll,setScrollerStyle:0isize);
        set!(log.scroll,setHasHorizontalScroller:false);
        set!(log.scroll,setAutohidesScrollers:false);
        set!(log.view,setAccessibilityLabel:&*ns("选择检出的提交"));
        let sort = popup(
            &panel,
            rect(13., 286., 143., 23.),
            &["按路径排序", "按文件状态排序"],
            0,
            "dialog.pickSort",
        );
        set!(sort,setAccessibilityLabel:&*ns("文件排序"));
        let status = text(&panel, rect(164., 290., 302., 19.), "", 11.5, p.muted, false);
        let path = text(&panel, rect(480., 290., 290., 19.), "", 12., p.fg, true);
        let filter =
            input(&panel, rect(774., 286., 195., 23.), "", "搜索变更文件", "dialog.pickFilter", true);
        let (_, summary) = editor(&panel, rect(11., 312., 461., 91.), "", false, false, p.fg, p.paper);
        set!(summary,setFont:&*font(11.,false));
        set!(summary,setTextContainerInset:size(2.,1.));
        set!(summary,setAccessibilityLabel:&*ns("提交详情"));
        let files = Table::new(
            &panel,
            rect(11., 404., 461., 89.),
            "dialog.pickFile",
            26.,
            p.paper,
            false,
            false,
        );
        let lines = Table::new(
            &panel,
            rect(473., 312., 498., 181.),
            "dialog.pickDiff",
            14.,
            p.paper,
            false,
            true,
        );
        set!(files.view,setAccessibilityLabel:&*ns("此提交更改的文件"));
        set!(lines.view,setAccessibilityLabel:&*ns("所选文件的差异"));
        line(&panel, 11., 403., 461., 1., p.line, 0);
        line(&panel, 472., 312., 1., 181., p.line, 0);
        let clean = check(&panel, rect(13., 495., 212., 22.), "强制检出，丢弃未提交的更改", false, "");
        if snapshot.refs.iter().any(|rf| rf.kind == RefKind::Module) {
            d.at(
                "modules".into(),
                check(&panel, rect(225., 495., 138., 22.), "同时检出子模块", false, ""),
            );
        }
        let tracking =
            check(&panel, rect(360., 495., 128., 22.), "跟踪远程分支", false, "dialog.checkoutTrack");
        let local = input(&panel, rect(494., 495., 304., 23.), "", "本地分支名称", "", false);
        set!(tracking,setHidden:true);
        set!(local,setHidden:true);
        for (key, view) in [
            ("checkoutMode", &tabs),
            ("ref", &branch),
            ("remote", &remote),
            ("order", &order),
            ("commit", &custom),
            ("logTable", &log.view),
            ("files", &files.view),
            ("path", &path),
            ("filter", &filter),
            ("state", &status),
            ("clean", &clean),
            ("tracking", &tracking),
            ("local", &local),
        ] {
            d.at(key.into(), view.clone());
        }
        let mut picker = Picker {
            runner: self.runner(),
            repo: self.repo()?,
            tasks: Tasks::default(),
            p,
            head: snapshot.head.clone(),
            log,
            files,
            lines,
            summary,
            path,
            status,
            branch,
            remote,
            order,
            custom,
            prev,
            next,
            query: Query {
                all_remotes: self.cfg.remote_branches,
                date_order: self.cfg.sort_date,
                ..Default::default()
            },
            offset: 0,
            rows: Rc::default(),
            detail: Rc::default(),
            visible: vec![],
            filter,
            sort,
            checkout: true,
            pending: if target == "HEAD" { snapshot.head.clone() } else { target.into() },
            requested: String::new(),
            show_tags: self.cfg.show_tag_labels,
        };
        picker.load(0)?;
        let picker = RefCell::new(picker);
        let mode = tabs.clone();
        d.tick_during_modal();
        d.on_change(move |event| {
            let Ok(mut browser) = picker.try_borrow_mut() else { return };
            if let Err(error) = browser.event(event) {
                browser.status.set_value(&error);
                browser.status.tip(&error);
                return;
            }
            if matches!(
                event,
                "pickBranch"
                    | "pickLog"
                    | "pickJump"
                    | "checkoutMode"
                    | "checkoutTrack"
                    | "pickOrder"
                    | "pickRemote"
            ) {
                let selected: isize = send!(mode, selectedSegment);
                let creating = selected == 1;
                let idx = browser.branch.picked();
                let name = defaults
                    .get(idx)
                    .and_then(Option::as_deref)
                    .filter(|_| names.get(idx) == Some(&browser.custom.value()));
                if event != "checkoutTrack" {
                    set!(tracking,setState:isize::from(name.is_some()));
                    if let Some(name) = name
                        && !creating
                    {
                        local.set_value(name);
                    }
                }
                set!(tracking,setHidden:name.is_none());
                set!(local,setHidden:!creating && name.is_none());
                local.enable(creating || tracking.on());
                if event == "checkoutMode" {
                    if creating {
                        local.set_value("");
                    }
                    Dialog::accept_title(&panel, if creating { "创建并检出" } else { "检出" });
                }
            }
        });
        if !d.run("检出 / 更新", "检出") {
            return Ok(None);
        }
        let mode: isize = send!(tabs, selectedSegment);
        Ok(Some((d, mode == 1)))
    }
}
