use super::{app::*, art::*, menu, native::*, table::Table, tasks::Slot};
use std::{collections::HashMap, rc::Rc};

enum ToolbarArea {
    Browser(bool),
    Action(bool),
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
    let (w, active, right) = match area {
        ToolbarArea::Browser(selected) => (64., selected, false),
        ToolbarArea::Action(selected) => (54., selected, false),
        ToolbarArea::Utility => (54., false, true),
    };
    let h = parent.h();
    let pad_y = 6.;
    let v = canvas(
        rect(x, pad_y, w, (h - pad_y * 2.).max(40.)),
        Rc::new(move |r, _| {
            let bh = r.size.height;
            let bw = r.size.width;
            let center = bw / 2.;
            if active {
                round(rect(1., 0., bw - 2., bh), 10., p.select);
            }
            let icon = if !enabled {
                if p.dark { 0x57657a } else { 0x9aa6b8 }
            } else if active {
                p.blue
            } else {
                p.fg
            };
            let label = if !enabled {
                p.muted
            } else if active {
                p.blue
            } else {
                p.fg
            };
            let icon_y = if bh < 48. { 5. } else { 7. };
            let icon_sz = if bh < 48. { 18. } else { 20. };
            if sf == "branch" || sf == "merge" {
                let ix = center - 9.;
                let iy = icon_y + 1.;
                let flip = sf == "merge";
                let point = |dx: f64, y: f64| pt(ix + dx, iy + if flip { 17. - y } else { y });
                curve(point(4., 2.), point(4., 15.), 1.5, icon);
                let third = if flip { point(14., 2.) } else { point(14., 10.) };
                if flip {
                    curve(third, point(9., 10.), 1.5, icon);
                    path(&[(ix + 13., iy + 6.), (ix + 9., iy + 6.), (ix + 9., iy + 10.)], 1.5, icon)
                } else {
                    curve(point(4., 2.), third, 1.5, icon)
                }
                let fill_bg = if active { p.select } else { p.bar };
                for xy in [point(4., 2.), point(4., 15.), third] {
                    oval(xy.x, xy.y, 2.5, icon);
                    oval(xy.x, xy.y, 1.3, fill_bg);
                }
            } else {
                symbol(sf, rect(center - icon_sz / 2., icon_y, icon_sz, icon_sz), icon);
            }
            let label_y = bh - 17.;
            print(rect(0., label_y, bw, 15.), title, &font(11.5, active), label, 1);
            if count > 0 {
                let t = count.to_string();
                let pill_w = (11. + t.len() as f64 * 5.2).max(16.);
                let b = rect((center + 5.).min(bw - pill_w - 2.), icon_y - 4., pill_w, 15.);
                round(b, 7.5, p.accent);
                stroke_round(b, 7.5, 1., 0xffffff, if p.dark { 0.25 } else { 0.8 });
                print(b, &t, &font(10., true), 0xffffff, 1);
            }
        }),
    );
    if right {
        v.resize(RIGHT)
    }
    super::art::hover_on_visible_row(&v);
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

fn title_icon(
    parent: &Obj,
    r: Rect,
    sf: &'static str,
    title: &str,
    key: &str,
    p: Palette,
    mask: usize,
) -> Obj {
    let v = canvas(
        r,
        Rc::new(move |bounds, _| {
            let sz = 15.5;
            symbol(
                sf,
                rect((bounds.size.width - sz) / 2., (bounds.size.height - sz) / 2., sz, sz),
                p.fg,
            );
        }),
    );
    v.resize(mask);
    super::art::hover_on_visible_row(&v);
    parent.add(&v);
    overlay(&v, v.bounds(), title, key)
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
        if let Some(nav_filter) = l.get("navFilter") {
            self.s.nav_filter = nav_filter.value()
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
                let mut origin = v.origin();
                if key == "log" {
                    // Keep the same top row when switching between compact and regular heights.
                    let previous: f64 = send!(v.view, rowHeight);
                    if previous > 0. {
                        origin.y *= self.log_row_height() / previous;
                    }
                }
                positions.insert(key.clone(), origin);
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
        let bounds = before.bounds();
        let compact = bounds.size.height <= 785.;
        let tab_h = if compact { 39. } else { 44. };
        let tool_h = if compact { 57. } else { 66. };
        let foot_h = if compact { 26. } else { 29. };
        let root = clear_panel(bounds);
        root.resize(FILL);
        drag_target(&root);
        glass_backdrop(&root, bounds, self.pal);
        let name = self
            .cfg
            .current
            .as_ref()
            .map(|p| format!("{}  —  Gitaa", self.cfg.title(p)))
            .unwrap_or_else(|| "Gitaa".into());
        set!(self.window,setTitle:&*ns(&name));
        self.tabs(&root, tab_h);
        self.toolbar(&root, tab_h, tool_h);
        let top_h = tab_h + tool_h;
        let content_rect = rect(0., top_h, root.w(), (root.h() - top_h - foot_h).max(120.));
        if self.page.repository() {
            let content = clear_panel(content_rect);
            content.resize(FILL);
            root.add(&content);
            self.workspace(&content);
            self.layout.fit_staging(&old);
        } else {
            let content = self.pal.surface(&root, content_rect, self.pal.paper, FILL);
            if matches!(self.page, Page::Local | Page::Remote) {
                self.browser(&content)
            } else {
                self.form_view(&content)
            }
        }
        self.status_bar(&root, foot_h);
        self.update_menu_bar();
        if !self.notice.is_empty() {
            self.note_bar(&root, &self.notice, foot_h);
        }
        set!(self.window,setContentView:&*root);
        // Keep line selections through unrelated asynchronous updates. A new
        // patch, even for the same path, must start with an empty selection.
        if !self.reset_scroll
            && let Some(previous) = &old.rendered_diff
            && let Some(next) = &self.layout.rendered_diff
            && std::rc::Rc::ptr_eq(previous, next)
            && old.split_diff == self.layout.split_diff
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
            let row_h = self.log_row_height();
            if previous > self.s.last_log_height
                && let Some(&row) = t.selected().first()
            {
                let y = row as f64 * row_h;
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
    fn note_bar(&self, parent: &Obj, s: &str, foot_h: f64) {
        let p = self.pal;
        let w = (s.chars().count() as f64 * 9.5 + 118.).clamp(260., parent.w().min(560.) - 28.);
        let x = ((parent.w() - w) / 2.).round();
        let pill = glass_pill(parent, rect(x, parent.h() - foot_h - 44., w, 34.), 16., p, BOTTOM);
        let check_icon = canvas(
            rect(12., 9., 16., 16.),
            Rc::new(move |r, _| symbol("checkmark.circle.fill", r, p.blue)),
        );
        pill.add(&check_icon);
        let label = text(&pill, rect(34., 8., w - 104., 18.), s, 12.5, p.fg, false);
        label.tip(s);
        let (tip, action) = if self.ready_repo.is_some() {
            ("打开已就绪的仓库", "openReady")
        } else {
            ("查看命令历史", "commands")
        };
        overlay(&pill, rect(0., 0., w - 64., 34.), tip, action);
        let close = button(&pill, rect(w - 60., 5., 52., 24.), "关闭", "dismiss");
        close.resize(RIGHT);
    }
    fn status_progress(&mut self, bar: &Obj, right_edge: f64, h: f64) {
        let Some((summary, percent)) =
            self.tasks.visible_active().map(|t| self.task_progress_summary(t, true))
        else {
            return;
        };
        let p = self.pal;
        let cy = (h - 18.) / 2.;
        let cancel = flat(bar, rect(right_edge - 52., 2., 46., h - 4.), "取消", "cancelJob");
        cancel.tip("取消当前后台任务");
        cancel.resize(RIGHT);
        let phase = f64::from(self.ticks % 60) / 60.;
        let state = Rc::new(std::cell::Cell::new((percent, phase)));
        let track_x = right_edge - 130.;
        let track =
            progress_bar(bar, rect(track_x, ((h - 6.) / 2.).round(), 72., 6.), state.clone(), p, RIGHT);
        let label_w = (right_edge - 480.).clamp(160., 360.);
        let label_x = track_x - label_w - 8.;
        let label = text(bar, rect(label_x, cy, label_w, 18.), &summary, 11.5, p.blue, false);
        set!(label, setAlignment: 2isize);
        label.tip(&summary);
        label.resize(RIGHT);
        let click =
            overlay(bar, rect(label_x, 0., track_x + 72. - label_x, h), "查看后台任务进度", "bgTasks");
        click.resize(RIGHT);
        self.layout.progress_views.push(super::layout::ProgressView {
            label,
            bar: track,
            state,
            for_form: false,
        });
    }
    fn status_bar(&mut self, root: &Obj, h: f64) {
        let p = self.pal;
        let (rgb, a) = p.toolbar_tint();
        let bar = tinted_panel(rect(0., root.h() - h, root.w(), h), rgb, a);
        bar.resize(FLEX_W | BOTTOM);
        root.add(&bar);
        line(&bar, 0., 0., bar.w(), 1., p.line, FLEX_W);
        let cy = (h - 18.) / 2.;
        let active_id = self.tasks.visible_active().map(|t| t.id);
        if self.page.repository() {
            let snap = &self.s.snapshot;
            let branch = if snap.branch.is_empty() { "—" } else { &snap.branch };
            let branch_w = (branch.chars().count() as f64 * 7.5 + 28.).clamp(66., 210.);
            let b_text = branch.to_owned();
            let b_view = canvas(
                rect(12., 0., branch_w, h),
                Rc::new(move |r, _| {
                    symbol(
                        "arrow.triangle.branch",
                        rect(2., (r.size.height - 13.) / 2., 13., 13.),
                        p.muted,
                    );
                    print(
                        rect(19., 0., r.size.width - 21., r.size.height),
                        &b_text,
                        &font(11.5, false),
                        p.muted,
                        0,
                    );
                }),
            );
            bar.add(&b_view);
            overlay(&b_view, b_view.bounds(), "分支", "branch");
            let mut x = 14. + branch_w;
            line(&bar, x, (h - 12.) / 2., 1., 12., p.line, 0);
            x += 10.;
            let vcs = if self.git() { "Git" } else { "Mercurial" };
            let sync = if snap.remotes.is_empty() {
                "仅本地".into()
            } else if snap.ahead > 0 || snap.behind > 0 {
                let mut parts = vec![];
                if snap.ahead > 0 {
                    parts.push(format!("↑ {} 待推送", snap.ahead));
                }
                if snap.behind > 0 {
                    parts.push(format!("↓ {} 待拉取", snap.behind));
                }
                parts.join("  ")
            } else {
                "已同步".into()
            };
            let summary = format!("{vcs}   ·   {sync}");
            let reserve = if active_id.is_some() { 590. } else { 290. };
            text(
                &bar,
                rect(x, cy, (bar.w() - x - reserve).max(80.), 18.),
                &summary,
                11.5,
                p.muted,
                false,
            );
            let cmd_w = 82.;
            let cmd_x = bar.w() - cmd_w - 12.;
            let cmd_view = canvas(
                rect(cmd_x, 0., cmd_w, h),
                Rc::new(move |r, _| {
                    symbol("terminal", rect(2., (r.size.height - 13.) / 2., 13., 13.), p.muted);
                    print(
                        rect(19., 0., r.size.width - 19., r.size.height),
                        "命令历史",
                        &font(11.5, false),
                        p.muted,
                        0,
                    );
                }),
            );
            cmd_view.resize(RIGHT);
            bar.add(&cmd_view);
            overlay(&cmd_view, cmd_view.bounds(), "命令历史", "commands");
            line(&bar, cmd_x - 8., (h - 12.) / 2., 1., 12., p.line, RIGHT);
            if active_id.is_some() {
                self.status_progress(&bar, cmd_x - 12., h);
            } else {
                let ref_btn = canvas(
                    rect(cmd_x - 34., (h - 20.) / 2., 20., 20.),
                    Rc::new(move |_, _| symbol("arrow.clockwise", rect(3., 3., 14., 14.), p.muted)),
                );
                ref_btn.resize(RIGHT);
                bar.add(&ref_btn);
                overlay(&ref_btn, ref_btn.bounds(), "刷新", "refresh");
                let secs = self.last_refresh.elapsed().as_secs();
                let when = if snap.remotes.is_empty() {
                    "本地仓库".into()
                } else if secs < 60 {
                    "上次刷新：刚刚".into()
                } else {
                    format!("上次刷新：{} 分钟前", secs / 60)
                };
                let label = text(&bar, rect(cmd_x - 196., cy, 156., 18.), &when, 11.5, p.muted, false);
                set!(label, setAlignment: 2isize);
                label.resize(RIGHT);
                if let Some(upd) = &self.available_update {
                    let tag_text = format!("新版本 {}", upd.tag);
                    let uw = (tag_text.chars().count() as f64 * 8.5 + 22.).clamp(82., 148.);
                    let ux = cmd_x - 210. - uw;
                    let pill_text = tag_text.clone();
                    let pill = canvas(
                        rect(ux, (h - 19.) / 2., uw, 19.),
                        Rc::new(move |r, _| {
                            round_alpha(r, 9.5, p.accent, if p.dark { 0.28 } else { 0.14 });
                            stroke_round(
                                rect(0.5, 0.5, r.size.width - 1., r.size.height - 1.),
                                9.5,
                                1.,
                                p.accent,
                                0.4,
                            );
                            print(r, &pill_text, &font(11., true), p.blue, 1);
                        }),
                    );
                    pill.resize(RIGHT);
                    bar.add(&pill);
                    let b = overlay(&pill, pill.bounds(), &tag_text, "showUpdate");
                    self.layout.keep("updateBadge", b);
                }
            }
        } else {
            let count = self.cfg.bookmarks.len();
            let left = canvas(
                rect(14., 0., 240., h),
                Rc::new(move |r, _| {
                    symbol("books.vertical", rect(0., (r.size.height - 13.) / 2., 13., 13.), p.muted);
                    print(
                        rect(20., 0., r.size.width - 20., r.size.height),
                        &format!("Gitaa   ·   {count} 个本地仓库"),
                        &font(11.5, false),
                        p.muted,
                        0,
                    );
                }),
            );
            bar.add(&left);
            if active_id.is_some() {
                line(&bar, bar.w() - 92., (h - 12.) / 2., 1., 12., p.line, RIGHT);
                self.status_progress(&bar, bar.w() - 96., h);
            } else if let Some(upd) = &self.available_update {
                let tag_text = format!("新版本 {}", upd.tag);
                let uw = (tag_text.chars().count() as f64 * 8.5 + 22.).clamp(82., 148.);
                let pill_text = tag_text.clone();
                let pill = canvas(
                    rect(bar.w() - 96. - uw, (h - 19.) / 2., uw, 19.),
                    Rc::new(move |r, _| {
                        round_alpha(r, 9.5, p.accent, if p.dark { 0.28 } else { 0.14 });
                        print(r, &pill_text, &font(11., true), p.blue, 1);
                    }),
                );
                pill.resize(RIGHT);
                bar.add(&pill);
                let b = overlay(&pill, pill.bounds(), &tag_text, "showUpdate");
                self.layout.keep("updateBadge", b);
            }
            let accts = flat(&bar, rect(bar.w() - 86., 2., 74., h - 4.), "托管账户", "accounts");
            accts.resize(RIGHT);
        }
    }
    fn tabs(&mut self, root: &Obj, h: f64) {
        let p = self.pal;
        let strip = clear_panel(rect(0., 0., root.w(), h));
        strip.resize(FLEX_W);
        root.add(&strip);
        let btn_y = ((h - 26.) / 2.).round();
        let tab_h = 30_f64.min(h - 8.);
        let tab_y = ((h - tab_h) / 2.).round();
        // Reserve space for native macOS traffic lights (x: 12..72).
        let toggle = title_icon(
            &strip,
            rect(78., btn_y, 28., 26.),
            "sidebar.left",
            "显示或隐藏侧边栏  ⌥⌘S",
            "toggleSidebar",
            p,
            0,
        );
        toggle.enable(self.page.repository());
        self.layout.keep("toggleSidebar", toggle);
        line(&strip, 112., ((h - 18.) / 2.).round(), 1., 18., p.line, 0);

        let total = self.cfg.open.len() + usize::from(self.new_tab || self.cfg.open.is_empty());
        let selected = self
            .cfg
            .current
            .as_ref()
            .and_then(|p| self.cfg.open.iter().position(|c| c == p))
            .unwrap_or(self.cfg.open.len());
        let left_start = 122.;
        let right_reserve = 196.;
        let avail = (strip.w() - left_start - right_reserve).max(110.);
        let visible = (avail / 132.).floor().max(1.) as usize;
        if selected < self.tab_offset {
            self.tab_offset = selected;
        }
        if selected >= self.tab_offset + visible {
            self.tab_offset = selected + 1 - visible;
        }
        self.tab_offset = self.tab_offset.min(total.saturating_sub(visible));
        let max_width = (avail / (total.min(visible) as f64)).floor();
        let mut x = left_start;
        for i in self.tab_offset..total.min(self.tab_offset + visible) {
            let path = self.cfg.open.get(i);
            let mut title = path.map(|d| self.cfg.title(d)).unwrap_or_else(|| "新标签页".into());
            if let Some(folder) = path
                && self.cfg.open.iter().any(|other| other != folder && self.cfg.title(other) == title)
            {
                let parent = folder.parent().map(gitaa::config::repo_name).unwrap_or_default();
                title = format!("{title}  ·  {parent}");
            }
            let hg = path.is_some_and(|d| d.join(".hg").is_dir());
            let width = (title.chars().map(|ch| if ch.is_ascii() { 7.5 } else { 13.5 }).sum::<f64>()
                + 64.)
                .clamp(145., 224.)
                .min(max_width);
            let active = i == selected;
            let label = title.clone();
            let show_sep = !active && i > self.tab_offset && i != selected + 1;
            let tab = canvas(
                rect(x, tab_y, width - 3., tab_h),
                Rc::new(move |r, _| {
                    if active {
                        let a = if p.material == Material::Solid { 1.0 } else { 0.86 };
                        round_alpha(r, 9., p.paper, a);
                        stroke_round(
                            rect(0.5, 0.5, r.size.width - 1., r.size.height - 1.),
                            9.,
                            1.,
                            p.line,
                            0.9,
                        );
                    } else if show_sep {
                        fill_alpha(rect(0., 6., 1., r.size.height - 12.), p.line, 0.9);
                    }
                    let icon_col = if active { p.blue } else { p.muted };
                    let text_col = if active { p.fg } else { p.muted };
                    symbol(
                        if hg { "shippingbox" } else { "folder" },
                        rect(9., (r.size.height - 14.) / 2., 15., 14.),
                        icon_col,
                    );
                    print(
                        rect(29., 0., r.size.width - 52., r.size.height),
                        &label,
                        &font(13., active),
                        text_col,
                        0,
                    );
                    let close_col = if active { p.muted } else { p.hint };
                    symbol(
                        "xmark",
                        rect(r.size.width - 19., (r.size.height - 10.) / 2., 10., 10.),
                        close_col,
                    );
                }),
            );
            super::art::hover_on_visible_row(&tab);
            strip.add(&tab);
            let b = overlay(&tab, rect(0., 0., width - 27., tab_h), &title, &format!("tab:{i}"));
            if let Some(path) = path {
                let session = if i == selected { Some(&self.s) } else { self.sessions.get(path) };
                let branch = session.map(|s| s.snapshot.branch.as_str()).unwrap_or_default();
                let kind = if hg { "Mercurial" } else { "Git" };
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
            overlay(&tab, rect(width - 26., 0., 23., tab_h), "关闭标签页", &format!("close:{i}"));
            x += width;
        }
        let add_btn =
            title_icon(&strip, rect(x + 2., btn_y, 26., 26.), "plus", "新建标签页  ⌘T", "home", p, 0);
        self.layout.keep("home", add_btn);
        let all_btn = title_icon(
            &strip,
            rect(x + 30., btn_y, 26., 26.),
            "chevron.down",
            "所有标签页",
            "tabs",
            p,
            0,
        );
        if self.cfg.open.is_empty() {
            all_btn.enable(false);
        }
        self.layout.keep("tabs", all_btn);

        let w = strip.w();
        let cmd_btn = title_icon(
            &strip,
            rect(w - 114., btn_y, 28., 26.),
            "clock.arrow.circlepath",
            "命令历史  ⇧⌘L",
            "commands",
            p,
            RIGHT,
        );
        self.layout.keep("commands", cmd_btn);
        let look_btn = title_icon(
            &strip,
            rect(w - 82., btn_y, 28., 26.),
            "circle.lefthalf.filled",
            "外观与透明度",
            "appearance",
            p,
            RIGHT,
        );
        self.layout.keep("appearance", look_btn);
        line(&strip, w - 48., ((h - 18.) / 2.).round(), 1., 18., p.line, RIGHT);
        let app_btn = title_icon(
            &strip,
            rect(w - 42., btn_y, 28., 26.),
            "line.3.horizontal",
            "操作菜单",
            "appmenu",
            p,
            RIGHT,
        );
        self.layout.keep("appmenu", app_btn);
    }
    fn toolbar(&mut self, root: &Obj, y: f64, h: f64) {
        let p = self.pal;
        let (rgb, a) = p.toolbar_tint();
        let bar = tinted_panel(rect(0., y, root.w(), h), rgb, a);
        bar.resize(FLEX_W);
        root.add(&bar);
        line(&bar, 0., 0., bar.w(), 1., p.line, FLEX_W);
        line(&bar, 0., h - 1., bar.w(), 1., p.line, FLEX_W);
        let sep_y = ((h - 28.) / 2.).round();
        if self.page.repository() {
            let state = &self.s.snapshot;
            let hg = !self.git();
            let writable =
                self.repo.as_ref().is_some_and(|r| !r.bare) && !self.tasks.busy(&self.root());
            let count = state.files.iter().filter(|f| f.work != '!').count();
            let working = self.page == Page::Status || self.s.work_row;
            let mut x = 10.;
            for (idx, (sf, label, key, badge, enabled)) in [
                ("checkmark.circle", "提交", "status", count, writable),
                ("arrow.down.circle", "拉取", "pull", state.behind, writable),
                ("arrow.up.circle", "推送", "push", state.ahead, true),
                (
                    "arrow.clockwise.circle",
                    if hg { "更新" } else { "抓取" },
                    if hg { "checkout" } else { "fetch" },
                    0,
                    true,
                ),
                ("branch", "分支", "branch", 0, self.enabled("branch")),
                ("merge", "合并", "merge", 0, writable),
                (
                    "tray.and.arrow.down",
                    if hg { "搁置" } else { "贮藏" },
                    "stash",
                    0,
                    count != 0 && writable,
                ),
                ("arrow.uturn.backward", "丢弃", "discard", 0, count != 0 && writable),
                ("tag", "标签", "tag", 0, self.enabled("tag")),
            ]
            .into_iter()
            .enumerate()
            {
                if matches!(idx, 1 | 4 | 7) {
                    line(&bar, x + 5., sep_y, 1., 28., p.line, 0);
                    x += 12.;
                }
                let b = icon_tool(
                    &bar,
                    x,
                    (sf, label, key),
                    ToolbarArea::Action(idx == 0 && working),
                    enabled,
                    badge,
                    p,
                );
                self.layout.keep(key, b);
                x += 56.;
            }
            let right_items = [
                ("gearshape", "设置", "settings"),
                ("folder", "访达", "finder"),
                ("terminal", "终端", "terminal"),
                ("globe", "远程", "web"),
                (
                    "point.3.connected.trianglepath.dotted",
                    if hg { "Hg Flow" } else { "Git Flow" },
                    "flow",
                ),
            ];
            let mut rx = bar.w() - 64.;
            for (i, (sf, label, key)) in right_items.into_iter().enumerate() {
                if i == 3 {
                    line(&bar, rx + 47., sep_y, 1., 28., p.line, RIGHT);
                    rx -= 12.;
                }
                let b = icon_tool(
                    &bar,
                    rx,
                    (sf, label, key),
                    ToolbarArea::Utility,
                    key != "flow" || writable,
                    0,
                    p,
                );
                self.layout.keep(key, b);
                rx -= 56.;
            }
        } else {
            let mut x = 10.;
            for (idx, (sf, title, key, page)) in [
                ("books.vertical", "本地", "home", Page::Local),
                ("cloud", "远程", "remote", Page::Remote),
                ("square.and.arrow.down", "克隆", "clone", Page::Clone),
                ("folder", "添加", "add", Page::Add),
                ("plus.circle", "创建", "create", Page::Create),
            ]
            .into_iter()
            .enumerate()
            {
                if idx == 2 {
                    line(&bar, x + 6., sep_y, 1., 28., p.line, 0);
                    x += 14.;
                }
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
                x += 66.;
            }
        }
    }
}

impl App {
    fn browser(&mut self, parent: &Obj) {
        let p = self.pal;
        let local = self.page == Page::Local;
        let w = parent.w();
        let h = parent.h();
        let content_w = (w - 96.).clamp(640., 1000.);
        let left = ((w - content_w) / 2.).max(32.).round();
        text(
            parent,
            rect(left, 34., 420., 40.),
            if local { "本地仓库" } else { "远程仓库" },
            30.,
            p.fg,
            true,
        );
        let new_cmd = if local { "create" } else { "newRemote" };
        let new_btn = canvas(
            rect(left + content_w - 112., 38., 112., 32.),
            Rc::new(move |r, _| {
                round(r, 9., p.accent);
                symbol("plus", rect(12., 9., 14., 14.), 0xffffff);
                print(
                    rect(28., 0., r.size.width - 36., r.size.height),
                    "新建仓库",
                    &font(13., true),
                    0xffffff,
                    1,
                );
            }),
        );
        new_btn.resize(RIGHT);
        parent.add(&new_btn);
        overlay(&new_btn, new_btn.bounds(), "新建仓库", new_cmd);

        let search = browser_field(
            parent,
            rect(left, 94., 360_f64.min(content_w - 300.), 32.),
            &self.search,
            ("搜索仓库名称或路径", "homeSearch"),
            p,
        );
        self.layout.keep("homeSearch", search);
        let tool_x = left + 372_f64.min(content_w - 288.);
        if local {
            if !self.cfg.groups.is_empty() {
                let mut names = vec!["全部分组", "未分组"];
                names.extend(self.cfg.groups.iter().map(String::as_str));
                let picked = names.iter().position(|x| *x == self.group).unwrap_or(0);
                self.layout.keep(
                    "group",
                    popup(parent, rect(tool_x, 96., 184., 28.), &names, picked, "group"),
                );
                button(parent, rect(tool_x + 192., 96., 88., 28.), "管理分组…", "groupEdit");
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
                    rect(tool_x, 96., 250., 28.),
                    &accounts.iter().map(|s| s.as_str()).collect::<Vec<_>>(),
                    self.account,
                    "account",
                ),
            );
            button(parent, rect(tool_x + 258., 96., 82., 28.), "账户…", "accounts");
            if let Some(a) = self.cfg.accounts.get(self.account) {
                let scope = self.browse_scope(a);
                let title = format!(
                    "浏览{}    {}    ▾",
                    super::hosting::scope_label(a),
                    if scope.is_empty() { "选择范围" } else { &scope }
                );
                let control = button(parent, rect(tool_x, 62., 340., 26.), &title, "browseScope");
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
                    rect(left + content_w - 132., 96., 132., 28.),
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
            text(parent, rect(left + 4., 154., content_w, 25.), s, 13.5, p.blue, false);
            overlay(
                parent,
                rect(left + 4., 154., 420., 25.),
                s,
                if local { "open" } else { "accounts" },
            );
        } else {
            let t = Table::new_transparent(
                parent,
                rect(left, 146., content_w, (h - 200.).max(120.)),
                "bookmarks",
                60.,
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
                        round_alpha(
                            rect(2., 2., r.size.width - 4., r.size.height - 5.),
                            10.,
                            p.select,
                            if p.material == Material::Solid { 1. } else { 0.68 },
                        );
                    }
                    let fg = p.fg;
                    let muted = p.muted;
                    round(rect(8., 11., 38., 38.), 10., if on { p.paper } else { p.select });
                    symbol(
                        if local {
                            if vcs == "Mercurial" { "shippingbox" } else { "folder" }
                        } else {
                            "cloud"
                        },
                        rect(17., 20., 20., 20.),
                        p.blue,
                    );
                    if *open {
                        oval(43., 45., 5.5, if on { p.select } else { p.paper });
                        oval(43., 45., 4., p.green)
                    }
                    print(rect(58., 10., r.size.width - 250., 22.), name, &font(14.5, true), fg, 0);
                    print(rect(58., 32., r.size.width - 170., 18.), dir, &mono(11.5), muted, 0);
                    let pill = if !group.is_empty() {
                        group.as_str()
                    } else if !vcs.is_empty() {
                        vcs.as_str()
                    } else {
                        ""
                    };
                    if !pill.is_empty() {
                        let pw = (pill.chars().count() as f64 * 7.2 + 18.).clamp(44., 156.);
                        let pr = rect(r.size.width - pw - 12., 20., pw, 20.);
                        round(pr, 10., p.soft);
                        print(pr, pill, &font(11., true), muted, 1);
                    }
                    fill(rect(8., r.size.height - 1., r.size.width - 16., 1.), p.line);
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
        let foot = p.surface(parent, rect(0., h - 44., w, 44.), p.bar, FLEX_W | BOTTOM);
        line(&foot, 0., 0., w, 1., p.line, FLEX_W);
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
            let x = left + i as f64 * 136.;
            let v = canvas(
                rect(x, 4., 128., 36.),
                Rc::new(move |r, _| {
                    symbol(sf, rect(8., 10., 16., 16.), p.blue);
                    print(
                        rect(30., 0., r.size.width - 32., r.size.height),
                        title,
                        &font(12., false),
                        p.fg,
                        0,
                    )
                }),
            );
            super::art::hover_on_visible_row(&v);
            foot.add(&v);
            self.layout.keep(cmd, overlay(&v, v.bounds(), title, cmd));
        }
        if local {
            let import = button(
                &foot,
                rect(left + content_w - 154., 8., 154., 28.),
                "从 Sourcetree 导入…",
                "importSourcetree",
            );
            import.resize(RIGHT);
            self.layout.keep("importSourcetree", import);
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
            "克隆仓库"
        } else if adding {
            "添加工作副本"
        } else {
            "新建仓库"
        };
        let pending = self.form.pending.is_some();
        let extra_h = if pending { 56. } else { 0. };
        let host = transparent_scroll(parent, parent.bounds(), false);
        host.resize(FILL);
        let area = clear_panel(rect(
            0.,
            0.,
            parent.w() - 16.,
            parent.h().max((if cloning && self.form.expanded { 700. } else { 540. }) + extra_h),
        ));
        area.resize(FLEX_W);
        set!(host,setDocumentView:&*area);
        let left = ((area.w() - 680.) / 2.).max(36.).round();
        text(&area, rect(left, 34., 540., 40.), label, 30., p.fg, true);
        let card_h = if cloning && self.form.expanded {
            540.
        } else if self.page == Page::Create && self.form.kind == 0 {
            420.
        } else {
            348.
        } + extra_h;
        let card = canvas(
            rect(left, 88., 680., card_h),
            Rc::new(move |r, _| {
                round_alpha(r, 12., p.bar, p.content_opacity());
                stroke_round(
                    rect(0.5, 0.5, r.size.width - 1., r.size.height - 1.),
                    12.,
                    1.,
                    p.line,
                    1.0,
                );
            }),
        );
        area.add(&card);
        let fx = 16.;
        if cloning {
            text(
                &card,
                rect(fx, 14., 520., 22.),
                "设置远程账户后，可以直接从托管服务中选择仓库。",
                12.5,
                p.blue,
                false,
            );
            overlay(&card, rect(fx, 14., 360., 22.), "添加账户", "accounts");
            self.layout.keep(
                "url",
                browser_field(
                    &card,
                    rect(fx, 44., 544., 32.),
                    &self.form.url,
                    ("源路径或 URL", "cloneSource"),
                    p,
                ),
            );
            browse_button(&card, 44., "pickSource", p);
        }
        let y = if cloning { 108. } else { 46. };
        if !cloning {
            text(&card, rect(fx, 18., 560., 22.), "本地仓库路径", 13., p.muted, true);
        } else {
            let status = self
                .form
                .verification
                .as_ref()
                .filter(|(addr, _)| addr == self.form.url.trim())
                .map(|(_, s)| s.as_str())
                .unwrap_or("按回车检查仓库类型和权限");
            text(&card, rect(fx, 81., 76., 20.), "仓库类型", 11.5, p.fg, true);
            let status_label = text(
                &card,
                rect(fx + 80., 81., 460., 20.),
                status,
                11.5,
                if status.starts_with("无法") { p.red } else { p.muted },
                false,
            );
            status_label.tip(status);
            overlay(&card, rect(fx, 81., 540., 20.), "检查仓库类型", "checkSource");
        }
        self.layout.keep(
            "dir",
            browser_field(&card, rect(fx, y, 544., 32.), &self.form.dir, ("目标路径", "formDir"), p),
        );
        browse_button(&card, y, "pickDir", p);
        self.layout.keep(
            "name",
            browser_field(
                &card,
                rect(fx, y + 44., 544., 32.),
                &self.form.name,
                ("书签名称", "formName"),
                p,
            ),
        );
        text(&card, rect(fx, y + 88., 200., 20.), "本地文件夹", 12.5, p.muted, false);
        let mut folders = vec!["根目录"];
        folders.extend(self.cfg.groups.iter().map(|s| s.as_str()));
        let index = folders.iter().position(|k| *k == self.group).unwrap_or(0);
        self.layout
            .keep("dstGroup", popup(&card, rect(fx, y + 112., 320., 28.), &folders, index, "dstGroup"));
        if !adding && (!cloning || self.form.expanded) {
            self.layout.keep(
                "kind",
                popup(
                    &card,
                    rect(fx + 332., y + 112., 212., 28.),
                    &["Git", "Mercurial"],
                    self.form.kind,
                    "kind",
                ),
            );
        }
        if cloning {
            let disclosure = flat(
                &card,
                rect(fx - 4., y + 154., 112., 26.),
                if self.form.expanded { "⌄   高级选项" } else { "›   高级选项" },
                "cloneOptions",
            );
            disclosure.tip("分支、深度、账户和检出选项");
        }
        let mut action_y = y + 206.;
        if !cloning || self.form.expanded {
            let y0 = y + if cloning { 190. } else { 154. };
            self.layout.keep(
                "openCreated",
                check(&card, rect(fx, y0, 260., 22.), "完成后打开仓库", self.form.open, "openCreated"),
            );
            if cloning {
                self.layout.keep(
                    "noCheckout",
                    check(
                        &card,
                        rect(fx + 270., y0, 250., 22.),
                        "克隆后不检出文件",
                        self.form.no_checkout,
                        "",
                    ),
                );
                self.layout.keep(
                    "cloneBranch",
                    input(
                        &card,
                        rect(fx, y0 + 30., 320., 27.),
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
                            &card,
                            rect(fx + 332., y0 + 30., 212., 27.),
                            &self.form.depth,
                            "克隆深度（可选）",
                            "",
                            false,
                        ),
                    );
                    for (key, label, x, y, on) in [
                        ("submodules", "递归克隆子模块", fx, y0 + 64., self.form.recursive),
                        ("single", "仅克隆指定分支", fx + 270., y0 + 64., self.form.single),
                        ("skipLfs", "暂不下载 LFS 文件", fx, y0 + 92., self.form.skip_lfs),
                        ("bare", "裸仓库", fx + 270., y0 + 92., self.form.bare),
                    ] {
                        self.layout.keep(key, check(&card, rect(x, y, 241., 22.), label, on, ""))
                    }
                }
                action_y = y0 + if self.form.kind == 0 { 132. } else { 78. };
            }
            if self.page == Page::Create && self.form.kind == 0 {
                self.layout.keep(
                    "initialBranch",
                    input(
                        &card,
                        rect(fx, y0 + 32., 320., 27.),
                        &self.form.branch,
                        "初始分支（留空使用 Git 默认值）",
                        "",
                        false,
                    ),
                );
                self.layout.keep(
                    "bareInit",
                    check(
                        &card,
                        rect(fx + 334., y0 + 32., 185., 24.),
                        "创建裸仓库",
                        self.form.bare,
                        "",
                    ),
                );
                self.layout.keep(
                    "readme",
                    check(&card, rect(fx, y0 + 68., 213., 22.), "添加 README.md", self.form.readme, ""),
                );
                self.layout.keep(
                    "gitignore",
                    check(
                        &card,
                        rect(fx + 224., y0 + 68., 330., 22.),
                        "添加 .gitignore，忽略 .DS_Store",
                        self.form.ignore,
                        "",
                    ),
                );
                action_y = y0 + 108.;
            }
            if cloning && !self.cfg.accounts.is_empty() {
                let mut labels = vec!["自动匹配 HTTPS 账户".to_owned()];
                labels.extend(self.cfg.accounts.iter().map(|a| a.id()));
                let refs = labels.iter().map(String::as_str).collect::<Vec<_>>();
                let idx = refs.iter().position(|s| *s == self.form.account).unwrap_or(0);
                let account = popup(&card, rect(fx, action_y, 544., 27.), &refs, idx, "");
                set!(account,setAccessibilityLabel:&*ns("克隆使用的托管账户"));
                self.layout.keep("cloneAccount", account);
                action_y += 38.;
            }
        }
        let width = if adding { 130. } else { 104. };
        if pending {
            let (prog_text, percent) = self.form_progress_summary();
            let phase = f64::from(self.ticks % 60) / 60.;
            let state = Rc::new(std::cell::Cell::new((percent, phase)));
            let prog_label = text(&card, rect(fx, action_y, 648., 18.), &prog_text, 12., p.blue, false);
            prog_label.tip(&prog_text);
            let prog_bar = progress_bar(&card, rect(fx, action_y + 22., 648., 6.), state.clone(), p, 0);
            text(
                &card,
                rect(fx, action_y + 32., 648., 16.),
                "可点击「后台运行」或切换其他标签页继续操作，完成后自动提醒",
                11.5,
                p.muted,
                false,
            );
            self.layout.progress_views.push(super::layout::ProgressView {
                label: prog_label,
                bar: prog_bar,
                state,
                for_form: true,
            });
            action_y += 56.;
        }
        let btn_title = if !pending {
            label
        } else if cloning {
            "克隆中…"
        } else {
            "创建中…"
        };
        let busy = pending;
        let action = canvas(
            rect(fx, action_y, width, 32.),
            Rc::new(move |r, _| {
                round(r, 9., if busy { p.soft } else { p.accent });
                print(r, btn_title, &font(13.5, true), if busy { p.muted } else { 0xffffff }, 1);
            }),
        );
        card.add(&action);
        let b = overlay(&action, action.bounds(), btn_title, "submitForm");
        b.enable(!busy);
        self.layout.keep("submitForm", b);
        let r = rect(fx + width + 8., action_y, 88., 32.);
        if pending {
            let label = if cloning { "取消克隆" } else { "取消创建" };
            let cancel = button(&card, r, label, "cancelFormJob");
            cancel.tip("停止当前任务，目标目录可能保留部分文件");
            self.layout.keep("cancelFormJob", cancel);
            let bg = button(
                &card,
                rect(fx + width + 104., action_y, 88., 32.),
                "后台运行",
                "backgroundForm",
            );
            bg.tip("返回工作区继续其他操作，任务将在后台持续运行");
            self.layout.keep("backgroundForm", bg);
        } else {
            let cancel = cancel_button(&card, r, "cancelForm", "关闭表单并返回（Esc）");
            self.layout.keep("cancelForm", cancel);
        }
    }
}

fn progress_bar(
    parent: &Obj,
    r: Rect,
    state: Rc<std::cell::Cell<(Option<u8>, f64)>>,
    p: Palette,
    mask: usize,
) -> Obj {
    let view = canvas(
        r,
        Rc::new(move |bounds, _| {
            let radius = bounds.size.height / 2.;
            round(bounds, radius, p.soft);
            let (percent, phase) = state.get();
            if let Some(pct) = percent {
                let frac = f64::from(pct.min(100)) / 100.;
                let fill_w =
                    (bounds.size.width * frac).max(if pct > 0 { bounds.size.height } else { 0. });
                if fill_w > 0. {
                    round(
                        rect(0., 0., fill_w.min(bounds.size.width), bounds.size.height),
                        radius,
                        p.accent,
                    );
                }
            } else {
                let seg = (bounds.size.width * 0.34).max(16.).min(bounds.size.width);
                let travel = bounds.size.width + seg;
                let start = phase * travel - seg;
                let x0 = start.max(0.);
                let x1 = (start + seg).min(bounds.size.width);
                if x1 > x0 + 1. {
                    round(rect(x0, 0., x1 - x0, bounds.size.height), radius, p.accent);
                }
            }
        }),
    );
    view.resize(mask);
    parent.add(&view);
    view
}

fn browser_field(parent: &Obj, r: Rect, s: &str, labels: (&str, &str), p: Palette) -> Obj {
    let (placeholder, key) = labels;
    let search = key == "homeSearch";
    let frame = canvas(
        r,
        Rc::new(move |bounds, _| {
            round(bounds, 9., p.paper);
            stroke_round(
                rect(0.5, 0.5, bounds.size.width - 1., bounds.size.height - 1.),
                9.,
                1.,
                p.line,
                1.0,
            );
            if search {
                symbol(
                    "magnifyingglass",
                    rect(10., (bounds.size.height - 14.) / 2., 14., 14.),
                    p.muted,
                );
            }
        }),
    );
    parent.add(&frame);
    let left_pad = if search { 30. } else { 10. };
    let field = input(
        &frame,
        rect(left_pad, (r.size.height - 20.) / 2., r.size.width - left_pad - 10., 20.),
        s,
        placeholder,
        key,
        search,
    );
    set!(field,setBordered:false);
    set!(field,setBezeled:false);
    set!(field,setDrawsBackground:false);
    set!(field,setTextColor:&*color(p.fg));
    set!(field,setFont:&*font(13.,false));
    if search {
        let cell: Obj = send!(field, cell);
        set!(cell,setSearchButtonCell:Option::<&objc2::runtime::AnyObject>::None);
    }
    field
}
fn browse_button(area: &Obj, y: f64, cmd: &str, p: Palette) {
    let v = canvas(
        rect(570., y, 92., 32.),
        Rc::new(move |r, _| {
            round(r, 9., p.paper);
            stroke_round(rect(0.5, 0.5, r.size.width - 1., r.size.height - 1.), 9., 1., p.line, 1.0);
            print(r, "浏览…", &font(13., false), p.fg, 1);
        }),
    );
    area.add(&v);
    overlay(&v, v.bounds(), "浏览目录", cmd);
}
