use super::{
    app::*,
    art::*,
    menu,
    native::*,
    table::{RowStyle, Table, Tree},
    tasks::Slot,
};
use gitaa::vcs::{
    patch::LineKind,
    repo::{File, Source, path_label},
};
use objc2::{class, msg_send, runtime::AnyObject};
use std::{collections::HashMap, path::PathBuf, rc::Rc};

pub(super) const STATUS_FILTERS: [&str; 7] = [
    "待处理文件，按状态排序",
    "已修改和已跟踪文件",
    "仅未跟踪文件",
    "仅冲突文件",
    "仅已忽略文件",
    "仅已暂存文件",
    "所有文件（含未修改）",
];
pub(super) const FILE_SORTS: [&str; 3] = ["按文件状态排序", "按路径排序", "按扩展名排序"];

fn toolbar_symbol(parent: &Obj, frame: Rect, icon: &str, title: &str, cmd: &str) -> Obj {
    let b = button(parent, frame, title, cmd);
    let image: Option<Obj> = unsafe {
        msg_send![class!(NSImage),imageWithSystemSymbolName:&*ns(icon),accessibilityDescription:Option::<&NSString>::None]
    };
    if let Some(image) = image {
        let config: Obj = unsafe {
            msg_send![class!(NSImageSymbolConfiguration),configurationWithPointSize:16.0f64,weight:0.0f64]
        };
        set!(b,setImage:&*image);
        set!(b,setSymbolConfiguration:&*config);
        set!(b,setImagePosition:if title.is_empty() { 1usize } else { 2usize });
    }
    b
}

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

fn is_keyword(word: &str) -> bool {
    matches!(
        word,
        "fn" | "let"
            | "if"
            | "else"
            | "pub"
            | "struct"
            | "enum"
            | "mut"
            | "return"
            | "use"
            | "self"
            | "Self"
            | "impl"
            | "true"
            | "false"
            | "match"
            | "for"
            | "while"
            | "loop"
            | "const"
            | "static"
            | "mod"
            | "trait"
            | "where"
            | "async"
            | "await"
            | "def"
            | "class"
            | "import"
            | "from"
            | "function"
            | "var"
            | "export"
            | "default"
            | "type"
            | "interface"
            | "assert_eq"
            | "assert"
    )
}

fn syntax_attributed(code: &str, face: &Font, p: Palette) -> Obj {
    let base = attributes(face, p.fg);
    let attr: Obj = unsafe {
        let a: objc2::rc::Allocated<AnyObject> = msg_send![class!(NSMutableAttributedString), alloc];
        msg_send![a, initWithString: &*ns(code), attributes: &*base]
    };
    if code.len() > 2048 {
        return attr;
    }
    let bytes = code.as_bytes();
    let mut i = 0usize;
    let mut utf16_pos = 0usize;
    let paint = |start_u16: usize, len_u16: usize, rgb: u32| {
        if len_u16 == 0 {
            return;
        }
        let range = objc2_foundation::NSRange::new(start_u16, len_u16);
        set!(attr, addAttribute: &*ns("NSColor"), value: &*color(rgb), range: range);
    };
    while i < bytes.len() {
        let b = bytes[i];
        // Line comment (`//` or `# `)
        if (b == b'/' && bytes.get(i + 1) == Some(&b'/'))
            || (b == b'#' && bytes.get(i + 1) == Some(&b' '))
        {
            let rest = &code[i..];
            paint(utf16_pos, rest.encode_utf16().count(), p.code_ln);
            break;
        }
        // String literal
        if b == b'"' || b == b'\'' {
            let quote = b;
            let start = utf16_pos;
            let mut j = i + 1;
            while j < bytes.len() {
                if bytes[j] == b'\\' && j + 1 < bytes.len() {
                    j += 2;
                    continue;
                }
                if bytes[j] == quote {
                    j += 1;
                    break;
                }
                j += 1;
            }
            let seg = &code[i..j];
            let len_u16 = seg.encode_utf16().count();
            paint(start, len_u16, p.code_str);
            utf16_pos += len_u16;
            i = j;
            continue;
        }
        // Identifier / keyword / call
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = utf16_pos;
            let mut j = i + 1;
            while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                j += 1;
            }
            let word = &code[i..j];
            let len_u16 = j - i;
            if is_keyword(word) {
                paint(start, len_u16, p.code_kw);
            } else if matches!(bytes.get(j), Some(b'(' | b'<'))
                || (bytes.get(j) == Some(&b':') && bytes.get(j + 1) == Some(&b':'))
            {
                paint(start, len_u16, p.code_fn);
            }
            utf16_pos += len_u16;
            i = j;
            continue;
        }
        let ch = code[i..].chars().next().unwrap();
        utf16_pos += ch.len_utf16();
        i += ch.len_utf8();
    }
    attr
}

