use super::{
    app::*,
    art::*,
    menu,
    native::*,
    table::{RowStyle, Table, Tree},
};
use gitaa::vcs::{
    patch::LineKind,
    repo::{File, Source, path_label},
};
use std::{collections::HashMap, path::PathBuf, rc::Rc};

// A wrapped source line remains a single NSTableView row. Partial patches
// always refer to the unmodified bytes, even for tabs and composed characters.
fn code_text(line: String, spaces: bool) -> String {
    if spaces { line.replace(' ', "·").replace('\t', "→   ") } else { line.replace('\t', "    ") }
}
// Measuring each row with Core Text is expensive in large diffs. For the
// common fixed-advance subset, use the current font's actual glyph sizes.
// Other scripts and composed characters still use AppKit shaping.
struct FixedWidths {
    latin: f64,
    han: f64,
    space: f64,
    tab: f64,
}
impl FixedWidths {
    fn measure(&self, bytes: &[u8]) -> Option<f64> {
        let mut width = 0.;
        for c in std::str::from_utf8(bytes).ok()?.trim_end_matches(['\n', '\r']).chars() {
            width += match c {
                ' ' => self.space,
                '\t' => self.tab,
                '!'..='~' => self.latin,
                '\u{4e00}'..='\u{9fff}' => self.han,
                _ => return None,
            };
        }
        Some(width)
    }
}

