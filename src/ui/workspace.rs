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
            p.surface(parent, parent.bounds(), p.paper, FILL)
        } else {
            let ratio = self.fraction("sidebar", 224. / 1368.);
            let (left, right) = self.layout.split_glass(parent, parent.bounds(), "sidebar", ratio, p);
            self.sidebar(&left);
            right
        };
        if self.s.full_diff {
            self.diff_view(&main);
            return;
        }
        if self.page.history() {
            let ratio = self.fraction("log", 0.54);
            let (top, bottom) = self.layout.split(&main, main.bounds(), "log", false, ratio);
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
        let changed = snap.files.iter().filter(|f| f.work != '!').count();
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
        let space = insert(None, "工作区", "", "", true, false, String::new());
        for (label, glyph, action, page, badge) in [
            (
                "文件状态",
                "doc.on.doc",
                "status",
                Page::Status,
                if changed > 0 { changed.to_string() } else { String::new() },
            ),
            ("历史记录", "clock.arrow.circlepath", "history", Page::History, String::new()),
            ("搜索", "magnifyingglass", "search", Page::Search, String::new()),
        ] {
            if page != Page::Status || self.enabled("status") {
                insert(Some(space), label, glyph, action, false, self.page == page, badge);
            }
        }
        let filter = self.s.nav_filter.to_lowercase();
        let mut map = HashMap::new();
        for (kind, title, glyph) in [
            (RefKind::Local, "分支", "arrow.triangle.branch"),
            (RefKind::Bookmark, "书签", "bookmark"),
            (RefKind::Tag, "标签", "tag"),
            (RefKind::Remote, "远程仓库", "cloud"),
            (RefKind::Stash, "贮藏", "tray"),
            (RefKind::Shelve, "搁置", "tray"),
            (RefKind::Module, "子模块", "shippingbox"),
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
            let group = insert(None, title, "", "", true, false, String::new());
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
                        badge.push_str(&format!("{}↑ ", snap.ahead));
                    }
                    if snap.behind > 0 {
                        badge.push_str(&format!("{}↓ ", snap.behind));
                    }
                    badge.push('✓');
                }
                insert(
                    Some(parent),
                    &name,
                    glyph,
                    &format!("ref:{i}"),
                    false,
                    current || selected,
                    badge,
                );
            }
        }
        let rows = Rc::new(rows);
        self.nav = rows.clone();
        let search_h = 40.;
        let t = Table::new_transparent(
            parent,
            rect(6., 6., (parent.w() - 12.).max(40.), (parent.h() - search_h - 6.).max(60.)),
            "nav",
            29.,
            true,
            false,
        );
        t.scroll.resize(FILL);
        let styles = rows
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let workspace_item = matches!(n.action.as_str(), "history" | "status" | "search");
                let height = if n.header {
                    28.
                } else if workspace_item {
                    32.
                } else {
                    29.
                };
                let color = if n.active && workspace_item {
                    Some(p.accent)
                } else if n.active && !workspace_item && self.s.query.branch == n.title {
                    Some(p.select)
                } else {
                    None
                };
                RowStyle { height, color, disclosure: i != 0 }
            })
            .collect();
        t.style(styles);
        let targets = rows.clone();
        let snapshot = self.s.snapshot.clone();
        t.branch_hit(move |i| {
            let idx = targets.get(i)?.action.strip_prefix("ref:")?.parse::<usize>().ok()?;
            let rf = snapshot.refs.get(idx)?;
            matches!(rf.kind, RefKind::Local | RefKind::Remote).then(|| rf.qualified())
        });
        let labels = rows.clone();
        t.load(
            rows.len(),
            Some(tree),
            move |i| labels[i].title.clone(),
            move |i, r, on| {
                let n = &rows[i];
                let w = r.size.width;
                let h = r.size.height;
                let workspace_item = matches!(n.action.as_str(), "history" | "status" | "search");
                let active_ws = n.active && workspace_item;
                if on && !active_ws && !n.header {
                    round(rect(2., 2., (w - 6.).max(0.), (h - 4.).max(0.)), 8., p.select);
                }
                let text_col = if active_ws {
                    0xffffff
                } else if n.header {
                    p.muted
                } else {
                    p.fg
                };
                let current_branch = !workspace_item && n.badge.ends_with('✓');
                let icon_col = if active_ws {
                    0xffffff
                } else if workspace_item || current_branch {
                    p.blue
                } else {
                    p.muted
                };
                let mut x = if n.header { 6. } else { 8. };
                if !n.glyph.is_empty() {
                    let sz = if workspace_item { 16. } else { 14. };
                    symbol(&n.glyph, rect(x, (h - sz) / 2., sz, sz), icon_col);
                    x += sz + 8.;
                }
                let bw = if n.badge.is_empty() {
                    0.
                } else if workspace_item {
                    (12. + n.badge.chars().count() as f64 * 6.5).max(20.)
                } else {
                    (8. + n.badge.chars().count() as f64 * 7.2).max(16.)
                };
                let title_font =
                    if n.header { font(12., true) } else { font(13., active_ws || current_branch) };
                print(rect(x, 0., (w - x - bw - 10.).max(0.), h), &n.title, &title_font, text_col, 0);
                if bw > 0. {
                    if workspace_item {
                        let tag = rect(w - bw - 10., (h - 18.) / 2., bw, 18.);
                        if active_ws {
                            round_alpha(tag, 9., 0xffffff, 0.24);
                            print(tag, &n.badge, &font(11., true), 0xffffff, 1);
                        } else {
                            round(tag, 9., p.soft);
                            print(tag, &n.badge, &font(11., true), p.muted, 1);
                        }
                    } else {
                        print(
                            rect(w - bw - 10., 0., bw, h),
                            &n.badge,
                            &font(11.5, true),
                            if current_branch { p.blue } else { p.muted },
                            2,
                        );
                    }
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

        // Bottom sidebar live reference filter (docs/design/workspace.js finder('navQ')).
        let box_r = rect(10., parent.h() - 34., (parent.w() - 20.).max(60.), 26.);
        let search_frame = canvas(
            box_r,
            Rc::new(move |r, _| {
                round_alpha(r, 9., p.paper, if p.material == Material::Solid { 1.0 } else { 0.65 });
                stroke_round(
                    rect(0.5, 0.5, r.size.width - 1., r.size.height - 1.),
                    9.,
                    1.,
                    p.line,
                    1.0,
                );
                symbol("magnifyingglass", rect(8., (r.size.height - 13.) / 2., 13., 13.), p.muted);
            }),
        );
        search_frame.resize(FLEX_W | BOTTOM);
        parent.add(&search_frame);
        let clear_w = if self.s.nav_filter.is_empty() { 0. } else { 22. };
        let nav_field = input(
            &search_frame,
            rect(25., 3., (box_r.size.width - 31. - clear_w).max(30.), 20.),
            &self.s.nav_filter,
            "筛选分支、标签…",
            "navFilter",
            true,
        );
        set!(nav_field, setBordered: false);
        set!(nav_field, setBezeled: false);
        set!(nav_field, setDrawsBackground: false);
        set!(nav_field, setTextColor: &*color(p.fg));
        let cell: Obj = send!(nav_field, cell);
        set!(cell, setSearchButtonCell: Option::<&objc2::runtime::AnyObject>::None);
        nav_field.resize(FLEX_W);
        self.layout.keep("navFilter", nav_field);
        if !self.s.nav_filter.is_empty() {
            let clr = flat(&search_frame, rect(box_r.size.width - 22., 2., 20., 22.), "×", "clearNav");
            clr.resize(RIGHT);
            clr.tip("清除筛选");
        }
    }
    fn log_view(&mut self, top: &Obj) {
        let p = self.pal;
        let bar_h = if self.log_row_height() <= 29. { 36. } else { 40. };
        let bar = p.surface(top, rect(0., 0., top.w(), bar_h), p.paper, FLEX_W);
        let cy = ((bar_h - 24.) / 2.).round();
        let query = &self.s.query;
        let deep = self.s.log_start > 0;
        let compact = bar.w() < 820. && (deep || query.path.is_some());
        let mut right = bar.w() - 10.;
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
            let r = rect(right, cy, w, 24.);
            let control =
                if key == "jump" { flat(&bar, r, title, key) } else { button(&bar, r, title, key) };
            control.resize(RIGHT);
            control.tip(label);
            set!(control,setAccessibilityLabel:&*ns(label));
            self.layout.keep(key, control);
            right -= 4.;
        }
        if self.page == Page::Search {
            let buttons = ["提交说明", "作者", "文件路径", "代码变化"];
            let kinds = if self.git() { &buttons[..] } else { &buttons[..3] };
            let which = popup(&bar, rect(12., cy, 130., 24.), kinds, query.field, "searchType");
            self.layout.keep("searchType", which);
            let field_width = (right - 228.).clamp(90., 445.);
            let field = input(
                &bar,
                rect(150., cy, field_width, 24.),
                &query.search,
                "搜索提交",
                "findQuery",
                true,
            );
            self.layout.keep("findQuery", field);
            let cancel = cancel_button(
                &bar,
                rect(156. + field_width, cy, 64., 24.),
                "cancelSearch",
                "退出搜索并返回（Esc）",
            );
            self.layout.keep("cancelSearch", cancel);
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
                110.
            } else {
                150.
            };
            let pick = popup(&bar, rect(10., cy, width, 24.), &names, idx, "branchFilter");
            self.layout.keep("branchFilter", pick);
            let mut x = 10. + width + 8.;
            if self.git() {
                let remote_w = if compact { 112. } else { 132. };
                self.layout.keep(
                    "withRemote",
                    check(
                        &bar,
                        rect(x, cy + 1., remote_w, 22.),
                        "显示远程分支",
                        query.all_remotes,
                        "withRemote",
                    ),
                );
                let order_w = if compact { 82. } else { 94. };
                self.layout.keep(
                    "order",
                    popup(
                        &bar,
                        rect(x + remote_w + 4., cy, order_w, 24.),
                        &["日期顺序", "拓扑顺序"],
                        usize::from(!query.date_order),
                        "order",
                    ),
                );
                x += remote_w + order_w + 12.;
            }
            if let Some(path) = &query.path {
                let width = (right - x - 4.).clamp(31., 260.);
                let title = if width < 78. { "×".into() } else { format!("× {}", path.display()) };
                let b = button(&bar, rect(x, cy, width, 24.), &title, "endFileLog");
                let label = format!("清除文件筛选 · {}", path.display());
                b.tip(&label);
                set!(b,setAccessibilityLabel:&*ns(&label));
                self.layout.keep("endFileLog", b)
            }
        }
        line(&bar, 0., bar_h - 1., bar.w(), 1., p.line, FLEX_W);
        let rows = self.s.rows.clone();
        let columns =
            Rc::new(std::cell::Cell::new(super::history_header::Columns::stored(&rows, &self.cfg)));
        let row_h = self.log_row_height();
        let head_h = 27.;
        let t = Table::new_transparent(
            top,
            rect(0., bar_h + head_h, top.w(), (top.h() - bar_h - head_h).max(40.)),
            "log",
            row_h,
            false,
            true,
        );
        t.scroll.resize(FILL);
        let header = super::history_header::install(top, bar_h, &t.view, columns.clone(), p);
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
        let current_branch = self.s.snapshot.branch.clone();
        let remote_names: Vec<String> =
            self.s.snapshot.remotes.iter().map(|(name, _)| format!("{name}/")).collect();
        let changed_count = self.s.snapshot.files.iter().filter(|f| f.work != '!').count();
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
                let h = r.size.height;
                if on {
                    p.highlight(r, p.select)
                } else if i % 2 == 1 && i < count {
                    fill_alpha(r, p.row_alt(), p.content_opacity())
                }
                if i == count {
                    print(r, "载入更多提交…", &font(12.5, false), p.blue, 1);
                    return;
                }
                if i < skip {
                    let cy = h / 2.;
                    dash_line(pt(24., cy + 4.), pt(24., h), 2.0, p.hint);
                    oval(24., cy, 5.2, p.paper);
                    stroke_round(rect(19.5, cy - 4.5, 9., 9.), 4.5, 1.6, p.hint, 1.0);
                    let [graph_width, author_x, _, _, _] = columns.get().positions(r.size.width + 16.);
                    let text_x = graph_width + 10.;
                    print(
                        rect(text_x, 0., (author_x - text_x - 42.).max(60.), h),
                        "未提交的更改",
                        &font(13., true),
                        if on { p.fg } else { p.muted },
                        0,
                    );
                    if changed_count > 0 {
                        let badge = changed_count.to_string();
                        let bw = (12. + badge.len() as f64 * 6.).max(20.);
                        let br = rect(text_x + 86., (h - 18.) / 2., bw, 18.);
                        round(br, 9., p.soft);
                        print(br, &badge, &font(11., true), p.muted, 1);
                    }
                    return;
                }
                if skip != 0 && i == skip {
                    dash_line(pt(24., 0.), pt(24., h / 2. - 4.), 2.0, p.hint);
                }
                draw_log_row(
                    &m[i - skip],
                    r,
                    on,
                    p,
                    columns.get(),
                    (&head, &current_branch, &ahead, &remote_names),
                    show_tags,
                )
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
    (head, current_branch, ahead, remotes): (&str, &str, &str, &[String]),
    show_tags: bool,
) {
    let h = r.size.height;
    let w = r.size.width;
    let c = &row.commit;
    let graph = &row.graph;
    let palette = [0x0079e9, 0x13a07b, 0x965bdf, 0xe38328, 0xdb5493, 0x4684a8];
    let col = |i: usize| palette[i % palette.len()];
    let [gw, author_x, date_x, sha_x, end] = columns.positions(w + 16.);
    let step = columns.step(gw);
    let x = |i: usize| 24. + (i as f64) * step;
    for e in &graph.edges {
        if x(e.from) > gw - 6. || x(e.to) > gw - 6. {
            continue;
        }
        let a = if e.upper { 0. } else { h / 2. };
        curve(pt(x(e.from), a), pt(x(e.to), a + h / 2.), 2.0, col(e.color));
    }
    let current = c.oid == head;
    let cx = x(graph.column).min(gw - 8.);
    let cy = h / 2.;
    let node_col = col(graph.color);
    let ring = if on { p.select } else { p.paper };
    if on || current {
        oval(cx, cy, 6.2, ring);
        oval(cx, cy, 5.2, node_col);
        oval(cx, cy, 2.2, 0xffffff);
    } else {
        oval(cx, cy, 5.2, ring);
        oval(cx, cy, 4.1, node_col);
    }
    let fg = p.fg;
    let muted = p.muted;
    let mut offset = gw + 10.;
    for (i, name) in
        c.refs.iter().filter(|name| show_tags || !name.starts_with("tag: ")).take(3).enumerate()
    {
        let is_tag = name.starts_with("tag: ");
        let display = name.strip_prefix("tag: ").unwrap_or(name);
        let is_remote = !is_tag && remotes.iter().any(|prefix| display.starts_with(prefix.as_str()));
        let is_head_branch = current && !is_tag && !is_remote && (display == current_branch || i == 0);
        let badge_w = if is_head_branch && !ahead.is_empty() { 26. } else { 0. };
        let pill_font = font(11.5, is_head_branch);
        let measured: NSSize = send!(ns(display), sizeWithAttributes: &*attributes(&pill_font, p.fg));
        let width =
            (measured.width.ceil() + 26. + badge_w).min(176.).min((author_x - 36. - offset).max(0.));
        if width < 34. {
            break;
        }
        let pill_h = 19.;
        let py = ((h - pill_h) / 2.).round();
        let b = rect(offset, py, width, pill_h);
        if is_head_branch {
            round(b, 5., p.accent);
            symbol("arrow.triangle.branch", rect(offset + 5., py + 4., 11., 11.), 0xffffff);
            print(
                rect(offset + 19., py, width - 22. - badge_w, pill_h),
                display,
                &font(11.5, true),
                0xffffff,
                0,
            );
            if badge_w > 0. {
                print(
                    rect(offset + width - badge_w - 2., py, badge_w, pill_h),
                    ahead,
                    &font(10.5, true),
                    0xffffff,
                    2,
                );
            }
        } else {
            let tint = if is_tag {
                0xb67718
            } else if is_remote {
                p.blue
            } else {
                node_col
            };
            round_alpha(b, 5., tint, if p.dark { 0.22 } else { 0.11 });
            stroke_round(b, 5., 1., tint, if p.dark { 0.36 } else { 0.24 });
            let icon_sf = if is_tag {
                "tag"
            } else if is_remote {
                "cloud"
            } else {
                "arrow.triangle.branch"
            };
            symbol(icon_sf, rect(offset + 5., py + 4., 11., 11.), tint);
            print(rect(offset + 19., py, width - 22., pill_h), display, &font(11.5, false), tint, 0);
        }
        offset += width + 6.;
    }
    print(
        rect(offset, 0., (author_x - 8. - offset).max(0.), h),
        &c.description,
        &font(13., on || current),
        fg,
        0,
    );
    let av_sz = (h - 10.).clamp(18., 21.);
    if author_x + av_sz + 14. < date_x {
        draw_avatar(rect(author_x + 10., (h - av_sz) / 2., av_sz, av_sz), &c.author, &c.email, p);
        print(
            rect(author_x + 16. + av_sz, 0., (date_x - author_x - 22. - av_sz).max(0.), h),
            &c.author,
            &font(12., false),
            muted,
            0,
        );
    }
    print(
        rect(date_x + 10., 0., (sha_x - date_x - 14.).max(0.), h),
        &c.date,
        &font(12., false),
        muted,
        0,
    );
    let chars = (((end - sha_x - 12.) / 7.5).floor() as usize).max(7);
    let id = c.oid.get(..chars).unwrap_or(&c.oid);
    print(rect(sha_x + 10., 0., (end - sha_x - 12.).max(0.), h), id, &mono(12.), muted, 0);
}