fn draw_syntax_line(r: Rect, code: &str, face: &Font, p: Palette, wrap: bool, line_h: f64, left: f64) {
    // Clip scrolled text before the translucent, pinned line numbers and sign.
    let clip = rect(r.origin.x + left, r.origin.y, r.size.width - left, r.size.height);
    if clip.size.width < 1. || clip.size.height < 1. || code.is_empty() {
        return;
    }
    let attr = syntax_attributed(code, face, p);
    let dim: NSSize = send!(attr, size);
    unsafe {
        let _: () = msg_send![class!(NSGraphicsContext), saveGraphicsState];
        let _: () = msg_send![class!(NSBezierPath), clipRect: clip];
        if wrap && r.size.height > line_h {
            let _: () = msg_send![&*attr, drawWithRect: r, options: 3usize, context: Option::<&AnyObject>::None];
        } else {
            let y = r.origin.y + (r.size.height - dim.height) / 2.;
            let _: () = msg_send![&*attr, drawAtPoint: pt(r.origin.x.round(), y.round())];
        }
        let _: () = msg_send![class!(NSGraphicsContext), restoreGraphicsState];
    }
}

pub(super) fn hunk_button(right: f64, height: f64) -> Rect {
    rect(right - 102., 4., 86., (height - 8.).max(18.))
}

fn transparent_editor(scroll: &Obj, text: &Obj) {
    set!(scroll, setDrawsBackground: false);
    let clip: Obj = send!(scroll, contentView);
    set!(clip, setDrawsBackground: false);
    set!(text, setDrawsBackground: false);
}
fn file_kind_icon(path: &std::path::Path, r: Rect, p: Palette) {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if matches!(ext, "rs" | "swift" | "ts" | "tsx" | "js" | "py" | "c" | "h" | "go") {
        let col = if ext == "rs" { 0xdf702f } else { p.blue };
        symbol("chevron.left.forwardslash.chevron.right", r, col);
    } else {
        symbol("doc.text", r, p.blue);
    }
}