pub(super) fn hunk_button(right: f64, height: f64) -> Rect {
    rect(right - 102., 3., 82., height - 6.)
}
impl App {
    pub fn revision_files(&mut self, parent: &Obj) {
        let p = self.pal;
        let (left, right) = self.layout.split(
            parent,
            parent.bounds(),
            "diff",
            true,
            self.fraction("diff", 0.4995),
            p.paper,
        );
        let top = child(&left, rect(0., 0., left.w(), 29.), p.bar, FLEX_W);
        self.filter_strip(&top, false);
        let (summary, files) = self.layout.split(
            &left,
            rect(0., 29., left.w(), left.h() - 29.),
            "details",
            false,
            self.fraction("details", 0.50),
            p.paper,
        );
        let (sc, tx) = editor(
            &summary,
            summary.bounds(),
            &self.s.detail.description,
            false,
            false,
            p.fg,
            if p.dark { p.bar } else { p.paper },
        );
        sc.resize(FILL);
        set!(tx,setAccessibilityLabel:&*ns("提交详情"));
        set!(sc,setScrollerStyle:0isize);
        set!(sc,setAutohidesScrollers:false);
        set!(tx,setDelegate:&*super::target());
        self.layout.keep("description", tx.clone());
        set!(tx,setTextContainerInset:size(2.,1.));
        let container: Obj = send!(tx, textContainer);
        set!(container,setLineFragmentPadding:0.0f64);
        set!(tx,setFont:&*font(11.4,false));
        let storage: Obj = send!(tx, textStorage);
        let mut offset = 0;
        let selected = self.s.selected_commit();
        for row in self.s.detail.description.lines().take_while(|r| !r.is_empty()).take(8) {
            if let Some((key, _)) = row.split_once(':') {
                let range = objc2_foundation::NSRange::new(offset, key.encode_utf16().count() + 1);
                set!(storage,addAttribute:&*ns("NSFont"),value:&*font(11.4,true),range:range);
            }
            if let Some(parents) = row.strip_prefix("父级: ")
                && let Some(commit) = &selected
            {
                let mut start = offset + "父级: ".encode_utf16().count();
                for abbreviated in parents.split_ascii_whitespace() {
                    if let Some(parent) = commit
                        .parents
                        .iter()
                        .find(|id| id.starts_with(abbreviated) && gitaa::vcs::repo::valid_oid(id))
                    {
                        let range = objc2_foundation::NSRange::new(start, abbreviated.len());
                        let url: Obj = unsafe {
                            objc2::msg_send![objc2::class!(NSURL),URLWithString:&*ns(&format!("gitaa-commit://{parent}"))]
                        };
                        set!(storage,addAttribute:&*ns("NSLink"),value:&*url,range:range);
                    }
                    start += abbreviated.len() + 1;
                }
            }
            offset += row.encode_utf16().count() + 1;
        }
        if let Some(commit) = selected {
            let area: Obj = unsafe {
                objc2::msg_send![objc2::class!(NSBezierPath),bezierPathWithRect:rect((summary.w()-65.).max(0.),0.,62.,45.)]
            };
            let exclude: Obj =
                unsafe { objc2::msg_send![objc2::class!(NSArray),arrayWithObject:&*area] };
            set!(container,setExclusionPaths:&*exclude);
            let frame = rect((summary.w() - 58.).max(0.), 3., 39., 39.);
            let icon = self.portrait(frame, &commit.author, &commit.email);
            icon.tip(&format!(
                "{} <{}>\n{} 个文件",
                commit.author,
                commit.email,
                self.s.detail.files.len()
            ));
            icon.resize(RIGHT);
            summary.add(&icon);
            let hit =
                overlay(&summary, frame, &format!("{} · 设置本机作者头像", commit.author), "portrait");
            hit.resize(RIGHT);
            hit.tip(&format!("{} <{}>\n设置本机作者头像", commit.author, commit.email));
            self.layout.keep("authorPortrait", hit);
        }
        self.list_files(&files, "revisionFiles", self.s.detail.files.clone(), false);
        self.diff_view(&right);
    }
    fn filter_strip(&mut self, bar: &Obj, work: bool) {
        let p = self.pal;
        let choices = if work {
            vec![
                "待处理文件，按状态排序",
                "已修改和已跟踪文件",
                "仅未跟踪文件",
                "仅冲突文件",
                "仅已忽略文件",
                "仅已暂存文件",
                "所有文件（含未修改）",
            ]
        } else {
            vec!["按文件状态排序", "按路径排序", "按扩展名排序"]
        };
        let picker = popup(
            bar,
            rect(2., 2., if work { 205. } else { 132. }, 25.),
            &choices,
            if work { self.s.file_filter } else { self.s.sort },
            if work { "statusFilter" } else { "sort" },
        );
        self.layout.keep("filesFilter", picker);
        let modes =
            ["☰", "☷", "☰   单列表", "☷   单列表 · 树形", "☰   自动分栏", "☷   自动分栏 · 树形"];
        let multi = work && self.git();
        let current =
            usize::from(self.cfg.tree) + if multi { 2 * self.cfg.staging_mode.min(2) } else { 0 };
        let view = popup(
            bar,
            rect(if work { 208. } else { 134. }, 2., 48., 25.),
            if multi { &modes } else { &modes[..2] },
            current,
            "tree",
        );
        view.tip("列表、树形或暂存视图");
        set!(view,setAccessibilityLabel:&*ns("列表、树形或暂存视图"));
        self.layout.keep("tree", view);
        let close =
            !work && (self.s.browse_tree || !self.s.compare_to.is_empty() || self.s.revision.len() > 1);
        if close {
            button(bar, rect(185., 2., 89., 24.), "仅改动文件", "changesOnly");
        }
        let mut left = if work {
            262.
        } else if close {
            281.
        } else {
            188.
        };
        if !work && !close && bar.w() > 398. && !self.s.detail.oid.is_empty() {
            let n = self.s.detail.files.len();
            let (stat, help) = if let Some(count) = self.s.stats {
                let label = format!("{n}  文件   +{}  −{}", count.added, count.deleted);
                let description = format!(
                    "{n} 个文件，新增 {} 行，删除 {} 行，二进制文件 {} 个。点按查看提交统计。",
                    count.added, count.deleted, count.binary
                );
                (label, description)
            } else {
                (format!("{n} 个文件"), "查看提交统计".into())
            };
            let width = (bar.w() - left - 104.).clamp(90., 138.);
            let b = flat(bar, rect(left, 3., width, 22.), &stat, "commitInfo");
            set!(b,setFont:&*font(11.,false));
            set!(b,setContentTintColor:&*color(p.muted));
            b.tip(&help);
            set!(b,setAccessibilityLabel:&*ns(&help));
            self.layout.keep("summaryStats", b);
            left += width + 4.;
        }
        if bar.w() > left + 64. {
            let w = (bar.w() - left - 6.).min(if work { 250. } else { 192. });
            let find = input(
                bar,
                rect(bar.w() - w - 6., 2., w, 24.),
                &self.s.filter,
                "搜索文件",
                "filter",
                true,
            );
            find.resize(FLEX_W);
            self.layout.keep("filter", find);
        }
        line(bar, 0., 28., bar.w(), 1., p.line, FLEX_W);
    }
    pub fn work_files(&mut self, parent: &Obj, commit: bool) {
        let p = self.pal;
        let frozen = !self.s.snapshot.operation.is_empty();
        let top = child(parent, rect(0., 0., parent.w(), 29.), p.bar, FLEX_W);
        self.filter_strip(&top, true);
        let height = if commit { 130_f64.min((parent.h() - 175.).max(100.)) } else { 0. };
        let y = if frozen { 60. } else { 29. };
        if frozen {
            let state = child(
                parent,
                rect(0., 29., parent.w(), 31.),
                if p.dark { 0x65470e } else { 0xffedc1 },
                FLEX_W,
            );
            let operation = match self.s.snapshot.operation.as_str() {
                "bisect" => "二分查找",
                "histedit" => "历史编辑",
                "rebase" => "变基",
                "revert" => "反向提交",
                "cherry-pick" | "graft" => "拣选提交",
                "merge" => "合并",
                "am" => "应用补丁",
                "unshelve" => "恢复搁置",
                other => other,
            };
            text(
                &state,
                rect(10., 5., (state.w() - 308.).max(132.), 22.),
                &format!("{operation}正在进行中"),
                13.,
                p.fg,
                true,
            );
            let action = if self.s.snapshot.operation == "bisect" {
                ("跳过当前提交", "skip")
            } else if self.s.snapshot.files.iter().any(|f| f.conflict) {
                ("解决冲突…", "resolve")
            } else {
                ("重开冲突…", "reopenConflict")
            };
            for (n, (label, key)) in
                [("继续", "continue"), ("终止…", "abort"), action].into_iter().enumerate()
            {
                let b =
                    button(&state, rect(state.w() - 296. + n as f64 * 98., 3., 94., 25.), label, key);
                b.resize(RIGHT);
                b.enable(self.enabled(key));
            }
        }
        let (list, right) = self.layout.split(
            parent,
            rect(0., y, parent.w(), parent.h() - height - y),
            "diff",
            true,
            self.fraction("diff", 0.4995),
            p.paper,
        );
        let git = self.git();
        let term = self.s.filter.to_lowercase();
        let files = self
            .s
            .snapshot
            .files
            .iter()
            .chain(self.s.snapshot.clean.iter().filter(|_| self.s.file_filter == 6))
            .filter(|f| self.s.visible(f, &term))
            .cloned()
            .collect::<Vec<_>>();
        if git && self.cfg.staging_mode == 1 {
            self.combined_files(&list, files);
            self.diff_view(&right);
            if commit {
                self.commit_area(parent, height);
            }
            return;
        }
        let automatic = git && self.cfg.staging_mode == 2;
        let fraction = if automatic {
            let n = files.iter().filter(|f| f.staged()).count() as f64;
            ((30. + 24. * n) / list.h().max(1.)).clamp(0.15, 0.80)
        } else {
            self.fraction("stage", 0.50)
        };
        let (up, down) = self.layout.split(
            &list,
            list.bounds(),
            if automatic { "fluid" } else { "stage" },
            false,
            fraction,
            p.paper,
        );
        for (host, staged) in [(&up, true), (&down, false)] {
            let entries = files
                .iter()
                .filter(|f| {
                    if git {
                        if staged { f.staged() } else { f.pending() }
                    } else {
                        self.s.hg_selected.contains(&f.path) == staged
                    }
                })
                .cloned()
                .collect::<Vec<_>>();
            let title = match (git, staged) {
                (true, true) => "已暂存文件",
                (true, false) if self.s.file_filter == 6 => "工作区文件",
                (true, false) => "未暂存文件",
                (false, true) => "待提交文件",
                (false, false) => "其他文件",
            };
            let bar = child(host, rect(0., 0., host.w(), 29.), p.bar, FLEX_W);
            let title_label = text(
                &bar,
                rect(4., 6., (bar.w() - 197.).max(50.), 18.),
                &format!("{} ({})", title, entries.len()),
                11.7,
                p.fg,
                false,
            );
            title_label.resize(FLEX_W);
            title_label.tip(&format!("{} 个文件", entries.len()));
            let verbs = match (git, staged) {
                (true, true) => ["取消全部", "取消暂存所选"],
                (true, false) => ["全部暂存", "暂存所选"],
                (false, true) => ["移出全部", "移出所选"],
                (false, false) => ["选中全部", "选中所选"],
            };
            let key = if staged { "staged" } else { "pending" };
            let any = entries.iter().any(|f| !f.whole());
            self.list_files(host, key, entries, true);
            let selected = self.chosen_files(key, false).iter().any(|f| !f.whole());
            for (j, key) in (if staged { ["unstageAll", "unstage"] } else { ["stageAll", "stage"] })
                .into_iter()
                .enumerate()
            {
                let (x, w) = match (staged, j) {
                    (true, 0) => (190., 72.),
                    (true, _) => (108., 102.),
                    (_, 0) => (162., 58.),
                    (_, _) => (94., 88.),
                };
                let b = button(&bar, rect(bar.w() - x, 4., w, 21.), verbs[j], key);
                b.resize(RIGHT);
                b.enable(!self.tasks.busy(&self.root()) && if j == 0 { any } else { selected });
            }
            line(&bar, 0., 28., bar.w(), 1., p.line, FLEX_W);
        }
        self.diff_view(&right);
        if commit {
            self.commit_area(parent, height);
        }
    }
    fn combined_files(&mut self, host: &Obj, files: Vec<File>) {
        let mut entries = Vec::with_capacity(files.len());
        let mut staged = 0;
        for mut f in files {
            if f.staged() {
                staged += 1;
                let mut checked = f.clone();
                checked.work = '.';
                entries.push(checked);
                if !f.pending() {
                    continue;
                }
                // A partially staged file has two independently selectable diffs.
                f.index = '.';
                f.previous = None;
            }
            entries.push(f)
        }
        let p = self.pal;
        let bar = child(host, rect(0., 0., host.w(), 29.), p.bar, FLEX_W);
        let n = entries.iter().filter(|f| f.pending() && !f.whole()).count();
        text(
            &bar,
            rect(6., 5., (bar.w() - 158.).max(75.), 20.),
            &format!("已暂存 {staged}  ·  待处理 {n}"),
            11.8,
            p.fg,
            false,
        )
        .resize(FLEX_W);
        for (offset, title, key, count) in
            [(151., "取消全部", "unstageAll", staged), (79., "全部暂存", "stageAll", n)]
        {
            let b = button(&bar, rect(bar.w() - offset, 4., 72., 21.), title, key);
            b.resize(RIGHT);
            b.enable(count > 0 && !self.tasks.busy(&self.root()));
        }
        line(&bar, 0., 28., bar.w(), 1., p.line, FLEX_W);
        self.list_files(host, "combined", entries, true);
    }
    fn commit_area(&mut self, parent: &Obj, h: f64) {
        let p = self.pal;
        let w = parent.w();
        let host = child(parent, rect(0., parent.h() - h, w, h), p.bar, FLEX_W | BOTTOM);
        line(&host, 0., 0., w, 1., p.line, FLEX_W);
        let user = if !self.s.author.is_empty() {
            &self.s.author
        } else if self.s.snapshot.identity.trim().is_empty() || self.s.snapshot.identity == " <>" {
            "设置提交身份…"
        } else {
            &self.s.snapshot.identity
        };
        let user = user.to_string();
        let (name, email) = user.split_once(" <").unwrap_or((&user, ""));
        let icon = self.portrait(rect(10., 11., 25., 25.), name, email.trim_end_matches('>'));
        host.add(&icon);
        text(&host, rect(41., 11., w - 260., 21.), &user, 12.5, p.fg, true).resize(FLEX_W);
        overlay(&host, rect(9., 7., (w - 308.).max(150.), 24.), "本次提交作者", "author")
            .resize(FLEX_W);
        let messages = button(&host, rect(w - 172., 7., 33., 25.), "◷", "messages");
        messages.resize(RIGHT);
        self.layout.keep("messages", messages);
        let btn = button(
            &host,
            rect(w - 136., 7., 129., 25.),
            if self.s.amend { "修改上次提交 ▾" } else { "提交选项 ▾" },
            "commitOptions",
        );
        btn.resize(RIGHT);
        self.layout.keep("commitOptions", btn);
        let box_ = child(&host, rect(40., 38., w - 50., h - 75.), p.line, FLEX_W);
        // Preserve the live text storage, scroll position and undo registrations
        // across async status updates. A new message starts its own undo history.
        let frame = rect(1., 1., box_.w() - 2., box_.h() - 2.);
        let (sc, draft) = if let Some((sc, draft)) =
            self.s.draft_view.take().filter(|(_, v)| contents(v) == self.s.draft)
        {
            set!(sc, removeFromSuperview);
            sc.set_frame(frame);
            sc.bg(p.paper);
            set!(draft,setMinSize:size(0.,frame.size.height));
            draft.bg(p.paper);
            set!(draft,setTextColor:&*color(p.fg));
            box_.add(&sc);
            (sc, draft)
        } else {
            editor(&box_, frame, &self.s.draft, true, false, p.fg, p.paper)
        };
        self.s.draft_view = Some((sc.clone(), draft.clone()));
        sc.resize(FLEX_W);
        set!(draft,setAccessibilityLabel:&*ns("提交说明"));
        self.layout.keep("draft", draft);
        let snap = &self.s.snapshot;
        let branch = if !snap.upstream.is_empty() {
            snap.upstream.clone()
        } else if self.git() {
            format!("{}/{}", snap.remote(), snap.branch)
        } else {
            snap.hg_path(true).to_string()
        };
        let can_push = !snap.remotes.is_empty() && snap.branch != "(detached)";
        let push = check(
            &host,
            rect(39., h - 31., (w - 250.).max(180.), 24.),
            &format!("提交后立即推送到 {branch}"),
            can_push && self.s.push,
            "commitPush",
        );
        push.enable(can_push);
        push.resize(FLEX_W);
        self.layout.keep("commitPush", push);
        let b = button(
            &host,
            rect(w - 103., h - 32., 91., 23.),
            if self.s.amend { "修改提交" } else { "提交" },
            "commit",
        );
        b.resize(RIGHT);
        b.enable(!self.tasks.busy(&self.root()) && !self.s.snapshot.files.iter().any(|f| f.conflict));
    }
    fn list_files(&mut self, parent: &Obj, key: &str, mut files: Vec<File>, work: bool) {
        let p = self.pal;
        let term = self.s.filter.to_lowercase();
        if !work && !term.is_empty() {
            files.retain(|f| f.name().to_lowercase().contains(&term))
        }
        let outline = self.cfg.tree;
        if outline || self.s.sort == 1 {
            files.sort_by(|a, b| a.path.cmp(&b.path))
        } else if self.s.sort == 2 {
            files.sort_by(|a, b| a.path.extension().cmp(&b.path.extension()))
        } else {
            files.sort_by_key(|f| (f.index, f.work))
        }
        let mut tree = Tree::default();
        if outline {
            let mut flat = vec![];
            let mut folders: HashMap<PathBuf, usize> = HashMap::new();
            for f in files {
                let mut parent = None;
                let mut prefix = PathBuf::new();
                let dir = f.path.parent().unwrap_or_else(|| std::path::Path::new(""));
                for part in dir.components() {
                    prefix.push(part);
                    let i = folders.entry(prefix.clone()).or_insert_with(|| {
                        let index = tree.add(parent);
                        flat.push(File { path: prefix.clone(), index: '/', ..Default::default() });
                        index
                    });
                    parent = Some(*i)
                }
                tree.add(parent);
                flat.push(f)
            }
            files = flat;
        }
        let list = Rc::new(files);
        let title = list.clone();
        let staged = key == "staged";
        let is_rev = key == "revisionFiles";
        let combined = key == "combined";
        let active = combined
            || is_rev
            || (if self.git() {
                staged == (self.s.source == Source::Index)
            } else {
                self.s.file.as_ref().is_some_and(|f| self.s.hg_selected.contains(&f.path) == staged)
            });
        let y = if work { 29. } else { 0. };
        let t = Table::new(
            parent,
            rect(0., y, parent.w(), parent.h() - y),
            key,
            24.,
            p.files,
            outline,
            true,
        );
        t.scroll.resize(FILL);
        let rows = list.clone();
        let focused = !work && self.last_table == key;
        t.load(
            list.len(),
            outline.then_some(tree),
            move |i| {
                if combined && title[i].index != '/' {
                    format!(
                        "{} {}",
                        if title[i].staged() { "已暂存" } else { "工作区" },
                        title[i].name()
                    )
                } else {
                    title[i].name()
                }
            },
            move |i, r, on| {
                if on {
                    fill(r, if focused { p.select } else { p.bar });
                    if !focused {
                        fill(rect(0., 0., r.size.width, 1.), p.line);
                        fill(rect(0., r.size.height - 1., r.size.width, 1.), p.line)
                    }
                }
                let on = on && focused;
                let f = &rows[i];
                let staged = staged || combined && f.staged();
                let code = if f.conflict {
                    'U'
                } else if f.index == '/' || staged || is_rev && f.index != '\0' {
                    f.index
                } else {
                    f.work
                };
                let fg = if on { p.selected_text } else { p.fg };
                if code == '/' {
                    symbol("folder", rect(4., 4., 16., 16.), fg)
                } else {
                    file_badge(10., 5., code);
                }
                let name = if outline {
                    path_label(std::path::Path::new(f.path.file_name().unwrap_or_default()))
                } else {
                    f.name()
                };
                print(
                    rect(33., 0., r.size.width - 56., r.size.height),
                    &name,
                    &font(12., false),
                    fg,
                    0,
                );
                if work && code != '/' && !f.whole() {
                    if combined {
                        let x = r.size.width - 22.;
                        round(rect(x, 5., 14., 14.), 3., if staged { p.blue } else { p.muted });
                        if staged {
                            print(rect(x, 4., 14., 16.), "✓", &font(11., true), 0xffffff, 1)
                        } else {
                            round(rect(x + 1., 6., 12., 12.), 2., p.paper)
                        }
                        return;
                    }
                    round(
                        rect(r.size.width - 21., 5., 14., 14.),
                        2.,
                        if p.dark { p.line } else { 0xeeeeee },
                    );
                    print(
                        rect(r.size.width - 23., 1., 19., 22.),
                        if staged { "−" } else { "+" },
                        &font(16., true),
                        if on { fg } else { p.muted },
                        1,
                    );
                }
            },
        );
        let rows = list.clone();
        let bare = self.repo.as_ref().is_some_and(|r| r.bare);
        let git = self.git();
        t.contextual(move |i, n| {
            let Some(file) = rows.get(i) else { return vec![] };
            let staged = staged || combined && file.staged();
            let folder = file.index == '/';
            let mut items = vec![];
            if is_rev {
                if !bare && !folder {
                    items.push(("还原此版本…", "fileRestore"))
                }
                if !folder && n == 1 {
                    items.push((
                        if file.index == 'D' {
                            "导出删除前的文件…"
                        } else {
                            "导出此版本…"
                        },
                        "exportFile",
                    ))
                }
            } else {
                if !file.whole() {
                    if !combined || !folder {
                        items.push(if staged {
                            ("取消暂存", "unstage")
                        } else {
                            ("暂存", "stage")
                        });
                    } else {
                        items.extend([("暂存", "stage"), ("取消暂存", "unstage")])
                    }
                    if file.conflict {
                        items.extend([("解决冲突…", "resolve"), ("外部合并…", "externalMerge")])
                    } else {
                        items.push(("丢弃更改…", "discard"))
                    }
                }
                if file.work == '?' && n == 1 {
                    items.push(("忽略…", "ignore"))
                }
                if !file.untracked() && !file.conflict {
                    items.push(("停止跟踪…", "untrack"))
                }
                if git && !file.whole() && !file.conflict && !bare {
                    items.push(("贮藏所选文件…", "stashSelected"))
                }
            }
            if !items.is_empty() {
                items.push(("-", ""))
            }
            if !folder && n == 1 {
                if is_rev || staged && git {
                    items.push((
                        if file.index == 'D' { "打开删除前的版本" } else { "打开此版本" },
                        "openVersion",
                    ))
                }
                items.push(("快速查看", "quick"));
                if !bare {
                    if file.work != 'D' && file.index != 'D' {
                        items.extend([("打开工作区文件", "openFile"), ("在访达中显示", "revealFile")]);
                    }
                    if !file.untracked() && !file.whole() {
                        items.push(("外部比较", "externalDiff"))
                    }
                }
                if !file.untracked() {
                    items.extend([("查看历史", "fileLog"), ("逐行追溯", "blame")]);
                }
            }
            items.push(("复制路径", "copyPath"));
            if !file.whole() {
                items.push(("创建补丁…", "createPatch"))
            }
            items
        });
        if active {
            let selected = self.s.selected_paths.iter().collect::<std::collections::HashSet<_>>();
            let sel: Vec<_> = list
                .iter()
                .enumerate()
                .filter(|(_, f)| {
                    selected.contains(&f.path)
                        && (!combined || f.staged() == (self.s.source == Source::Index))
                })
                .map(|(i, _)| i)
                .collect();
            t.select(&sel, false);
        }
        self.file_sets.insert(key.into(), list);
        self.layout.table(key, t);
    }
}
pub fn file_badge(x: f64, y: f64, c: char) {
    let (glyph, rgb) = match c {
        '=' => ("✓", 0x7c94a9),
        'A' => ("+", 0x289445),
        'D' => ("−", 0xc94944),
        '?' => ("?", 0x91a0b0),
        '!' => ("×", 0x93979d),
        'R' | 'C' => ("↗", 0x4079bd),
        'U' => ("!", 0xcf532b),
        _ => ("╱", 0xffab00),
    };
    let b = rect(x, y, 14., 14.);
    round(b, 3., rgb);
    print(b, glyph, &font(11., true), 0xffffff, 1);
}

