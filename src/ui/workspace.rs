use super::{
    app::*,
    art::*,
    native::*,
    table::{RowStyle, Table, Tree},
};
use gitaa::vcs::repo::RefKind;
use std::{collections::HashMap, rc::Rc};

impl App {
    pub fn workspace(&mut self, parent: &Obj) {
        let p = self.pal;
        let main = if self.cfg.splits.contains_key("hide-sidebar") {
            parent.clone()
        } else {
            let ratio = self.fraction("sidebar", 212. / 1264.);
            let (left, right) =
                self.layout.split(parent, parent.bounds(), "sidebar", true, ratio, p.bar);
            self.sidebar(&left);
            right
        };
        if self.page.history() {
            let ratio = self.fraction("log", 391. / 758.);
            let (top, bottom) = self.layout.split(&main, main.bounds(), "log", false, ratio, p.paper);
            self.log_view(&top);
            if self.s.work_row { self.work_files(&bottom, false) } else { self.revision_files(&bottom) }
        } else {
            self.work_files(&main, true)
        }
    }
    pub fn fraction(&self, key: &str, default: f64) -> f64 {
        self.cfg.splits.get(key).copied().unwrap_or(default)
    }
    fn sidebar(&mut self, parent: &Obj) {
        let p = self.pal;
        let mut rows: Vec<Nav> = vec![];
        let mut tree = Tree::default();
        let snap = &self.s.snapshot;
        let mut insert = |parent: Option<usize>,
                          title: &str,
                          glyph: &str,
                          cmd: &str,
                          header: bool,
                          active: bool,
                          badge: String| {
            let index = tree.add(parent);
            rows.push(Nav {
                title: title.into(),
                glyph: glyph.into(),
                action: cmd.into(),
                header,
                active,
                badge,
            });
            index
        };
        let space = insert(None, "工作区", "desktopcomputer", "", true, false, String::new());
        for (label, action, page) in [
            ("文件状态", "status", Page::Status),
            ("历史记录", "history", Page::History),
            ("搜索", "search", Page::Search),
        ] {
            if page != Page::Status || self.enabled("status") {
                insert(Some(space), label, "", action, false, self.page == page, String::new());
            }
        }
        let filter = self.s.nav_filter.to_lowercase();
        let mut map = HashMap::new();
        for (kind, title, glyph) in [
            (RefKind::Local, "分支", "arrow.triangle.branch"),
            (RefKind::Bookmark, "书签", "bookmark"),
            (RefKind::Tag, "标签", "tag"),
            (RefKind::Remote, "远程仓库", "cloud"),
            (RefKind::Stash, "贮藏", "tray.full"),
            (RefKind::Shelve, "搁置", "tray.full"),
            (RefKind::Module, "子模块", "square.stack.3d.up"),
            (RefKind::Subtree, "子树", "list.bullet.indent"),
        ] {
            let exists = snap.refs.iter().any(|r| r.kind == kind);
            if !exists
                && matches!(
                    kind,
                    RefKind::Module | RefKind::Subtree | RefKind::Bookmark | RefKind::Shelve
                )
            {
                continue;
            }
            if kind == RefKind::Stash && (!self.git() || self.repo.as_ref().is_some_and(|r| r.bare)) {
                continue;
            }
            let group = insert(None, title, glyph, "", true, false, String::new());
            if kind == RefKind::Remote {
                for (i, (remote, _)) in snap.remotes.iter().enumerate() {
                    let key = insert(
                        Some(group),
                        remote,
                        "cloud",
                        &format!("remoteInfo:{i}"),
                        false,
                        false,
                        String::new(),
                    );
                    map.insert(format!("{title}/{remote}"), key);
                }
            }
            let mut entries =
                snap.refs.iter().enumerate().filter(|(_, r)| r.kind == kind).collect::<Vec<_>>();
            if kind == RefKind::Tag && self.cfg.tags_descending && self.git() {
                entries.reverse()
            }
            for (i, item) in entries {
                if !filter.is_empty() && !item.name.to_lowercase().contains(&filter) {
                    continue;
                }
                let mut parent = group;
                let mut full = title.to_owned();
                let fields: Vec<_> = item.name.split('/').collect();
                for component in &fields[..fields.len().saturating_sub(1)] {
                    full.push('/');
                    full.push_str(component);
                    parent = *map.entry(full.clone()).or_insert_with(|| {
                        insert(Some(parent), component, "folder", "", false, false, String::new())
                    });
                }
                let name = if kind == RefKind::Stash {
                    format!("{}  {}", item.name, item.title)
                } else {
                    fields.last().unwrap().to_string()
                };
                let current = item.name == snap.branch && kind == RefKind::Local;
                let selected = self.s.query.branch == item.name;
                let mut badge = String::new();
                if current {
                    if snap.ahead > 0 {
                        badge.push_str(&format!("{}↑", snap.ahead));
                    }
                    if snap.behind > 0 {
                        badge.push_str(&format!("{}↓", snap.behind));
                    }
                }
                insert(
                    Some(parent),
                    &name,
                    if current { "largecircle.fill.circle" } else { "circle" },
                    &format!("ref:{i}"),
                    false,
                    current || selected,
                    badge,
                );
            }
        }
        let rows = Rc::new(rows);
        self.nav = rows.clone();
        let mut top = 5.;
        if !self.s.nav_filter.is_empty() {
            let btn = button(
                parent,
                rect(7., 4., parent.w() - 14., 24.),
                &format!("清除筛选 · {}", self.s.nav_filter),
                "clearNav",
            );
            btn.resize(FLEX_W);
            top = 31.;
        }
        let t = Table::new(
            parent,
            rect(10., top, parent.w() - 20., parent.h() - top),
            "nav",
            25.,
            p.bar,
            true,
            false,
        );
        t.scroll.resize(FILL);
        let grey = if p.dark { 0x404754 } else { 0xd6d6d6 };
        let working = self.page == Page::Status || self.s.work_row;
        let styles = rows
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let height = if i == 0 {
                    32.
                } else if i == 4 {
                    42.
                } else if n.header {
                    35.5
                } else {
                    25.
                };
                let color = if n.active && matches!(n.action.as_str(), "history" | "status" | "search")
                {
                    Some(p.select)
                } else if n.active && working {
                    Some(grey)
                } else {
                    None
                };
                RowStyle { height, color, disclosure: i != 0 }
            })
            .collect();
        t.style(styles);
        let labels = rows.clone();
        t.load(
            rows.len(),
            Some(tree),
            move |i| labels[i].title.clone(),
            move |i, r, on| {
                let n = &rows[i];
                let w = r.size.width;
                let focus =
                    on || (n.active && matches!(n.action.as_str(), "history" | "status" | "search"));
                let h = r.size.height;
                if focus {
                    fill(r, p.select);
                    if matches!(n.action.as_str(), "history" | "status" | "search") {
                        fill(rect(w - 9., 0., 9., h), p.bar)
                    }
                } else if n.active && working {
                    fill(r, grey);
                }
                let c = if focus {
                    p.selected_text
                } else if n.header {
                    p.muted
                } else {
                    p.fg
                };
                if i == 4 {
                    fill(rect(0., 2., w - 7., 1.), p.line)
                }
                let mut x = 13.;
                let dy = if i == 4 { 5. } else { 0. };
                if !n.glyph.is_empty() {
                    let sz = if n.header {
                        20.
                    } else if n.glyph.contains("circle") {
                        9.
                    } else {
                        13.
                    };
                    let left = if n.glyph.contains("circle") { 0. } else { 2. };
                    symbol(
                        &n.glyph,
                        rect(left, dy + (h - sz) / 2., sz, sz),
                        if focus { c } else { p.muted },
                    );
                    x = if n.header {
                        27.
                    } else if n.glyph.contains("circle") {
                        14.
                    } else {
                        sz + 7.
                    };
                }
                let bw =
                    if n.badge.is_empty() { 0. } else { 7. + (n.badge.chars().count() * 6) as f64 };
                print(
                    rect(x, dy, w - x - bw - 2., h),
                    &n.title,
                    &font(if n.header { 12.8 } else { 12. }, n.active && !focus),
                    c,
                    0,
                );
                if bw > 0. {
                    let tag = rect(w - bw - 2., 5., bw, 15.);
                    round(tag, 4., 0x858a94);
                    print(tag, &n.badge, &font(10., true), 0xffffff, 1);
                }
            },
        );
        for (i, node) in self.nav.iter().enumerate() {
            if node.header && self.s.collapsed.contains(&node.title) && self.s.nav_filter.is_empty() {
                t.expand(i, false)
            }
        }
        let entries = self.nav.clone();
        let info = self.s.snapshot.clone();
        let git = self.git();
        let bare = self.repo.as_ref().is_some_and(|r| r.bare);
        t.contextual(move |i, _| {
            let mut menu = vec![];
            let node = &entries[i];
            let rf = node
                .action
                .strip_prefix("ref:")
                .and_then(|s| s.parse::<usize>().ok())
                .and_then(|n| info.refs.get(n));
            if let Some(r) = rf {
                match r.kind {
                    RefKind::Module => {
                        menu.extend([("打开子模块", "nav.checkout"), ("管理子模块…", "submodule")])
                    }
                    RefKind::Subtree => menu.push(("管理子树…", "subtree")),
                    RefKind::Stash | RefKind::Shelve => {
                        menu.extend([("应用贮藏", "nav.apply"), ("弹出贮藏", "nav.pop")]);
                        if git {
                            menu.push(("查看历史", "nav.history"))
                        }
                        menu.push(("删除贮藏…", "nav.delete"));
                    }
                    _ => {
                        if !bare {
                            menu.push(("检出 / 切换…", "nav.checkout"))
                        }
                        menu.push(("查看历史", "nav.history"));
                        if git && r.kind == RefKind::Tag && r.tag_object.is_some() {
                            menu.push(("验证标签签名", "nav.verifyTag"));
                        }
                        if git && !info.remotes.is_empty() {
                            if r.kind == RefKind::Tag {
                                menu.extend([
                                    ("推送标签…", "nav.publish"),
                                    ("删除远程标签…", "nav.removeRemoteTag"),
                                ])
                            }
                            if r.kind == RefKind::Local {
                                menu.push(("推送此分支…", "nav.publish"))
                            }
                        }
                        if git {
                            menu.push(("从此处新建分支…", "nav.branch"));
                            if !info.head.is_empty() && r.oid != info.head {
                                menu.push(("与当前提交比较", "nav.compare"))
                            }
                            if !bare
                                && (r.kind == RefKind::Remote
                                    || r.kind == RefKind::Local
                                        && r.name == info.branch
                                        && !r.upstream.is_empty())
                            {
                                menu.push(("拉取到当前分支…", "nav.pull"))
                            }
                            if r.kind == RefKind::Local && !info.remotes.is_empty() {
                                menu.push(("创建拉取请求…", "nav.pr"))
                            }
                        }
                        if !bare && (r.name != info.branch || r.kind != RefKind::Local) {
                            menu.extend([
                                ("合并到当前分支…", "nav.merge"),
                                ("变基到此处…", "nav.rebase"),
                            ])
                        }
                        if r.kind == RefKind::Local && git {
                            menu.extend([("重命名…", "nav.rename"), ("设置跟踪分支…", "nav.track")])
                        }
                        if (git || r.kind != RefKind::Local)
                            && (r.name != info.branch || r.kind != RefKind::Local)
                        {
                            menu.push(("删除…", "nav.delete"))
                        }
                    }
                }
                menu.extend([("复制名称", "nav.copy"), ("查看详情", "nav.info"), ("-", "")])
            } else if node.action.starts_with("remoteInfo:") {
                menu.push(("查看远程仓库地址", "nav.info"));
                if git {
                    menu.push(("从此处抓取…", "nav.fetch"));
                    if !bare {
                        menu.push(("从此处拉取…", "nav.pull"))
                    }
                    menu.extend([("推送到此处…", "nav.push"), ("修改远程地址…", "nav.remotes")])
                }
            }
            menu.extend([("管理远程仓库…", "remotes"), ("按名称筛选…", "filterNav")]);
            menu
        });
        self.layout.table("nav", t);
    }
    fn log_view(&mut self, top: &Obj) {
        let p = self.pal;
        let bar = child(top, rect(0., 0., top.w(), 26.), p.bar, FLEX_W);
        let query = &self.s.query;
        let deep = self.s.log_start > 0;
        let compact = bar.w() < 820. && (deep || query.path.is_some());
        let mut right = bar.w() - 3.;
        for (show, key, label, normal, short) in [
            (true, "jump", "跳转到…", 78., "跳转…"),
            (self.s.more, "more", "加载更多", 78., "↓"),
            (deep, "previousPage", "较新提交", 81., "↑"),
            (deep, "latest", "最新", 66., "⇡"),
        ] {
            if !show {
                continue;
            }
            let w = if compact { if key == "jump" { 60. } else { 34. } } else { normal };
            right -= w;
            let title = if compact { short } else { label };
            let r = rect(right, 1., w, 24.);
            let control =
                if key == "jump" { flat(&bar, r, title, key) } else { button(&bar, r, title, key) };
            control.resize(RIGHT);
            control.tip(label);
            set!(control,setAccessibilityLabel:&*ns(label));
            self.layout.keep(key, control);
            right -= 2.;
        }
        if self.page == Page::Search {
            let buttons = ["提交说明", "作者", "文件路径", "代码变化"];
            let kinds = if self.git() { &buttons[..] } else { &buttons[..3] };
            let which = popup(&bar, rect(3., 1., 130., 24.), kinds, query.field, "searchType");
            self.layout.keep("searchType", which);
            let field = input(
                &bar,
                rect(138., 1., (right - 144.).clamp(90., 445.), 24.),
                &query.search,
                "搜索提交",
                "findQuery",
                true,
            );
            self.layout.keep("findQuery", field);
        } else {
            let mut names = vec!["所有分支", "当前分支"];
            let mut counts = HashMap::new();
            for rf in self
                .s
                .snapshot
                .refs
                .iter()
                .filter(|r| matches!(r.kind, RefKind::Local | RefKind::Remote | RefKind::Tag))
            {
                *counts.entry(&rf.name).or_insert(0) += 1;
            }
            let refs = self
                .s
                .snapshot
                .refs
                .iter()
                .filter(|r| matches!(r.kind, RefKind::Local | RefKind::Remote | RefKind::Tag))
                .map(|r| {
                    if self.git() && (counts[&r.name] > 1 || names.contains(&r.name.as_str())) {
                        r.qualified()
                    } else {
                        r.name.clone()
                    }
                })
                .collect::<Vec<_>>();
            names.extend(refs.iter().map(String::as_str));
            if !query.branch.is_empty()
                && query.branch != "HEAD"
                && !names.contains(&query.branch.as_str())
            {
                names.push(&query.branch)
            }
            let idx = if query.branch == "HEAD" {
                1
            } else {
                names.iter().position(|n| *n == query.branch).unwrap_or(0)
            };
            let width = if idx <= 1 {
                96.
            } else if compact {
                118.
            } else {
                155.
            };
            let pick = popup(&bar, rect(1., 1., width, 24.), &names, idx, "branchFilter");
            self.layout.keep("branchFilter", pick);
            let mut x = if idx > 1 { width + 4. } else { 105. };
            if self.git() {
                self.layout.keep(
                    "withRemote",
                    check(
                        &bar,
                        rect(x, 2., 147., 22.),
                        "显示远程分支",
                        query.all_remotes,
                        "withRemote",
                    ),
                );
                self.layout.keep(
                    "order",
                    popup(
                        &bar,
                        rect(x + 150., 1., 89., 24.),
                        &["日期顺序", "拓扑顺序"],
                        usize::from(!query.date_order),
                        "order",
                    ),
                );
                x += 245.;
            }
            if let Some(path) = &query.path {
                let width = (right - x - 3.).clamp(31., 280.);
                let title = if width < 78. { "×".into() } else { format!("× {}", path.display()) };
                let b = button(&bar, rect(x, 1., width, 24.), &title, "endFileLog");
                let label = format!("清除文件筛选 · {}", path.display());
                b.tip(&label);
                set!(b,setAccessibilityLabel:&*ns(&label));
                self.layout.keep("endFileLog", b)
            }
        }
        line(&bar, 0., 25., bar.w(), 1., p.line, FLEX_W);
        let rows = self.s.rows.clone();
        let columns =
            Rc::new(std::cell::Cell::new(super::history_header::Columns::stored(&rows, &self.cfg)));
        let t =
            Table::new(top, rect(0., 46., top.w(), top.h() - 46.), "log", 19., p.paper, false, true);
        t.scroll.resize(FILL);
        let header = super::history_header::install(top, &t.view, columns.clone(), p);
        self.layout.keep("historyHeaders", header);
        // Keep the gutter in short histories as well so columns match the fixed header.
        set!(t.scroll,setScrollerStyle:0isize);
        set!(t.scroll,setHasHorizontalScroller:false);
        set!(t.scroll,setAutohidesScrollers:false);
        let skip = usize::from(self.s.show_work());
        let count = rows.len() + skip;
        let show_tags = self.cfg.show_tag_labels;
        let n = rows.clone();
        let m = rows.clone();
        let head = self.s.snapshot.head.clone();
        let stamp = self.s.snapshot.work_stamp.clone();
        let mut ahead = String::new();
        let snapshot = &self.s.snapshot;
        if snapshot.ahead > 0 {
            ahead.push_str(&format!("{}↑", snapshot.ahead))
        }
        if snapshot.behind > 0 {
            ahead.push_str(&format!("{}↓", snapshot.behind))
        }
        let selected: Vec<_> = if self.s.work_row && skip == 1 {
            vec![0]
        } else {
            self.s
                .revision
                .iter()
                .filter_map(|oid| rows.iter().position(|r| r.commit.oid == *oid).map(|j| j + skip))
                .collect()
        };
        t.load(
            count + usize::from(self.s.more),
            None,
            move |i| {
                if i < skip {
                    "未提交的更改".into()
                } else if i == count {
                    "加载更多".into()
                } else {
                    format!("{} {}", n[i - skip].commit.short(), n[i - skip].commit.description)
                }
            },
            move |i, r, on| {
                if on {
                    fill(r, p.select)
                }
                let fg = if on { p.selected_text } else { p.fg };
                if i == count {
                    print(r, "载入更多提交…", &font(12., false), p.blue, 1);
                    return;
                }
                if i < skip {
                    curve(pt(12., 10.), pt(12., 19.), 1.5, p.muted);
                    oval(12., 9.5, 5.4, p.paper);
                    oval(12., 9.5, 4.5, p.muted);
                    oval(12., 9.5, 2.8, p.paper);
                    let [graph_width, date, author, sha, end] =
                        columns.get().positions(r.size.width + 16.);
                    for (x, next, value) in
                        [(date, author, stamp.as_str()), (author, sha, "*"), (sha, end, "*")]
                    {
                        print(rect(x + 6., 0., next - x - 6., 19.), value, &font(11.6, false), fg, 0)
                    }
                    print(
                        rect(graph_width + 4., 0., date - graph_width - 6., 19.),
                        "未提交的更改",
                        &font(12., true),
                        fg,
                        0,
                    );
                    return;
                }
                if skip != 0 && i == skip {
                    curve(pt(12., 0.), pt(12., 8.), 1.5, p.muted)
                }
                draw_log_row(&m[i - skip], r, on, p, columns.get(), (&head, &ahead), show_tags)
            },
        );
        let bare = self.repo.as_ref().is_some_and(|r| r.bare);
        let git = self.git();
        let search =
            self.page == Page::Search || !self.s.query.branch.is_empty() || self.s.query.path.is_some();
        t.contextual(move |i, n| {
            if i < skip {
                return vec![("文件状态", "status"), ("贮藏…", "stash"), ("创建补丁…", "createPatch")];
            }
            if i == count {
                return vec![("加载更多", "more")];
            }
            if n > 1 {
                return vec![("比较首尾提交", "compare"), ("复制提交 ID", "copyId")];
            }
            let mut items = vec![("检出…", "log.checkout")];
            if git {
                items.push(("新建分支…", "log.branch"))
            }
            items.extend([
                ("创建标签…", "log.tag"),
                ("合并到当前分支…", "log.merge"),
                ("变基到此提交…", "log.rebase"),
                ("交互式变基…", "log.interactive"),
                ("拣选提交…", "log.cherry"),
                ("反向提交…", "log.revert"),
                ("重置到此提交…", "log.reset"),
            ]);
            if bare {
                items.retain(|(_, key)| matches!(*key, "log.tag" | "log.branch"));
            }
            items.extend([
                ("与其他版本比较…", "compareTo"),
                ("浏览此版本全部文件", "viewTree"),
                ("提交统计", "commitInfo"),
                ("验证提交签名", "verifyCommit"),
            ]);
            if search {
                items.push(("在完整历史记录中显示", "showInLog"))
            }
            items.extend([
                ("-", ""),
                ("复制提交 ID", "copyId"),
                ("复制提交说明", "copyMessage"),
                ("创建补丁…", "createPatch"),
                ("归档…", "archive"),
            ]);
            items
        });
        t.select(&selected, self.s.manual_focus);
        self.layout.table("log", t);
    }
}
pub(super) fn draw_log_row(
    row: &LogRow,
    r: Rect,
    on: bool,
    p: Palette,
    columns: super::history_header::Columns,
    (head, ahead): (&str, &str),
    show_tags: bool,
) {
    let h = r.size.height;
    let w = r.size.width;
    let c = &row.commit;
    let graph = &row.graph;
    let palette = [0x3572b0, 0xd94c53, 0x219762, 0x8864ca, 0xd88717, 0x199ea8, 0xb6539b, 0x6f8c2e];
    let col = |i: usize| if on { 0xffffff } else { palette[i % palette.len()] };
    let [gw, date, author_x, sha, end] = columns.positions(w + 16.);
    let step = columns.step(gw);
    let x = |i: usize| 12. + (i as f64) * step;
    for e in &graph.edges {
        if x(e.from) > gw - 4. || x(e.to) > gw - 4. {
            continue;
        }
        let a = if e.upper { 0. } else { h / 2. };
        curve(pt(x(e.from), a), pt(x(e.to), a + h / 2.), 1.65, col(e.color));
    }
    let current = c.oid == head;
    let cx = x(graph.column).min(gw - 4.);
    oval(cx, h / 2., if current { 5.5 } else { 4.4 }, if on { p.select } else { p.paper });
    oval(cx, h / 2., if current { 5. } else { 3.6 }, col(graph.color));
    if current {
        oval(cx, h / 2., 3.3, if on { p.select } else { p.paper });
        oval(cx, h / 2., 2., col(graph.color))
    }
    let fg = if on { 0x071724 } else { p.fg };
    let mut offset = gw + 5.;
    if current {
        oval(offset + 4., h / 2., 4.4, fg);
        oval(offset + 4., h / 2., 2.3, p.paper);
        offset += 15.;
    }
    for (i, name) in c.refs.iter().filter(|name| show_tags || !name.starts_with("tag: ")).enumerate() {
        let badge = if current && i == 0 && !ahead.is_empty() { 24. } else { 0. };
        let width = (name.chars().count() as f64 * 6.3 + 23. + badge)
            .min(180.)
            .min((date - 26. - offset).max(0.));
        if width < 34. {
            break;
        }
        let b = rect(offset, 2., width, 15.);
        round(b, 2.5, if p.dark { 0x344459 } else { 0xe6ebf1 });
        round(
            rect(offset, 2., 17., 15.),
            2.5,
            if name.starts_with("tag:") { 0x8b60ae } else { 0x3572b0 },
        );
        print(
            rect(offset + 1., 2., 15., 15.),
            if name.starts_with("tag:") { "#" } else { "⑂" },
            &font(12., true),
            0xffffff,
            1,
        );
        print(rect(offset + 20., 2., width - 21. - badge, 15.), name, &font(10.8, false), p.fg, 0);
        if badge > 0. {
            let tag = rect(offset + width - badge, 2., badge, 15.);
            round(tag, 2., if p.dark { 0x586886 } else { 0xd8d8d8 });
            print(tag, ahead, &font(10., false), p.fg, 1)
        }
        offset += width + 5.;
    }
    let face = font(11.6, current);
    print(rect(offset, 0., date - 4. - offset, h), &c.description, &face, fg, 0);
    print(rect(date + 6., 0., author_x - date - 6., h), &c.date, &face, fg, 0);
    let author =
        if c.email.is_empty() { c.author.clone() } else { format!("{} <{}>", c.author, c.email) };
    print(rect(author_x + 6., 0., sha - author_x - 8., h), &author, &face, fg, 0);
    let chars = (((end - sha - 6.) / 7.6).floor() as usize).max(7);
    let id = c.oid.get(..chars).unwrap_or(&c.oid);
    print(rect(sha + 6., 0., end - sha - 5., h), id, &face, fg, 0);
}