impl App {
    pub fn revision_files(&mut self, parent: &Obj) {
        let p = self.pal;
        let (left, right) =
            self.layout.split(parent, parent.bounds(), "diff", true, self.fraction("diff", 0.41));
        let (summary, files) =
            self.layout.split(&left, left.bounds(), "details", false, self.fraction("details", 0.44));
        let (sc, tx) = editor(
            &summary,
            rect(8., 6., (summary.w() - 16.).max(40.), (summary.h() - 12.).max(30.)),
            &self.s.detail.description,
            false,
            false,
            p.fg,
            p.paper,
        );
        transparent_editor(&sc, &tx);
        sc.resize(FILL);
        set!(tx,setAccessibilityLabel:&*ns("提交详情"));
        set!(sc,setScrollerStyle:0isize);
        set!(sc,setAutohidesScrollers:true);
        set!(tx,setDelegate:&*super::target());
        self.layout.keep("description", tx.clone());
        set!(tx,setTextContainerInset:size(6.,6.));
        let container: Obj = send!(tx, textContainer);
        set!(container,setLineFragmentPadding:0.0f64);
        set!(tx,setFont:&*font(12.2,false));
        let storage: Obj = send!(tx, textStorage);
        let mut offset = 0;
        let selected = self.s.selected_commit();
        let mut seen_blank = false;
        let mut styled_subject = false;
        for row in self.s.detail.description.lines().take(16) {
            let len_u16 = row.encode_utf16().count();
            if row.is_empty() {
                seen_blank = true;
            } else if seen_blank && !styled_subject {
                styled_subject = true;
                let range = objc2_foundation::NSRange::new(offset, len_u16);
                set!(storage,addAttribute:&*ns("NSFont"),value:&*font(14.,true),range:range);
            } else if !seen_blank && let Some((key, _)) = row.split_once(':') {
                let range = objc2_foundation::NSRange::new(offset, key.encode_utf16().count() + 1);
                set!(storage,addAttribute:&*ns("NSFont"),value:&*font(12.,true),range:range);
                set!(storage,addAttribute:&*ns("NSColor"),value:&*color(p.muted),range:range);
            }
            if !seen_blank
                && let Some(parents) = row.strip_prefix("父级: ")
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
            offset += len_u16 + 1;
        }
        if let Some(commit) = selected {
            let area: Obj = unsafe {
                objc2::msg_send![objc2::class!(NSBezierPath),bezierPathWithRect:rect((summary.w()-68.).max(0.),0.,64.,48.)]
            };
            let exclude: Obj =
                unsafe { objc2::msg_send![objc2::class!(NSArray),arrayWithObject:&*area] };
            set!(container,setExclusionPaths:&*exclude);
            let frame = rect((summary.w() - 50.).max(0.), 10., 36., 36.);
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
        let bar = p.surface(&files, rect(0., 0., files.w(), 36.), p.bar, FLEX_W);
        self.filter_strip(&bar, false);
        self.list_files(&files, "revisionFiles", self.s.detail.files.clone(), false, 36.);
        self.diff_view(&right);
    }
    fn filter_strip(&mut self, bar: &Obj, work: bool) {
        let p = self.pal;
        let h = bar.h();
        let cy = ((h - 24.) / 2.).round();
        let choices: &[&str] = if work { &STATUS_FILTERS } else { &FILE_SORTS };
        let picker_w = if work { 198. } else { 128. };
        let picker = popup(
            bar,
            rect(8., cy, picker_w, 24.),
            choices,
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
            rect(8. + picker_w + 4., cy, 48., 24.),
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
            button(bar, rect(8. + picker_w + 56., cy, 88., 24.), "结束对比", "changesOnly");
        }
        let mut left = 8. + picker_w + 56. + if close { 94. } else { 0. };
        if !work && !close && bar.w() > 360. && !self.s.detail.oid.is_empty() {
            let n = self.s.detail.files.len();
            let (stat, help) = if let Some(count) = self.s.stats {
                let label = format!("{n} 文件  +{} −{}", count.added, count.deleted);
                let description = format!(
                    "{n} 个文件，新增 {} 行，删除 {} 行，二进制文件 {} 个。点按查看提交统计。",
                    count.added, count.deleted, count.binary
                );
                (label, description)
            } else {
                (format!("{n} 文件"), "查看提交统计".into())
            };
            let width = (bar.w() - left - 104.).clamp(82., 144.);
            let b = flat(bar, rect(left, cy + 1., width, 22.), &stat, "commitInfo");
            set!(b,setFont:&*font(11.5,false));
            set!(b,setContentTintColor:&*color(p.muted));
            b.tip(&help);
            set!(b,setAccessibilityLabel:&*ns(&help));
            self.layout.keep("summaryStats", b);
            left += width + 4.;
        }
        if bar.w() > left + 64. {
            let w = (bar.w() - left - 10.).min(if work { 246. } else { 184. });
            let find = input(
                bar,
                rect(bar.w() - w - 10., cy, w, 24.),
                &self.s.filter,
                "搜索文件",
                "filter",
                true,
            );
            find.resize(FLEX_W);
            self.layout.keep("filter", find);
        }
        line(bar, 0., h - 1., bar.w(), 1., p.line, FLEX_W);
    }
    pub fn work_files(&mut self, parent: &Obj, commit: bool) {
        let p = self.pal;
        let frozen = !self.s.snapshot.operation.is_empty();
        let top_h = if self.log_row_height() <= 29. { 36. } else { 40. };
        let top = p.surface(parent, rect(0., 0., parent.w(), top_h), p.files, FLEX_W);
        self.filter_strip(&top, true);
        let height = if commit { 142_f64.min((parent.h() - 170.).max(108.)) } else { 0. };
        let banner_h = 34.;
        let y = if frozen { top_h + banner_h } else { top_h };
        if frozen {
            let state = p.surface(parent, rect(0., top_h, parent.w(), banner_h), p.select, FLEX_W);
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
            let conflict_n = self.s.snapshot.files.iter().filter(|f| f.conflict).count();
            let detail = if conflict_n > 0 {
                format!("{operation} 进行中  ·  {conflict_n} 个冲突待解决")
            } else {
                format!("{operation} 进行中  ·  等待继续")
            };
            text(&state, rect(14., 7., (state.w() - 318.).max(132.), 20.), &detail, 12.5, p.fg, true);
            let action = if self.s.snapshot.operation == "bisect" {
                ("跳过当前提交", "skip")
            } else if conflict_n > 0 {
                ("解决冲突…", "resolve")
            } else {
                ("重开冲突…", "reopenConflict")
            };
            for (n, (label, key)) in
                [("继续", "continue"), ("终止…", "abort"), action].into_iter().enumerate()
            {
                let b =
                    button(&state, rect(state.w() - 302. + n as f64 * 98., 5., 92., 24.), label, key);
                b.resize(RIGHT);
                b.enable(self.enabled(key));
            }
            line(&state, 0., banner_h - 1., state.w(), 1., p.line, FLEX_W);
        }
        let (list, right) = self.layout.split(
            parent,
            rect(0., y, parent.w(), (parent.h() - height - y).max(80.)),
            "diff",
            true,
            self.fraction("diff", 0.41),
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
        let key = if git && self.cfg.staging_mode == 2 { "fluid" } else { "stage" };
        let (up, down) = self.layout.split(&list, list.bounds(), key, false, self.fraction(key, 0.46));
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
                (true, true) => "已暂存",
                (true, false) if self.s.file_filter == 6 => "工作区文件",
                (true, false) => "未暂存",
                (false, true) => "已选择",
                (false, false) => "未选择",
            };
            let bar_h = 34.;
            let bar = p.surface(host, rect(0., 0., host.w(), bar_h), p.bar, FLEX_W);
            let n_files = entries.len();
            let header_view = canvas(
                rect(12., 0., (bar.w() - 196.).max(80.), bar_h),
                Rc::new(move |r, _| {
                    print(rect(0., 0., 72., r.size.height), title, &font(12., true), p.fg, 0);
                    let count_str = n_files.to_string();
                    let tw = (title.chars().count() as f64 * 12.5 + 8.).max(44.);
                    let bw = (12. + count_str.len() as f64 * 6.).max(20.);
                    let br = rect(tw, (r.size.height - 18.) / 2., bw, 18.);
                    round(br, 9., p.soft);
                    print(br, &count_str, &font(11., true), p.muted, 1);
                }),
            );
            header_view.resize(FLEX_W);
            header_view.tip(&format!("{n_files} 个文件"));
            bar.add(&header_view);
            let verbs = match (git, staged) {
                (true, true) => ["取消全部", "取消暂存所选"],
                (true, false) => ["全部暂存", "暂存所选"],
                (false, true) => ["全不选", "移出所选"],
                (false, false) => ["全选", "选中所选"],
            };
            let key = if staged { "staged" } else { "pending" };
            let any = entries.iter().any(|f| !f.whole());
            self.list_files(host, key, entries, true, bar_h);
            let selected = self.chosen_files(key, false).iter().any(|f| !f.whole());
            for (j, cmd_key) in (if staged { ["unstageAll", "unstage"] } else { ["stageAll", "stage"] })
                .into_iter()
                .enumerate()
            {
                let (x, w) = match (staged, j) {
                    (true, 0) => (186., 70.),
                    (true, _) => (110., 102.),
                    (_, 0) => (162., 62.),
                    (_, _) => (94., 86.),
                };
                let b = flat(&bar, rect(bar.w() - x, 6., w, 22.), verbs[j], cmd_key);
                set!(b, setContentTintColor: &*color(p.blue));
                b.resize(RIGHT);
                b.enable(!self.tasks.busy(&self.root()) && if j == 0 { any } else { selected });
            }
            line(&bar, 0., bar_h - 1., bar.w(), 1., p.line, FLEX_W);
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
        let bar_h = 34.;
        let bar = p.surface(host, rect(0., 0., host.w(), bar_h), p.bar, FLEX_W);
        let n = entries.iter().filter(|f| f.pending() && !f.whole()).count();
        text(
            &bar,
            rect(12., 7., (bar.w() - 166.).max(75.), 20.),
            &format!("已暂存 {staged}  ·  未暂存 {n}"),
            12.,
            p.fg,
            true,
        )
        .resize(FLEX_W);
        for (offset, title, key, count) in
            [(154., "取消全部", "unstageAll", staged), (80., "全部暂存", "stageAll", n)]
        {
            let b = flat(&bar, rect(bar.w() - offset, 6., 70., 22.), title, key);
            set!(b, setContentTintColor: &*color(p.blue));
            b.resize(RIGHT);
            b.enable(count > 0 && !self.tasks.busy(&self.root()));
        }
        line(&bar, 0., bar_h - 1., bar.w(), 1., p.line, FLEX_W);
        self.list_files(host, "combined", entries, true, bar_h);
    }
    fn commit_area(&mut self, parent: &Obj, h: f64) {
        let p = self.pal;
        let w = parent.w();
        let host = p.surface(parent, rect(0., parent.h() - h, w, h), p.bar, FLEX_W | BOTTOM);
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
        let email_clean = email.trim_end_matches('>');
        let icon = self.portrait(rect(14., 9., 22., 22.), name, email_clean);
        host.add(&icon);
        let name_face = font(12.5, true);
        let name_dim: NSSize = send!(ns(name), sizeWithAttributes: &*attributes(&name_face, p.fg));
        let name_w = (name_dim.width.ceil() + 6.).clamp(36., 200.);
        text(&host, rect(42., 10., name_w, 20.), name, 12.5, p.fg, true);
        if !email_clean.is_empty() {
            text(
                &host,
                rect(
                    46. + name_w,
                    10.,
                    (w - if self.git() { 306. } else { 260. } - name_w).max(0.),
                    20.,
                ),
                email_clean,
                12.,
                p.muted,
                false,
            )
            .resize(FLEX_W);
        }
        overlay(&host, rect(12., 7., (w - 280.).max(150.), 26.), "本次提交作者", "author")
            .resize(FLEX_W);
        if self.git() {
            let running = self.tasks.has(Slot::Ai, &self.root());
            let staged = self.s.snapshot.count(true) > 0;
            let ai = button(
                &host,
                rect(w - 250., 7., 68., 24.),
                if running {
                    "取消生成"
                } else if is_chinese() {
                    "AI生成"
                } else {
                    "AI Gen"
                },
                "aiGen",
            );
            ai.resize(RIGHT);
            ai.enable(running || staged && !self.tasks.busy(&self.root()));
            ai.tip(if running {
                "取消 AI 生成"
            } else if staged {
                "AI 生成提交说明"
            } else {
                "请先暂存更改"
            });
            set!(ai,setAccessibilityLabel:&*ns(if running { "取消 AI 生成" } else { "AI 生成提交说明" }));
            self.layout.keep("aiGen", ai);
        }
        let messages = toolbar_symbol(&host, rect(w - 178., 7., 34., 24.), "clock", "", "messages");
        messages.resize(RIGHT);
        self.layout.keep("messages", messages);
        let opt_btn = button(
            &host,
            rect(w - 140., 7., 126., 24.),
            if self.s.amend { "修改上次提交 ▾" } else { "提交选项 ▾" },
            "commitOptions",
        );
        opt_btn.resize(RIGHT);
        self.layout.keep("commitOptions", opt_btn);
        let box_r = rect(14., 38., (w - 28.).max(120.), (h - 78.).max(44.));
        let box_ = canvas(
            box_r,
            Rc::new(move |r, _| {
                round_alpha(r, 7., p.paper, p.content_opacity());
                stroke_round(
                    rect(0.5, 0.5, r.size.width - 1., r.size.height - 1.),
                    7.,
                    1.,
                    p.line,
                    1.0,
                );
            }),
        );
        box_.resize(FLEX_W);
        host.add(&box_);
        // Preserve the live text storage, scroll position and undo registrations
        // across async status updates. A new message starts its own undo history.
        let frame = rect(3., 3., (box_r.size.width - 6.).max(60.), (box_r.size.height - 6.).max(32.));
        let (sc, draft) = if let Some((sc, draft)) =
            self.s.draft_view.take().filter(|(_, v)| contents(v) == self.s.draft)
        {
            set!(sc, removeFromSuperview);
            sc.set_frame(frame);
            sc.bg(p.paper);
            set!(draft,setMinSize:size(0.,frame.size.height));
            draft.bg(p.paper);
            set!(draft,setFont:&*font(13.,false));
            set!(draft,setTextColor:&*color(p.fg));
            box_.add(&sc);
            (sc, draft)
        } else {
            let (sc, draft) = editor(&box_, frame, &self.s.draft, true, false, p.fg, p.paper);
            set!(draft,setFont:&*font(13.,false));
            (sc, draft)
        };
        transparent_editor(&sc, &draft);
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
        let btn_w = 96.;
        let cancel_x = w - 14. - btn_w - 8. - 88.;
        let push = check(
            &host,
            rect(14., h - 32., (cancel_x - 22.).max(0.), 24.),
            &format!("提交后立即推送到 {branch}"),
            can_push && self.s.push,
            "commitPush",
        );
        push.enable(can_push);
        push.resize(FLEX_W);
        self.layout.keep("commitPush", push);
        let staged_n = if self.git() { snap.count(true) } else { self.s.hg_selected.len() };
        let commit_label = if self.s.amend {
            "修改提交".to_owned()
        } else if staged_n > 0 {
            format!("提交 ({staged_n})")
        } else {
            "提交".to_owned()
        };
        let busy = self.tasks.busy(&self.root());
        let cancel = cancel_button(
            &host,
            rect(cancel_x, h - 34., 88., 28.),
            "cancelCommit",
            "退出提交，保留提交说明、暂存和工作区改动（Esc）",
        );
        cancel.enable(!busy);
        cancel.resize(RIGHT);
        self.layout.keep("cancelCommit", cancel);
        let enabled = !busy && !snap.files.iter().any(|f| f.conflict);
        let commit_title = commit_label.clone();
        let pill = canvas(
            rect(w - btn_w - 14., h - 34., btn_w, 28.),
            Rc::new(move |r, _| {
                round(r, 9., if enabled { p.accent } else { p.soft });
                print(r, &commit_title, &font(12.5, true), if enabled { 0xffffff } else { p.hint }, 1);
            }),
        );
        pill.resize(RIGHT);
        host.add(&pill);
        let b = overlay(&pill, pill.bounds(), &commit_label, "commit");
        b.enable(enabled);
        self.layout.keep("commit", b);
    }
    fn list_files(&mut self, parent: &Obj, key: &str, mut files: Vec<File>, work: bool, y: f64) {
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
        let row_h = if self.log_row_height() <= 29. { 26. } else { 30. };
        let t = Table::new_transparent(
            parent,
            rect(0., y, parent.w(), (parent.h() - y).max(20.)),
            key,
            row_h,
            outline,
            true,
        );
        t.scroll.resize(FILL);
        let rows = list.clone();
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
                let h = r.size.height;
                let w = r.size.width;
                if on {
                    p.selection(r);
                }
                let f = &rows[i];
                let staged = staged || combined && f.staged();
                let code = if f.conflict {
                    'U'
                } else if f.index == '/' || staged || is_rev && f.index != '\0' {
                    f.index
                } else {
                    f.work
                };
                let fg = p.fg;
                if code == '/' {
                    symbol("folder", rect(12., (h - 15.) / 2., 15., 15.), p.blue);
                } else {
                    file_kind_icon(&f.path, rect(12., (h - 15.) / 2., 15., 15.), p);
                }
                let action_space = if work && code != '/' && !f.whole() { 26. } else { 0. };
                let badge_space = if code == '/' { 8. } else { 28. };
                let text_right = (w - action_space - badge_space - 6.).max(40.);
                if outline {
                    let name = path_label(std::path::Path::new(f.path.file_name().unwrap_or_default()));
                    print(rect(34., 0., text_right - 34., h), &name, &font(12.5, false), fg, 0);
                } else {
                    let base = path_label(std::path::Path::new(f.path.file_name().unwrap_or_default()));
                    let dir = f
                        .path
                        .parent()
                        .filter(|d| !d.as_os_str().is_empty())
                        .map(path_label)
                        .unwrap_or_default();
                    let name_face = font(12.5, false);
                    let dim: NSSize =
                        send!(ns(&base), sizeWithAttributes: &*attributes(&name_face, fg));
                    let name_w = dim.width.ceil().min((text_right - 34.).max(0.));
                    print(rect(34., 0., name_w + 2., h), &base, &name_face, fg, 0);
                    if !dir.is_empty() && 34. + name_w + 18. < text_right {
                        print(
                            rect(34. + name_w + 8., 0., text_right - 34. - name_w - 8., h),
                            &dir,
                            &font(11., false),
                            p.muted,
                            0,
                        );
                    }
                }
                if code != '/' {
                    file_badge(w - action_space - 24., (h - 17.) / 2., code, p);
                }
                if work && code != '/' && !f.whole() {
                    if combined {
                        let x = w - 24.;
                        let y0 = (h - 15.) / 2.;
                        round(rect(x, y0, 15., 15.), 4., if staged { p.accent } else { p.line });
                        if staged {
                            print(rect(x, y0 - 1., 15., 16.), "✓", &font(11., true), 0xffffff, 1)
                        } else {
                            round(rect(x + 1.5, y0 + 1.5, 12., 12.), 3., p.paper)
                        }
                        return;
                    }
                    let bx = w - 24.;
                    let by = (h - 18.) / 2.;
                    round(rect(bx, by, 18., 18.), 5., p.soft);
                    print(
                        rect(bx, by - 1., 18., 20.),
                        if staged { "−" } else { "+" },
                        &font(14., true),
                        p.muted,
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
pub fn file_badge(x: f64, y: f64, c: char, p: Palette) {
    let (glyph, rgb) = match c {
        '=' => ("=", p.muted),
        'A' => ("A", p.green),
        'D' => ("D", p.red),
        '?' => ("?", p.muted),
        '!' => ("!", p.muted),
        'R' => ("R", p.blue),
        'C' => ("C", p.blue),
        'U' => ("U", p.red),
        _ => ("M", p.amber),
    };
    let b = rect(x, y, 17., 17.);
    round_alpha(b, 4., rgb, if p.dark { 0.22 } else { 0.13 });
    print(b, glyph, &mono(10.5), rgb, 1);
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
    pub(super) fn diff_view(&mut self, parent: &Obj) {
        let p = self.pal;
        if self.s.file.is_none() {
            let msg = if self.page == Page::Status && self.s.initialized && !self.s.changed() {
                "没有需要提交的更改"
            } else {
                "选择文件查看差异"
            };
            let empty = canvas(
                parent.bounds(),
                Rc::new(move |r, _| {
                    let cy = r.size.height / 2.;
                    symbol("doc.text", rect(r.size.width / 2. - 14., cy - 34., 28., 28.), p.muted);
                    print(rect(16., cy, r.size.width - 32., 24.), msg, &font(14., true), p.fg, 1);
                }),
            );
            empty.resize(FILL);
            parent.add(&empty);
            return;
        }
        let bar_h = 40.;
        let bar = p.surface(parent, rect(0., 0., parent.w(), bar_h), p.paper, FLEX_W);
        if let Some(f) = self.s.file.as_ref() {
            let path = f.path.clone();
            let icon = canvas(
                rect(14., (bar_h - 16.) / 2., 16., 16.),
                Rc::new(move |r, _| file_kind_icon(&path, r, p)),
            );
            bar.add(&icon)
        }
        let name = self.s.file.as_ref().map(|f| path_label(&f.path)).unwrap_or_else(|| "差异".into());
        let added_n = self.s.patch.lines.iter().filter(|l| l.kind == LineKind::Added).count();
        let removed_n = self.s.patch.lines.iter().filter(|l| l.kind == LineKind::Deleted).count();
        let stats_w = if bar.w() >= 340. && (added_n > 0 || removed_n > 0) { 84. } else { 0. };
        let has_hunks = self.s.patch.lines.iter().any(|l| l.kind == LineKind::Hunk);
        let compare = has_hunks && !self.s.patch.binary && self.s.annotations.is_none();
        let split = compare && self.cfg.side_by_side;
        let controls_w = if compare && bar.w() >= 496. {
            let mode = new_view!(NSSegmentedControl, rect(bar.w() - 238., 7., 104., 26.));
            set!(mode,setSegmentCount:2isize);
            set!(mode,setLabel:&*ns("统一"),forSegment:0isize);
            set!(mode,setLabel:&*ns("左右"),forSegment:1isize);
            set!(mode,setSelectedSegment:isize::from(split));
            set!(mode,setAccessibilityLabel:&*ns("差异显示方式"));
            mode.tip("统一差异或左右对照");
            mode.action("diffMode");
            mode.resize(RIGHT);
            bar.add(&mode);
            self.layout.keep("diffMode", mode);
            246.
        } else {
            136.
        };
        let label = text(
            &bar,
            rect(36., (bar_h - 19.) / 2., (bar.w() - 44. - controls_w - stats_w).max(60.), 19.),
            &name,
            12.5,
            p.fg,
            true,
        );
        label.resize(FLEX_W);
        label.tip(&name);
        if stats_w > 0. {
            let stat_view = canvas(
                rect(bar.w() - controls_w - stats_w - 4., 0., stats_w, bar_h),
                Rc::new(move |r, _| {
                    let plus = format!("+{added_n}");
                    let minus = format!("−{removed_n}");
                    print(
                        rect(0., 0., r.size.width / 2. - 2., r.size.height),
                        &plus,
                        &font(12., true),
                        p.green,
                        2,
                    );
                    print(
                        rect(r.size.width / 2. + 2., 0., r.size.width / 2. - 4., r.size.height),
                        &minus,
                        &font(12., true),
                        p.red,
                        0,
                    );
                }),
            );
            stat_view.resize(RIGHT);
            bar.add(&stat_view);
        }
        line(&bar, bar.w() - controls_w, (bar_h - 18.) / 2., 1., 18., p.line, RIGHT);
        let cy = ((bar_h - 24.) / 2.).round();
        let gear =
            toolbar_symbol(&bar, rect(bar.w() - 128., cy, 42., 24.), "gearshape", "▾", "diffOptions");
        gear.resize(RIGHT);
        self.layout.keep("diffOptions", gear);
        let more = button(&bar, rect(bar.w() - 82., cy, 40., 24.), "•••", "fileMenu");
        more.resize(RIGHT);
        self.layout.keep("fileMenu", more);
        let expanded = self.s.full_diff;
        let exp_view = canvas(
            rect(bar.w() - 38., cy, 26., 24.),
            Rc::new(move |_, _| {
                let sf = if expanded {
                    "arrow.down.right.and.arrow.up.left"
                } else {
                    "arrow.up.left.and.arrow.down.right"
                };
                symbol(sf, rect(5., 4., 16., 16.), p.muted);
            }),
        );
        exp_view.resize(RIGHT);
        super::art::hover_on_visible_row(&exp_view);
        bar.add(&exp_view);
        let exp_btn = overlay(
            &exp_view,
            exp_view.bounds(),
            if expanded { "退出放大" } else { "放大差异" },
            "expand",
        );
        self.layout.keep("expand", exp_btn);
        line(&bar, 0., bar_h - 1., bar.w(), 1., p.line, FLEX_W);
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
            let l =
                text(parent, rect(16., bar_h + 18., parent.w() - 32., 23.), msg, 12.5, p.muted, false);
            l.resize(FLEX_W);
            return;
        }
        let font_size = self.cfg.font_size;
        let line_h = (font_size * 1.68).round().max(18.);
        let mut y = if patch.truncated { bar_h + 26. } else { bar_h };
        if patch.truncated {
            text(
                parent,
                rect(14., bar_h + 4., parent.w() - 24., 20.),
                "差异已截断，请使用外部比较查看完整内容。",
                12.,
                p.muted,
                false,
            );
        }
        if split {
            let captions = match self.s.source {
                Source::Work if self.git() => ["暂存区", "工作区"],
                Source::Index => ["HEAD", "暂存区"],
                Source::Work => ["父修订", "工作区"],
                Source::Revision { .. } => ["变更前", "变更后"],
            };
            let labels = canvas(
                rect(0., y, parent.w(), 24.),
                Rc::new(move |r, _| {
                    let mid = (r.size.width / 2.).floor();
                    fill_alpha(r, p.soft, p.content_opacity());
                    for (i, title) in captions.iter().enumerate() {
                        print(
                            rect(mid * i as f64 + 12., 0., mid - 24., 23.),
                            title,
                            &font(11.5, true),
                            p.muted,
                            0,
                        );
                    }
                    fill(rect(mid, 0., 1., 24.), p.line);
                    fill(rect(0., 23., r.size.width, 1.), p.line);
                }),
            );
            labels.resize(FLEX_W);
            parent.add(&labels);
            y += 24.;
        }
        let table = Table::new_transparent(
            parent,
            rect(0., y, parent.w(), (parent.h() - y).max(20.)),
            "diff",
            line_h,
            false,
            true,
        );
        table.scroll.resize(FILL);
        let ids = Rc::new(patch.display_rows(split));
        let mut longest = 0.0f64;
        let face = mono(font_size);
        let numbers = mono((font_size - 1.).max(9.));
        let spaces = self.cfg.visible_spaces;
        let wrap = self.cfg.wrap_diff;
        let count = patch.lines.iter().filter_map(|l| l.old.max(l.new)).max().unwrap_or(1);
        let attr = attributes(&face, p.fg);
        let num_width: NSSize =
            send!(ns(&count.to_string()),sizeWithAttributes:&*attributes(&numbers,p.fg));
        let column = 36f64.max(num_width.width.ceil() + 10.).min((parent.w() - 90.) / 2.);
        let sign_w = 22.;
        let gutter = if split { column + 1. } else { 2. * column + 1. };
        let pane_width = if split { (parent.w() / 2.).floor() } else { parent.w() };
        // Wrapping can make the vertical scrollbar appear after row measurement.
        // Keep both sides on the same line breaks, clear of a non-overlay scroller.
        let style: isize = send!(table.scroll, scrollerStyle);
        let padding = if wrap && style == 0 {
            let scroller: Obj = send!(table.scroll, verticalScroller);
            scroller.w() + 4.
        } else {
            10.
        };
        let available = (pane_width - gutter - sign_w - padding).max(30.);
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
        }
        let mut headings = HashMap::new();
        let mut styles = Vec::with_capacity(ids.len());
        for (row, pair) in ids.iter().enumerate() {
            let idx = pair.old.or(pair.new).unwrap();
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
            let mut height = if header { (line_h + 10.).max(30.) } else { line_h };
            if wrap && !header {
                for idx in pair.indices() {
                    let bytes = patch.line(idx);
                    if (bytes.len() as f64 * widths.latin * 1.5 > available || bytes.contains(&b'\t'))
                        && widths.measure(bytes).is_none_or(|w| w.ceil() + 2. > available)
                    {
                        let s = ns(&code_text(patch.text(idx), spaces));
                        let estimate: Rect = send!(s,boundingRectWithSize:size(available,1e7),options:3usize,attributes:&*attr,context:Option::<&objc2::runtime::AnyObject>::None);
                        height = height.max(estimate.size.height.ceil() + 4.);
                    }
                }
            }
            styles.push(RowStyle { height, color: None, disclosure: false });
        }
        table.style(styles);
        self.layout.diff_rows = ids.clone();
        self.layout.split_diff = split;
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
            table.width(parent.w() + (longest - available + 10.).max(0.));
        }
        let viewport = table.watch_horizontal_scroll();
        table.load(
            ids.len(),
            None,
            move |i| {
                let pair = names[i];
                if split && !pair.old.is_some_and(|idx| original.lines[idx].kind == LineKind::Hunk) {
                    format!(
                        "左 {}    右 {}",
                        pair.old.map(|n| original.text(n)).unwrap_or_default(),
                        pair.new.map(|n| original.text(n)).unwrap_or_default()
                    )
                } else {
                    original.text(pair.old.unwrap())
                }
            },
            move |row, r, on| {
                let pair = ids[row];
                let i = pair.old.or(pair.new).unwrap();
                let l = &patch.lines[i];
                let h = r.size.height;
                let (left, visible) = viewport.get();
                let visible = visible.min(r.size.width);
                if l.kind == LineKind::Hunk {
                    if on {
                        p.selection(rect(left, 0., visible, h));
                    } else {
                        fill_alpha(r, p.blue, if p.dark { 0.14 } else { 0.07 });
                    }
                    fill(rect(0., h - 1., r.size.width, 1.), p.line);
                    print(
                        rect(left + 14., 0., (visible - 124.).max(40.), h),
                        &headings[&row],
                        &mono(11.5),
                        p.blue,
                        0,
                    );
                    if editable {
                        let b = hunk_button(left + visible, h);
                        round(b, 6., p.paper);
                        stroke_round(
                            rect(
                                b.origin.x + 0.5,
                                b.origin.y + 0.5,
                                b.size.width - 1.,
                                b.size.height - 1.,
                            ),
                            6.,
                            1.,
                            p.line,
                            1.0,
                        );
                        print(b, action, &font(11.5, false), p.fg, 1)
                    }
                    return;
                }
                if on {
                    p.selection(rect(left, 0., visible, h));
                    round(rect(left + 6., 4., 3., h - 8.), 1.5, p.blue);
                }
                // Both sides share a single scroll view. Clip the code inside
                // each half while the line numbers and divider stay fixed.
                // The header spans the scroll view, including any non-overlay scrollbar.
                let divider = if split { pane_width.min(visible) } else { visible };
                for (side, index) in
                    [pair.old, pair.new].into_iter().enumerate().take(if split { 2 } else { 1 })
                {
                    let x = left + side as f64 * divider;
                    let width = if side == 0 { divider } else { visible - divider };
                    let pane = rect(x, 0., width, h);
                    let Some(i) = index else {
                        if !on {
                            fill_alpha(pane, p.soft, p.content_opacity());
                        }
                        continue;
                    };
                    let l = &patch.lines[i];
                    if !on {
                        match l.kind {
                            LineKind::Added => p.highlight(pane, p.added),
                            LineKind::Deleted => p.highlight(pane, p.removed),
                            _ => {}
                        }
                        fill_alpha(rect(x, 0., gutter, h), p.soft, p.content_opacity());
                    }
                    let mut raw = patch.text(i);
                    let (sign, color, prefix) = match l.kind {
                        LineKind::Added => ("+", p.green, "+"),
                        LineKind::Deleted => ("−", p.red, "-"),
                        LineKind::Context => (" ", p.code_ln, " "),
                        _ => (" ", p.code_ln, ""),
                    };
                    if raw.starts_with(prefix) {
                        raw.drain(..prefix.len());
                    }
                    let code = code_text(raw, spaces);
                    let code_x = x + gutter + sign_w - left;
                    let code_rect = if wrap && h > line_h {
                        rect(code_x, 2., available, h - 2.)
                    } else {
                        rect(code_x, 0., left + width - gutter - sign_w - 6., h)
                    };
                    draw_syntax_line(code_rect, &code, &face, p, wrap, line_h, left);
                    for (j, v) in [l.old, l.new].into_iter().enumerate() {
                        if let Some(n) = v
                            && (!split || j == side)
                        {
                            let offset = if split { 0. } else { j as f64 * column };
                            print(
                                rect(x + offset + 2., 0., column - 8., line_h),
                                &n.to_string(),
                                &numbers,
                                p.code_ln,
                                2,
                            );
                        }
                    }
                    fill(rect(x + gutter, 0., 1., h), p.line);
                    print(rect(x + gutter + 1., 0., sign_w, line_h), sign, &face, color, 1);
                }
                if split {
                    fill(rect(left + divider, 0., 1., h), p.line);
                }
            },
        );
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