impl App {
    pub fn can_patch(&self) -> bool {
        self.repo.as_ref().is_some_and(|r| r.is_git() && !r.bare && !self.tasks.busy(&r.root))
            && self.s.file.as_ref().is_some_and(|f| !f.whole() && !f.conflict)
            && !self.cfg.ignore_spaces
            && !self.s.patch.truncated
            && !self.s.patch.binary
            && self.s.patch.lines.iter().any(|line| line.kind == LineKind::Hunk)
    }
    fn diff_view(&mut self, parent: &Obj) {
        let p = self.pal;
        if self.s.file.is_none() {
            let msg = if self.page == Page::Status && self.s.initialized && !self.s.changed() {
                "没有需要提交的更改"
            } else {
                "选择文件查看差异"
            };
            let label = text(
                parent,
                rect(0., parent.h() / 2. - 12., parent.w(), 25.),
                msg,
                14.,
                p.muted,
                false,
            );
            set!(label,setAlignment:1isize);
            label.resize(FLEX_W | 8 | 32);
            return;
        }
        let bar = child(parent, rect(0., 0., parent.w(), 29.), p.bar, FLEX_W);
        if let Some(f) = self.s.file.as_ref() {
            let code = if f.conflict {
                'U'
            } else if self.s.source == Source::Work || f.index == '\0' {
                f.work
            } else {
                f.index
            };
            let badge = canvas(rect(4., 7., 15., 15.), Rc::new(move |_, _| file_badge(0., 0., code)));
            bar.add(&badge)
        }
        let name = self.s.file.as_ref().map(|f| path_label(&f.path)).unwrap_or_else(|| "差异".into());
        let label = text(&bar, rect(23., 6., bar.w() - 141., 19.), &name, 11.6, p.fg, false);
        label.resize(FLEX_W);
        label.tip(&name);
        for (i, (s, key)) in [("⚙ ▾", "diffOptions"), ("•••", "fileMenu")].into_iter().enumerate()
        {
            let b = button(&bar, rect(bar.w() - 104. + i as f64 * 44., 3., 43., 23.), s, key);
            b.resize(RIGHT);
            self.layout.keep(key, b);
        }
        line(&bar, 0., 28., bar.w(), 1., p.line, FLEX_W);
        if self.s.annotations.is_some() {
            self.annotation_view(parent);
            return;
        }
        if self.s.images.is_some() && self.image_view(parent) {
            return;
        }
        let patch = self.s.patch.clone();
        if patch.raw.is_empty() || patch.binary {
            let msg = if self.tasks.has(super::tasks::Slot::Diff, &self.root()) {
                "正在读取差异…"
            } else if patch.binary {
                "二进制文件 · 可使用快速查看或外部比较"
            } else if self.s.file.as_ref().is_some_and(File::whole) {
                "空文件"
            } else {
                "没有可显示的文本差异"
            };
            let l = text(parent, rect(9., 47., parent.w() - 20., 23.), msg, 12., p.muted, false);
            l.resize(FLEX_W);
            return;
        }
        let line_h = self.cfg.font_size + 2.;
        let y = if patch.truncated { 54. } else { 29. };
        if patch.truncated {
            text(
                parent,
                rect(10., 31., parent.w() - 15., 20.),
                "差异已截断，请使用外部比较查看完整内容。",
                12.,
                p.muted,
                false,
            );
        }
        let table = Table::new(
            parent,
            rect(0., y, parent.w(), parent.h() - y),
            "diff",
            line_h,
            p.code,
            false,
            true,
        );
        table.scroll.resize(FILL);
        let mut ids = vec![];
        let mut longest = 0.0f64;
        let font_size = self.cfg.font_size;
        let face = mono(font_size - 0.5);
        let numbers = mono(font_size - 1.5);
        let spaces = self.cfg.visible_spaces;
        let wrap = self.cfg.wrap_diff;
        let count = patch.lines.iter().filter_map(|l| l.old.max(l.new)).max().unwrap_or(1);
        let attr = attributes(&face, p.fg);
        let num_width: NSSize =
            send!(ns(&count.to_string()),sizeWithAttributes:&*attributes(&numbers,p.fg));
        let column = 31f64.max(num_width.width.ceil() + 5.).min((parent.w() - 70.) / 2.);
        let gutter = 2. * column + 1.;
        let available = (parent.w() - gutter - 6.).max(30.);
        let advance = |text: &str| {
            let measured: NSSize = send!(ns(text),sizeWithAttributes:&*attr);
            measured.width
        };
        let widths = FixedWidths {
            latin: advance("M"),
            han: advance("中"),
            space: advance(if spaces { "·" } else { " " }),
            tab: advance(if spaces { "→   " } else { "    " }),
        };
        let has_hunks = patch.lines.iter().any(|l| l.kind == LineKind::Hunk);
        for (idx, l) in patch.lines.iter().enumerate() {
            if has_hunks && l.kind == LineKind::Meta {
                continue;
            }
            if !wrap && l.kind != LineKind::Hunk {
                let raw = patch.line(idx);
                let bytes = &raw[..raw.len().min(16384)];
                let bound = bytes.len() as f64 * widths.latin;
                if bound > longest.max(available) || bytes.contains(&b'\t') {
                    let width = widths
                        .measure(bytes)
                        .unwrap_or_else(|| advance(&code_text(patch.text(idx), spaces)));
                    longest = longest.max(width.ceil());
                }
            }
            ids.push(idx);
        }
        let mut headings = HashMap::new();
        let mut styles = Vec::with_capacity(ids.len());
        for (row, &idx) in ids.iter().enumerate() {
            let header = patch.lines[idx].kind == LineKind::Hunk;
            if header {
                let raw = patch.text(idx);
                let mut range =
                    raw.split_whitespace().nth(2).unwrap_or("+1").trim_start_matches('+').split(',');
                let start = range.next().and_then(|n| n.parse::<usize>().ok()).unwrap_or(1);
                let len = range.next().and_then(|n| n.parse::<usize>().ok()).unwrap_or(1);
                headings.insert(
                    row,
                    format!(
                        "差异块 {}  ·  第 {}–{} 行",
                        headings.len() + 1,
                        start,
                        start.saturating_add(len.saturating_sub(1))
                    ),
                );
            }
            let mut height = if header { line_h + 10. } else { line_h };
            if wrap && !header {
                let bytes = patch.line(idx);
                if (bytes.len() as f64 * widths.latin * 1.5 > available || bytes.contains(&b'\t'))
                    && widths.measure(bytes).is_none_or(|w| w.ceil() + 2. > available)
                {
                    let s = ns(&code_text(patch.text(idx), spaces));
                    let estimate: Rect = send!(s,boundingRectWithSize:size(available,1e7),options:3usize,attributes:&*attr,context:Option::<&objc2::runtime::AnyObject>::None);
                    height = height.max(estimate.size.height.ceil());
                }
            }
            styles.push(RowStyle { height, color: None, disclosure: false });
        }
        table.style(styles);
        let ids = Rc::new(ids);
        let names = ids.clone();
        let original = patch.clone();
        let editable = self.can_patch();
        self.layout.rendered_diff = Some(patch.clone());
        let action = match self.s.source {
            Source::Work => "暂存块",
            Source::Index => "取消暂存块",
            Source::Revision { .. } => "反向应用块",
        };
        if wrap {
            set!(table.scroll,setHasHorizontalScroller:false)
        } else {
            table.width(parent.w().max(gutter + 17. + longest));
        }
        let viewport = table.watch_horizontal_scroll();
        table.load(ids.len(),None,move|i|original.text(names[i]),move|row,r,on|{
            let i=ids[row];let l=&patch.lines[i];
            let fg=if on{p.selected_text}else{p.fg};
            let muted=if on{fg}else{p.muted};
            let bg=if on{p.select}else{match l.kind{LineKind::Added=>p.added,LineKind::Deleted=>p.removed,LineKind::Hunk=>p.bar,_=>p.code}};
            fill(r,bg);
            let h=r.size.height;
            let (left,visible)=viewport.get();
            if l.kind==LineKind::Hunk{
                if !on{fill(r,p.paper)}
                fill(rect(left+gutter,0.,1.,h),p.line);fill(rect(0.,h-1.,r.size.width,1.),p.line);
                print(rect(left+gutter+5.,0.,(visible-gutter-106.).max(10.),h),&headings[&row],&font(font_size,false),muted,0);
                if editable{
                    let b=hunk_button(left+visible,h);
                    round(b,2.,if p.dark{0x495769}else{0xe0e3e8});
                    print(b,action,&font(10.5,false),p.fg,1)
                }
                return
            }
            let code=code_text(patch.text(i),spaces);
            if wrap&&h>line_h{
                let b=rect(gutter+3.,0.,available,h);
                set!(ns(&code),drawWithRect:b,options:3usize,attributes:&*attributes(&face,fg),context:Option::<&objc2::runtime::AnyObject>::None);
            }else{
                print(rect(gutter+3.,0.,r.size.width-gutter-3.,h),&code,&face,fg,0);
            }
            fill(rect(left,0.,gutter,h),if on{bg}else{p.paper});
            for (j,v) in [l.old,l.new].into_iter().enumerate(){
                if let Some(n)=v{print(rect(left+j as f64*column+2.,0.,column-1.,line_h),&n.to_string(),&numbers,muted,0);}
            }
            fill(rect(left+gutter,0.,1.,h),p.line);
        });
        let mut cmds = vec![];
        if editable {
            cmds.extend([("处理选中行", "applyLines"), ("处理整个差异块", "applyHunk")]);
            if self.s.source == Source::Work {
                cmds.extend([("丢弃选中行…", "discardLines"), ("丢弃整个块…", "discardHunk")]);
            }
        }
        cmds.extend([
            ("复制选中行", "copyLines"),
            ("外部比较", "externalDiff"),
            ("创建补丁…", "createPatch"),
        ]);
        table.menu(&menu::context(&cmds));
        self.layout.table("diff", table);
    }
}
