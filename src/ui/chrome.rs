use super::{app::*, art::*, menu, native::*, table::Table, tasks::Slot};
use std::{collections::HashMap, rc::Rc};

enum ToolbarArea {
    Browser(bool),
    Action,
    Utility,
}
fn icon_tool(
    parent: &Obj,
    x: f64,
    content: (&'static str, &'static str, &str),
    area: ToolbarArea,
    enabled: bool,
    count: usize,
    p: Palette,
) -> Obj {
    let (sf, title, key) = content;
    let (w, active, primary, right) = match area {
        ToolbarArea::Browser(selected) => (70., selected, false, false),
        ToolbarArea::Action => (55., false, true, false),
        ToolbarArea::Utility => (55., false, false, true),
    };
    let h = parent.h() - 1.;
    let v = canvas(
        rect(x, 0., w, h),
        Rc::new(move |r, _| {
            let center = r.size.width / 2.;
            let icon = if !enabled {
                if p.dark { 0x57657a } else { 0x99a5b7 }
            } else if primary || active {
                p.blue
            } else {
                p.muted
            };
            let label = if !enabled {
                p.muted
            } else if active {
                p.blue
            } else {
                p.fg
            };
            let x = center - 10.;
            if sf == "desktopcomputer" {
                path(
                    &[
                        (x + 0.5, 13.5),
                        (x + 19.5, 13.5),
                        (x + 19.5, 27.5),
                        (x + 0.5, 27.5),
                        (x + 0.5, 13.5),
                    ],
                    1.,
                    icon,
                );
                path(&[(x + 0.5, 25.5), (x + 19.5, 25.5)], 1., icon);
                path(&[(center, 28.), (center, 30.5)], 1., icon);
                path(&[(x + 5., 30.5), (x + 15., 30.5)], 1., icon);
            } else if sf == "square.and.arrow.down" {
                path(&[(x + 1.5, 21.), (x + 1.5, 29.5), (x + 18.5, 29.5), (x + 18.5, 21.)], 1., icon);
                path(&[(center, 13.), (center, 25.)], 1., icon);
                path(&[(center - 3.5, 21.), (center, 25.), (center + 3.5, 21.)], 1., icon);
            } else if sf == "folder" {
                path(
                    &[
                        (x + 0.5, 27.5),
                        (x + 0.5, 15.5),
                        (x + 8., 15.5),
                        (x + 10., 18.),
                        (x + 17., 18.),
                        (x + 17., 20.),
                    ],
                    1.,
                    icon,
                );
                path(
                    &[
                        (x + 0.5, 27.5),
                        (x + 4., 19.5),
                        (x + 20.5, 19.5),
                        (x + 17., 27.5),
                        (x + 0.5, 27.5),
                    ],
                    1.,
                    icon,
                );
            } else if sf == "plus.circle" || sf == "arrow.up.circle" || sf == "arrow.down.circle" {
                oval(center, 22., 10., icon);
                oval(center, 22., 9., p.bar);
                path(&[(center, 17.5), (center, 26.5)], 1., icon);
                if sf == "plus.circle" {
                    path(&[(center - 4.5, 22.), (center + 4.5, 22.)], 1., icon);
                } else {
                    let up = sf == "arrow.up.circle";
                    let y = if up { 17.5 } else { 26.5 };
                    let end = y + if up { 4. } else { -4. };
                    path(&[(center - 4., end), (center, y), (center + 4., end)], 1., icon);
                }
            } else if sf == "arrow.down.circle.dotted" || sf == "arrow.uturn.backward" {
                let dashed = sf == "arrow.down.circle.dotted";
                let rad = std::f64::consts::TAU / 40.;
                let circle = |n: i32| {
                    (center + (n as f64 * rad).cos() * 9.5, 22. + (n as f64 * rad).sin() * 9.5)
                };
                if dashed {
                    for i in 0..10 {
                        path(&[circle(i * 4), circle(i * 4 + 1), circle(i * 4 + 2)], 1., icon)
                    }
                    path(&[(center, 17.5), (center, 26.5)], 1., icon);
                    path(&[(center - 4., 22.5), (center, 26.5), (center + 4., 22.5)], 1., icon)
                } else {
                    let arc = (5..=35).map(circle).collect::<Vec<_>>();
                    path(&arc, 1., icon);
                    path(&[(center + 2., 28.5), (center + 7., 28.5), (center + 7., 33.)], 1., icon);
                    oval(center + 7., 15., 2.5, if enabled { 0xe64b39 } else { 0xf7b0a4 });
                }
            } else if sf == "tray.full" {
                path(
                    &[
                        (x + 0.5, 14.5),
                        (x + 19.5, 14.5),
                        (x + 19.5, 29.5),
                        (x + 0.5, 29.5),
                        (x + 0.5, 14.5),
                    ],
                    1.,
                    icon,
                );
                for (dx, dy) in [(5., 23.), (14.5, 23.), (10., 18.)] {
                    oval(x + dx, dy, 2.5, icon);
                    oval(x + dx, dy, 1.5, p.bar);
                }
            } else if sf == "point.3.connected.trianglepath.dotted" {
                path(&[(x + 2., 14.), (x + 2., 30.), (x + 18., 14.), (x + 18., 30.)], 1., icon);
                for dx in [2., 18.] {
                    for y in [14., 30.] {
                        oval(x + dx, y, 2.65, icon);
                        oval(x + dx, y, 1.55, p.bar)
                    }
                }
            } else if sf == "branch" || sf == "merge" {
                let flip = sf == "merge";
                let point = |dx: f64, y: f64| pt(x + dx, if flip { 44. - y } else { y });
                curve(point(5., 14.), point(5., 30.), 1., icon);
                let third = if flip { point(16., 14.) } else { point(16., 24.) };
                if flip {
                    curve(third, point(11., 24.), 1., icon);
                    path(&[(x + 15., 20.), (x + 11., 20.), (x + 11., 24.)], 1., icon)
                } else {
                    curve(point(5., 14.), third, 1., icon)
                }
                for xy in [point(5., 14.), point(5., 30.), third] {
                    oval(xy.x, xy.y, 2.5, icon);
                    oval(xy.x, xy.y, 1.4, p.bar);
                }
            } else {
                symbol(sf, rect(x, 12., 20., 20.), icon)
            }
            print(rect(0., 37., r.size.width, 18.), title, &font(12., false), label, 1);
            if count > 0 {
                let t = count.to_string();
                let bw = 13. + (t.len() as f64 * 4.);
                let b = rect(center + 5., 6., bw, 13.);
                round(b, 4., if p.dark { 0x2874d0 } else { 0x0649a3 });
                print(b, &t, &font(10., true), 0xffffff, 1);
            }
            if active {
                fill(rect(0., h - 2., r.size.width, 2.), p.blue)
            }
        }),
    );
    if right {
        v.resize(RIGHT)
    }
    parent.add(&v);
    let b = overlay(&v, v.bounds(), title, key);
    b.enable(enabled);
    if count > 0 {
        let note = format!("{title}，{count} 项");
        set!(b,setAccessibilityLabel:&*ns(&note));
        b.tip(&note);
    }
    b
}
impl App {
    pub fn capture_fields(&mut self) {
        let l = &self.layout;
        if let Some(d) = l.get("draft") {
            self.s.draft = contents(d);
        }
        if let Some(c) = l.get("commitPush") {
            self.s.push = c.on()
        }
        if let Some(filter) = l.get("filter") {
            self.s.filter = filter.value()
        }
        if let Some(search) = l.get("homeSearch") {
            self.search = search.value()
        }
        if let Some(find) = l.get("findQuery") {
            self.s.query.search = find.value();
        }
        if let Some(dir) = l.get("dir") {
            self.form.dir = dir.value();
            self.form.name = l.val("name");
            if let Some(url) = l.get("url") {
                self.form.url = url.value()
            }
            if let Some(kind) = l.get("kind") {
                self.form.kind = kind.picked()
            }
            if let Some(account) = l.get("cloneAccount") {
                self.form.account = account
                    .picked()
                    .checked_sub(1)
                    .and_then(|i| self.cfg.accounts.get(i))
                    .map(|a| a.id())
                    .unwrap_or_default();
            }
            if l.get("openCreated").is_some() {
                self.form.open = l.checked("openCreated");
            }
            if l.get("initialBranch").is_some() {
                self.form.branch = l.val("initialBranch").trim().into();
                self.form.bare = l.checked("bareInit");
                self.form.readme = l.checked("readme");
                self.form.ignore = l.checked("gitignore");
            }
            if l.get("cloneBranch").is_some() {
                self.form.branch = l.val("cloneBranch").trim().into();
                self.form.no_checkout = l.checked("noCheckout");
                if l.get("cloneDepth").is_some() {
                    self.form.depth = l.val("cloneDepth").trim().into();
                    self.form.recursive = l.checked("submodules");
                    self.form.single = l.checked("single");
                    self.form.skip_lfs = l.checked("skipLfs");
                    self.form.bare = l.checked("bare");
                }
            }
        }
        if let Some(t) = l.tables.get("nav") {
            for (id, n) in self.nav.iter().enumerate() {
                if n.header && t.expandable(id) {
                    if t.expanded(id) {
                        self.s.collapsed.remove(&n.title);
                    } else {
                        self.s.collapsed.insert(n.title.clone());
                    }
                }
            }
        }
    }
    pub fn rebuild(&mut self) {
        let focus_find = self.page == Page::Search && !self.layout.fields.contains_key("findQuery");
        if self.page.repository() {
            self.s.page = self.page;
        }
        self.needs_redraw = false;
        self.selection_dirty = false;
        self.layout.save(&mut self.cfg);
        let mut positions = HashMap::new();
        let focus: Option<Obj> = send!(self.window, firstResponder);
        let mut previous_key = None;
        for (key, v) in &self.layout.tables {
            if !self.reset_scroll {
                positions.insert(key.clone(), v.origin());
            }
            if focus.as_ref().is_some_and(|x| std::ptr::eq(&**x, &*v.view)) {
                previous_key = Some(key.clone())
            }
        }
        let mut field_cursor = None;
        for (key, obj) in &self.layout.fields {
            let text_input: bool = send!(obj,respondsToSelector:objc2::sel!(currentEditor));
            if text_input {
                let edit: Option<Obj> = send!(obj, currentEditor);
                if let Some(edit) = edit
                    && focus.as_ref().is_some_and(|f| std::ptr::eq(&**f, &*edit))
                {
                    let range: objc2_foundation::NSRange = send!(edit, selectedRange);
                    field_cursor = Some((key.clone(), range));
                    break;
                }
            }
        }
        let mut caret = None;
        if let (Some(editor), Some(f)) = (self.layout.get("draft"), &focus)
            && std::ptr::eq(&**editor, &**f)
        {
            let range: objc2_foundation::NSRange = send!(editor, selectedRange);
            caret = Some(range);
        }
        let old = std::mem::take(&mut self.layout);
        self.file_sets.clear();
        let before: Obj = send!(self.window, contentView);
        let root = panel(before.bounds(), self.pal.paper);
        root.resize(FILL);
        drag_target(&root);
        let name = self
            .cfg
            .current
            .as_ref()
            .map(|p| format!("{}  —  Gitaa", self.cfg.title(p)))
            .unwrap_or_else(|| "Gitaa".into());
        set!(self.window,setTitle:&*ns(&name));
        self.tabs(&root);
        self.toolbar(&root);
        let content = child(&root, rect(0., 84., root.w(), root.h() - 84.), self.pal.paper, FILL);
        if self.page.repository() {
            self.workspace(&content)
        } else if matches!(self.page, Page::Local | Page::Remote) {
            self.browser(&content)
        } else {
            self.form_view(&content)
        }
        if let Some(task) =
            self.tasks.active().filter(|t| t.slot == Slot::Write || t.since.elapsed().as_millis() > 350)
        {
            let label = format!("{} …", task.title);
            self.note_bar(&root, &label, true);
        } else if !self.notice.is_empty() {
            self.note_bar(&root, &self.notice, false)
        }
        set!(self.window,setContentView:&*root);
        // Keep line selections through unrelated asynchronous updates. A new
        // patch, even for the same path, must start with an empty selection.
        if !self.reset_scroll
            && let Some(previous) = &old.rendered_diff
            && let Some(next) = &self.layout.rendered_diff
            && std::rc::Rc::ptr_eq(previous, next)
            && let Some(t) = self.layout.tables.get("diff")
        {
            t.select(&old.selected("diff"), false);
        }
        drop(old);
        set!(root, layoutSubtreeIfNeeded);
        if self.s.initialized {
            for key in self.layout.tables.keys() {
                let data_ready = match key.as_str() {
                    "log" => !self.s.rows.is_empty(),
                    "diff" => !self.s.patch.lines.is_empty(),
                    "revisionFiles" => !self.s.detail.files.is_empty(),
                    _ => true,
                };
                if data_ready && let Some((x, y)) = self.s.scroll.remove(key) {
                    positions.insert(key.clone(), pt(x, y));
                }
            }
        }
        for (key, point) in positions {
            if let Some(t) = self.layout.tables.get(&key)
                && !(self.s.manual_focus && key == "log")
            {
                t.restore(point)
            }
        }
        if let Some(t) = self.layout.tables.get("log") {
            let previous = self.s.last_log_height;
            self.s.last_log_height = t.scroll.h();
            if previous > self.s.last_log_height
                && let Some(&row) = t.selected().first()
            {
                let y = row as f64 * 19.;
                let top = t.origin().y;
                if y >= top && y < top + previous {
                    set!(t.view,scrollRowToVisible:row as isize)
                }
            }
        }
        if focus_find && let Some(query) = self.layout.get("findQuery") {
            set!(query,selectText:Option::<&objc2::runtime::AnyObject>::None)
        } else if let Some(range) = caret
            && let Some(e) = self.layout.get("draft")
        {
            let _: bool = send!(self.window,makeFirstResponder:&**e);
            if range.location.saturating_add(range.length) <= self.s.draft.encode_utf16().count() {
                set!(e,setSelectedRange:range)
            }
        } else if let Some((key, range)) = field_cursor
            && let Some(field) = self.layout.get(&key)
        {
            let _: bool = send!(self.window,makeFirstResponder:&**field);
            let edit: Option<Obj> = send!(field, currentEditor);
            if let Some(edit) = edit
                && range.location.saturating_add(range.length) <= field.value().encode_utf16().count()
            {
                set!(edit,setSelectedRange:range)
            }
        } else if let Some(k) = previous_key
            && let Some(table) = self.layout.tables.get(&k)
        {
            let _: bool = send!(self.window,makeFirstResponder:&*table.view);
        }
        self.s.manual_focus = false;
        self.reset_scroll = false;
    }
    fn note_bar(&self, parent: &Obj, s: &str, cancel: bool) {
        let w = parent.w().min(600.) - 20.;
        let b = child(
            parent,
            rect(parent.w() - w - 9., parent.h() - 36., w, 30.),
            self.pal.top,
            RIGHT | BOTTOM,
        );
        let label = text(&b, rect(10., 6., w - 90., 18.), s, 12., 0xffffff, false);
        label.tip(s);
        overlay(&b, rect(0., 0., w - 84., 30.), "查看命令历史", "commands");
        button(
            &b,
            rect(w - 78., 3., 74., 24.),
            if cancel { "取消" } else { "关闭" },
            if cancel { "cancelJob" } else { "dismiss" },
        );
    }
    fn tabs(&mut self, root: &Obj) {
        let p = self.pal;
        let strip = child(root, rect(0., 0., root.w(), 24.), p.top, FLEX_W);
        let total = self.cfg.open.len() + usize::from(self.new_tab || self.cfg.open.is_empty());
        let selected = self
            .cfg
            .current
            .as_ref()
            .and_then(|p| self.cfg.open.iter().position(|c| c == p))
            .unwrap_or(self.cfg.open.len());
        let visible = ((strip.w() - 114.) / 110.).floor().max(1.) as usize;
        if selected < self.tab_offset {
            self.tab_offset = selected;
        }
        if selected >= self.tab_offset + visible {
            self.tab_offset = selected + 1 - visible;
        }
        self.tab_offset = self.tab_offset.min(total.saturating_sub(visible));
        let max_width = ((strip.w() - 114.) / (total.min(visible) as f64)).floor();
        let mut x = 10.;
        for i in self.tab_offset..total.min(self.tab_offset + visible) {
            let path = self.cfg.open.get(i);
            let mut title = path.map(|d| self.cfg.title(d)).unwrap_or_else(|| "新标签页".into());
            if let Some(folder) = path
                && self.cfg.open.iter().any(|other| other != folder && self.cfg.title(other) == title)
            {
                let parent = folder.parent().map(gitaa::config::repo_name).unwrap_or_default();
                title = format!("{title}  ·  {parent}");
            }
            let width = (title.chars().map(|ch| if ch.is_ascii() { 7. } else { 14. }).sum::<f64>()
                + 47.)
                .clamp(200., 344.)
                .min(max_width);
            let tab = child(
                &strip,
                rect(x, 0., width - 1., 24.),
                if i == selected { p.bar } else { p.top },
                0,
            );
            let color = if i == selected { p.fg } else { 0xffffff };
            text(&tab, rect(9., 4., width - 34., 18.), &title, 13., color, false);
            let b = overlay(&tab, rect(0., 0., width - 23., 24.), &title, &format!("tab:{i}"));
            if let Some(path) = path {
                let session = if i == selected { Some(&self.s) } else { self.sessions.get(path) };
                let branch = session.map(|s| s.snapshot.branch.as_str()).unwrap_or_default();
                let kind = if path.join(".hg").is_dir() { "Mercurial" } else { "Git" };
                b.tip(&format!("{title}    {kind}    {branch}\n{}", path.display()));
                let mut entries = vec![
                    ("重命名…", "tabName"),
                    ("复制仓库路径", "tabCopy"),
                    ("在访达中显示", "tabFinder"),
                    ("打开终端", "tabTerminal"),
                ];
                if i > 0 {
                    entries.push(("向左移动", "tabLeft"))
                }
                if i + 1 < self.cfg.open.len() {
                    entries.push(("向右移动", "tabRight"))
                }
                if self.cfg.open.len() > 1 {
                    entries.push(("关闭其他标签页", "tabOnly"))
                }
                if i + 1 < self.cfg.open.len() {
                    entries.push(("关闭右侧标签页", "tabCloseRight"))
                }
                entries.push(("关闭", "close"));
                let ids = entries.iter().map(|(s, k)| (*s, format!("{k}:{i}"))).collect::<Vec<_>>();
                let options =
                    menu::context(&ids.iter().map(|(s, k)| (*s, k.as_str())).collect::<Vec<_>>());
                set!(b,setMenu:&*options)
            }
            let close = text(&tab, rect(width - 20., 1., 17., 20.), "×", 17., color, false);
            set!(close,setAlignment:1isize);
            overlay(&tab, rect(width - 24., 0., 23., 24.), "关闭标签页", &format!("close:{i}"));
            x += width;
        }
        for (left, s, w, key, title) in [
            (x, "＋", 26., "home", "新建标签页"),
            (x + 28., "⌄", 26., "tabs", "所有标签页"),
            (strip.w() - 36., "☰", 32., "appmenu", "操作菜单"),
        ] {
            let t = text(&strip, rect(left, 0., w, 23.), s, 17., 0xffffff, false);
            set!(t,setAlignment:1isize);
            let b = overlay(&strip, rect(left, 0., w, 24.), title, key);
            if key == "tabs" && self.cfg.open.is_empty() {
                b.enable(false);
            }
            if key == "appmenu" {
                b.resize(RIGHT);
                t.resize(RIGHT)
            }
            self.layout.keep(key, b);
        }
    }
    fn toolbar(&mut self, root: &Obj) {
        let p = self.pal;
        let bar = child(root, rect(0., 24., root.w(), 60.), p.bar, FLEX_W);
        line(&bar, 0., 59., bar.w(), 1., p.line, FLEX_W);
        if self.page.repository() {
            let state = &self.s.snapshot;
            let hg = !self.git();
            let writable =
                self.repo.as_ref().is_some_and(|r| !r.bare) && !self.tasks.busy(&self.root());
            let count = state.files.iter().filter(|f| f.work != '!').count();
            for (x, sf, label, key, badge, enabled) in [
                (0., "plus.circle", "提交", "status", count, writable),
                (82., "arrow.down.circle", "拉取", "pull", state.behind, writable),
                (137., "arrow.up.circle", "推送", "push", state.ahead, true),
                (
                    192.,
                    "arrow.down.circle.dotted",
                    if hg { "更新" } else { "抓取" },
                    if hg { "checkout" } else { "fetch" },
                    0,
                    true,
                ),
                (272., "branch", "分支", "branch", 0, self.enabled("branch")),
                (327., "merge", "合并", "merge", 0, writable),
                (407., "tray.full", "贮藏", "stash", 0, count != 0 && writable),
                (487., "arrow.uturn.backward", "丢弃", "discard", 0, count != 0 && writable),
                (542., "tag", "标签", "tag", 0, self.enabled("tag")),
            ] {
                let b = icon_tool(&bar, x, (sf, label, key), ToolbarArea::Action, enabled, badge, p);
                self.layout.keep(key, b);
            }
            for (i, (sf, label, key)) in [
                ("gearshape", "设置", "repoSettings"),
                ("folder", "访达", "finder"),
                ("terminal", "终端", "terminal"),
                ("globe", "远程", "web"),
                (
                    "point.3.connected.trianglepath.dotted",
                    if hg { "Hg Flow" } else { "Git Flow" },
                    "flow",
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let b = icon_tool(
                    &bar,
                    bar.w() - 70. - i as f64 * 55.,
                    (sf, label, key),
                    ToolbarArea::Utility,
                    key != "flow" || writable,
                    0,
                    p,
                );
                self.layout.keep(key, b);
            }
        } else {
            for (x, sf, title, key, page) in [
                (0., "desktopcomputer", "本地", "home", Page::Local),
                (70., "cloud", "远程", "remote", Page::Remote),
                (210., "square.and.arrow.down", "克隆", "clone", Page::Clone),
                (280., "folder", "添加", "add", Page::Add),
                (350., "plus", "创建", "create", Page::Create),
            ] {
                let b = icon_tool(
                    &bar,
                    x,
                    (sf, title, key),
                    ToolbarArea::Browser(self.page == page),
                    true,
                    0,
                    p,
                );
                self.layout.keep(key, b);
            }
            line(&bar, 174., 9., 1., 42., p.line, 0);
        }
    }
}

impl App {
    fn browser(&mut self, parent: &Obj) {
        let p = self.pal;
        let local = self.page == Page::Local;
        let w = parent.w();
        let h = parent.h();
        text(
            parent,
            rect(48., 50., 560., 58.),
            if local { "本地仓库" } else { "远程仓库" },
            39.,
            p.fg,
            false,
        );
        let search =
            browser_field(parent, rect(49., 111., 423., 30.), &self.search, ("搜索", "homeSearch"), p);
        self.layout.keep("homeSearch", search);
        if local {
            if !self.cfg.groups.is_empty() {
                let mut names = vec!["全部分组", "未分组"];
                names.extend(self.cfg.groups.iter().map(String::as_str));
                let picked = names.iter().position(|x| *x == self.group).unwrap_or(0);
                self.layout
                    .keep("group", popup(parent, rect(483., 111., 211., 29.), &names, picked, "group"));
                button(parent, rect(702., 111., 86., 29.), "管理分组…", "groupEdit");
            }
        } else {
            let mut accounts = self.cfg.accounts.iter().map(|a| a.id()).collect::<Vec<_>>();
            if accounts.is_empty() {
                accounts.push("尚未添加账户".into());
            }
            self.layout.keep(
                "account",
                popup(
                    parent,
                    rect(480., 110., 291., 30.),
                    &accounts.iter().map(|s| s.as_str()).collect::<Vec<_>>(),
                    self.account,
                    "account",
                ),
            );
            button(parent, rect(778., 111., 82., 29.), "账户…", "accounts");
            if let Some(a) = self.cfg.accounts.get(self.account) {
                let scope = self.browse_scope(a);
                let title = format!(
                    "浏览{}    {}    ▾",
                    super::hosting::scope_label(a),
                    if scope.is_empty() { "选择范围" } else { &scope }
                );
                let control = button(parent, rect(480., 73., 380., 28.), &title, "browseScope");
                control.tip(&title);
                self.layout.keep("browseScope", control);
            }
        }
        let find = self.search.to_lowercase();
        self.bookmark_ids.clear();
        let mut rows = vec![];
        if local {
            if self.cfg.bookmarks.len() > 1 {
                let sort = popup(
                    parent,
                    rect(w - 174., 112., 125., 28.),
                    &["按名称排序", "最近使用", "自定义顺序"],
                    self.cfg.bookmark_sort.min(2),
                    "bookmarkSort",
                );
                sort.resize(RIGHT);
                self.layout.keep("bookmarkSort", sort);
            }
            let mut bookmarks = self.cfg.bookmarks.iter().enumerate().collect::<Vec<_>>();
            match self.cfg.bookmark_sort {
                0 => bookmarks.sort_by_cached_key(|(_, b)| b.label.to_lowercase()),
                1 => bookmarks.sort_by_key(|(_, b)| {
                    self.cfg.recent.iter().position(|p| *p == b.root).unwrap_or(usize::MAX)
                }),
                _ => {}
            }
            for (i, b) in bookmarks {
                let path = b.root.to_string_lossy().into_owned();
                if !self.group.is_empty()
                    && self.group != "全部分组"
                    && b.group != self.group
                    && !b.group.starts_with(&format!("{}/", self.group))
                    && !(self.group == "未分组" && b.group.is_empty())
                {
                    continue;
                }
                if !format!("{} {path} {}", b.label, b.group).to_lowercase().contains(&find) {
                    continue;
                }
                let open = self.cfg.open.contains(&b.root);
                self.bookmark_ids.push(i);
                rows.push((b.label.clone(), path, b.group.clone(), open, b.vcs.clone()));
            }
        } else {
            for (i, (name, url)) in self.hosted.iter().enumerate() {
                if !format!("{name} {url}").to_lowercase().contains(&find) {
                    continue;
                }
                self.bookmark_ids.push(i);
                rows.push((name.clone(), url.clone(), String::new(), false, String::new()));
            }
        }
        if rows.is_empty() {
            let s = if local && self.cfg.bookmarks.is_empty() {
                "添加一个书签，或将仓库文件夹拖到这里开始使用。"
            } else if !local && self.cfg.accounts.is_empty() {
                "添加托管账户，浏览并克隆远程仓库。"
            } else if !local && self.tasks.has(Slot::Host, &self.root()) {
                "正在获取远程仓库…"
            } else {
                "没有符合条件的仓库"
            };
            text(parent, rect(54., 173., 685., 25.), s, 13., p.blue, false);
            overlay(parent, rect(54., 173., 420., 25.), s, if local { "open" } else { "accounts" });
        } else {
            let t = Table::new(
                parent,
                rect(49., 164., w - 98., h - 225.),
                "bookmarks",
                53.,
                p.paper,
                false,
                false,
            );
            t.scroll.resize(FILL);
            let rows = Rc::new(rows);
            let names = rows.clone();
            t.load(
                rows.len(),
                None,
                move |i| {
                    let (name, path, group, open, vcs) = &names[i];
                    format!("{name} {vcs} {group} {} {path}", if *open { "已打开" } else { "" })
                },
                move |i, r, on| {
                    let (name, dir, group, open, vcs) = &rows[i];
                    if on {
                        fill(r, p.select)
                    }
                    let fg = if on { p.selected_text } else { p.fg };
                    let muted = if on { 0xecf6ff } else { p.muted };
                    if local && !vcs.is_empty() {
                        let hg = vcs == "Mercurial";
                        round(rect(7., 11., 30., 30.), 5., if hg { 0x47678c } else { 0xe24e34 });
                        print(
                            rect(7., 11., 30., 30.),
                            if hg { "Hg" } else { "Git" },
                            &font(12., true),
                            0xffffff,
                            1,
                        );
                    } else {
                        symbol(
                            if local { "folder" } else { "cloud" },
                            rect(9., 13., 26., 25.),
                            if on { fg } else { p.blue },
                        )
                    }
                    if *open {
                        oval(36., 39., 6., if on { p.select } else { p.paper });
                        oval(36., 39., 4.5, 0x22a06b)
                    }
                    print(rect(48., 4., r.size.width - 220., 22.), name, &font(14., true), fg, 0);
                    print(rect(48., 25., r.size.width - 63., 21.), dir, &font(12., false), muted, 0);
                    print(rect(r.size.width - 161., 5., 150., 20.), group, &font(12., false), muted, 2);
                    fill(rect(0., 52., r.size.width, 1.), p.line);
                },
            );
            if local {
                let len = self.bookmark_ids.len();
                t.contextual(move |idx, _| {
                    let mut menu = vec![
                        ("打开", "bookmarkOpen"),
                        ("仓库信息", "bookmarkInfo"),
                        ("重命名或分组…", "bookmarkEdit"),
                    ];
                    if idx > 0 {
                        menu.push(("向上移动", "bookmarkUp"))
                    }
                    if idx + 1 < len {
                        menu.push(("向下移动", "bookmarkDown"))
                    }
                    menu.extend([
                        ("查看远程", "bookmarkWeb"),
                        ("复制路径", "bookmarkCopy"),
                        ("在访达中显示", "bookmarkFinder"),
                        ("打开终端", "bookmarkTerminal"),
                        ("-", ""),
                        ("移除书签…", "bookmarkRemove"),
                    ]);
                    menu
                });
                if let Some(root) = &self.selected_bookmark
                    && let Some(i) =
                        self.bookmark_ids.iter().position(|&idx| &self.cfg.bookmarks[idx].root == root)
                {
                    t.select(&[i], false)
                }
            } else {
                t.menu(&menu::context(&[("克隆…", "bookmarkOpen"), ("复制地址", "copyUrl")]))
            }
            self.layout.table("bookmarks", t);
        }
        let foot = child(parent, rect(0., h - 46., w, 46.), p.bar, FLEX_W | BOTTOM);
        line(&foot, 0., 0., w, 1., p.line, FLEX_W);
        line(&foot, 156., 8., 1., 30., p.line, 0);
        let footer = if local {
            [
                ("folder.badge.plus", "新建文件夹", "newGroup"),
                ("globe", "查看远程", "bookmarkWeb"),
                ("terminal", "在终端中打开", "bookmarkTerminal"),
            ]
        } else {
            [
                ("plus", "新建远程仓库", "newRemote"),
                ("arrow.clockwise", "刷新", "remote"),
                ("person.crop.circle", "管理账户", "accounts"),
            ]
        };
        for (i, (sf, title, cmd)) in footer.into_iter().enumerate() {
            let x = [43., 164., 285.][i];
            let v = canvas(
                rect(x, 3., 121., 40.),
                Rc::new(move |r, _| {
                    symbol(sf, rect(6., 11., 20., 18.), p.muted);
                    print(rect(36., 0., r.size.width - 36., 39.), title, &font(12., false), p.fg, 0)
                }),
            );
            foot.add(&v);
            self.layout.keep(cmd, overlay(&v, v.bounds(), title, cmd));
        }
        if local {
            self.update_bookmark_actions()
        }
    }
    pub fn update_bookmark_actions(&self) {
        let enabled = !self.layout.selected("bookmarks").is_empty();
        for key in ["bookmarkWeb", "bookmarkTerminal"] {
            if let Some(button) = self.layout.get(key) {
                button.enable(enabled);
                let container: Obj = send!(button, superview);
                set!(container,setAlphaValue:if enabled{1.0f64}else{0.45f64});
            }
        }
    }
    fn form_view(&mut self, parent: &Obj) {
        let p = self.pal;
        let cloning = self.page == Page::Clone;
        let adding = self.page == Page::Add;
        let label = if cloning {
            "克隆"
        } else if adding {
            "添加工作副本"
        } else {
            "创建仓库"
        };
        let host = scroll(parent, parent.bounds(), p.paper, false);
        host.resize(FILL);
        let area = panel(
            rect(
                0.,
                0.,
                parent.w() - 20.,
                parent.h().max(if cloning && self.form.expanded { 709. } else { 556. }),
            ),
            p.paper,
        );
        area.resize(FLEX_W);
        set!(host,setDocumentView:&*area);
        text(&area, rect(55., 46., 600., 55.), label, 39., p.fg, false);
        if cloning {
            text(
                &area,
                rect(58., 98., 515., 24.),
                "设置远程账户后，可以直接从托管服务中选择仓库。",
                13.,
                p.blue,
                false,
            );
            overlay(&area, rect(58., 98., 355., 24.), "添加账户", "accounts");
            self.layout.keep(
                "url",
                browser_field(
                    &area,
                    rect(57., 135., 490., 30.),
                    &self.form.url,
                    ("源路径或 URL", "cloneSource"),
                    p,
                ),
            );
            browse_button(&area, 135., "pickSource", p);
        }
        let y = if cloning { 199. } else { 157. };
        if !cloning {
            text(&area, rect(56., 119., 580., 26.), "本地仓库路径", 14., p.muted, false);
        } else {
            let status = self
                .form
                .verification
                .as_ref()
                .filter(|(addr, _)| addr == self.form.url.trim())
                .map(|(_, s)| s.as_str())
                .unwrap_or("按回车检查仓库类型和权限");
            text(&area, rect(55., 166., 90., 21.), "仓库类型", 11., p.fg, false);
            if status.starts_with("这是一个") {
                let icon = canvas(
                    rect(147., 167., 16., 16.),
                    Rc::new(|_, _| {
                        path(&[(1., 8.), (8., 1.), (15., 8.), (8., 15.), (1., 8.)], 1., 0xf15033);
                        for i in 1..15 {
                            let d = f64::from(i.min(16 - i));
                            fill(rect(8. - d, i as f64, 2. * d, 1.), 0xf15033)
                        }
                        path(&[(4., 4.), (11., 11.)], 1., 0xffffff);
                        path(&[(7., 7.), (7., 12.)], 1., 0xffffff);
                        for (a, b) in [(7., 7.), (11., 11.), (7., 12.)] {
                            oval(a, b, 1.3, 0xffffff)
                        }
                    }),
                );
                area.add(&icon);
            }
            let label = text(
                &area,
                rect(167., 166., 380., 21.),
                status,
                11.,
                if status.starts_with("无法") { 0xca4931 } else { p.muted },
                false,
            );
            label.tip(status);
            overlay(&area, rect(56., 166., 490., 21.), "检查仓库类型", "checkSource");
        }
        self.layout.keep(
            "dir",
            browser_field(&area, rect(57., y, 490., 32.), &self.form.dir, ("目标路径", "formDir"), p),
        );
        browse_button(&area, y, "pickDir", p);
        self.layout.keep(
            "name",
            browser_field(
                &area,
                rect(57., y + 48., 490., 30.),
                &self.form.name,
                ("书签名称", "formName"),
                p,
            ),
        );
        text(&area, rect(56., y + 92., 200., 22.), "本地文件夹", 13., p.muted, false);
        let mut folders = vec!["根目录"];
        folders.extend(self.cfg.groups.iter().map(|s| s.as_str()));
        let index = folders.iter().position(|k| *k == self.group).unwrap_or(0);
        self.layout.keep(
            "dstGroup",
            popup(&area, rect(57., y + 119., 300., 31.), &folders, index, "dstGroup"),
        );
        if !adding && (!cloning || self.form.expanded) {
            self.layout.keep(
                "kind",
                popup(
                    &area,
                    rect(360., y + 119., 189., 31.),
                    &["Git", "Mercurial"],
                    self.form.kind,
                    "kind",
                ),
            );
        }
        if cloning {
            let disclosure = flat(
                &area,
                rect(45., y + 173., 108., 27.),
                if self.form.expanded { "⌄   高级选项" } else { "›   高级选项" },
                "cloneOptions",
            );
            disclosure.tip("分支、深度、账户和检出选项");
        }
        let mut action_y = y + 234.;
        if !cloning || self.form.expanded {
            let y0 = y + if cloning { 210. } else { 165. };
            self.layout.keep(
                "openCreated",
                check(&area, rect(57., y0, 260., 24.), "完成后打开仓库", self.form.open, "openCreated"),
            );
            if cloning {
                self.layout.keep(
                    "noCheckout",
                    check(
                        &area,
                        rect(310., y0, 250., 24.),
                        "克隆后不检出文件",
                        self.form.no_checkout,
                        "",
                    ),
                );
                self.layout.keep(
                    "cloneBranch",
                    input(
                        &area,
                        rect(57., y0 + 32., 300., 27.),
                        &self.form.branch,
                        "分支或修订（可选）",
                        "",
                        false,
                    ),
                );
                if self.form.kind == 0 {
                    self.layout.keep(
                        "cloneDepth",
                        input(
                            &area,
                            rect(365., y0 + 32., 183., 27.),
                            &self.form.depth,
                            "克隆深度（可选）",
                            "",
                            false,
                        ),
                    );
                    for (key, label, x, y, on) in [
                        ("submodules", "递归克隆子模块", 57., y0 + 67., self.form.recursive),
                        ("single", "仅克隆指定分支", 310., y0 + 67., self.form.single),
                        ("skipLfs", "暂不下载 LFS 文件", 57., y0 + 95., self.form.skip_lfs),
                        ("bare", "裸仓库", 310., y0 + 95., self.form.bare),
                    ] {
                        self.layout.keep(key, check(&area, rect(x, y, 241., 24.), label, on, ""))
                    }
                }
                action_y = y0 + if self.form.kind == 0 { 137. } else { 82. };
            }
            if self.page == Page::Create && self.form.kind == 0 {
                self.layout.keep(
                    "initialBranch",
                    input(
                        &area,
                        rect(57., y0 + 35., 301., 27.),
                        &self.form.branch,
                        "初始分支（留空使用 Git 默认值）",
                        "",
                        false,
                    ),
                );
                self.layout.keep(
                    "bareInit",
                    check(&area, rect(368., y0 + 35., 185., 26.), "创建裸仓库", self.form.bare, ""),
                );
                self.layout.keep(
                    "readme",
                    check(
                        &area,
                        rect(57., y0 + 73., 213., 24.),
                        "添加 README.md",
                        self.form.readme,
                        "",
                    ),
                );
                self.layout.keep(
                    "gitignore",
                    check(
                        &area,
                        rect(269., y0 + 73., 330., 24.),
                        "添加 .gitignore，忽略 .DS_Store",
                        self.form.ignore,
                        "",
                    ),
                );
                action_y = y0 + 118.;
            }
            if cloning && !self.cfg.accounts.is_empty() {
                let mut labels = vec!["自动匹配 HTTPS 账户".to_owned()];
                labels.extend(self.cfg.accounts.iter().map(|a| a.id()));
                let refs = labels.iter().map(String::as_str).collect::<Vec<_>>();
                let idx = refs.iter().position(|s| *s == self.form.account).unwrap_or(0);
                let account = popup(&area, rect(55., action_y, 495., 27.), &refs, idx, "");
                set!(account,setAccessibilityLabel:&*ns("克隆使用的托管账户"));
                self.layout.keep("cloneAccount", account);
                action_y += 39.;
            }
        }
        let width = if adding { 130. } else { 96. };
        let action = child(&area, rect(57., action_y, width, 32.), p.top, 0);
        let caption = text(&action, rect(2., 6., width - 4., 21.), label, 14., 0xffffff, true);
        set!(caption,setAlignment:1isize);
        let b = overlay(&action, action.bounds(), label, "submitForm");
        b.enable(!self.tasks.active().is_some_and(|t| t.slot == Slot::Write));
        self.layout.keep("submitForm", b);
    }
}

// Surround a native editor with the square border from the repository browser.
fn browser_field(parent: &Obj, r: Rect, s: &str, labels: (&str, &str), p: Palette) -> Obj {
    let (placeholder, key) = labels;
    let search = key == "homeSearch";
    let border = if search && s.is_empty() {
        p.blue
    } else if p.dark {
        p.muted
    } else {
        0x999999
    };
    let frame = child(parent, r, border, 0);
    let bg = child(&frame, rect(2., 2., r.size.width - 4., r.size.height - 4.), p.paper, 0);
    let field =
        input(&bg, rect(10., (bg.h() - 20.) / 2., bg.w() - 19., 20.), s, placeholder, key, search);
    set!(field,setBordered:false);
    set!(field,setBezeled:false);
    set!(field,setDrawsBackground:false);
    set!(field,setTextColor:&*color(p.fg));
    set!(field,setFont:&*font(14.,false));
    if search {
        let cell: Obj = send!(field, cell);
        set!(cell,setSearchButtonCell:Option::<&objc2::runtime::AnyObject>::None);
        if s.is_empty() {
            let icon = canvas(
                rect(bg.w() - 25., 5., 17., 17.),
                Rc::new(move |r, _| symbol("magnifyingglass", r, p.muted)),
            );
            bg.add(&icon);
        }
    }
    field
}
fn browse_button(area: &Obj, y: f64, cmd: &str, p: Palette) {
    let v = child(area, rect(561., y, 96., 32.), if p.dark { 0x495769 } else { 0xe1e1e1 }, 0);
    let b = flat(&v, v.bounds(), "浏览…", cmd);
    set!(b,setFont:&*font(14.,false));
}
