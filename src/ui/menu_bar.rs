//! Native menu bar status for the active workspace or all open tabs.
mod overview;

use super::{app::App, art, menu, native::*, tasks::Slot};
use gitaa::{
    config::{IconPlacement, MenuBarScope},
    vcs::repo::Snapshot,
};
use objc2::{class, msg_send, rc::Allocated, runtime::AnyObject};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy as Policy, NSColor};
use overview::{Overview, Reading, Row};

pub(super) struct MenuBar {
    pub(super) item: Obj,
    button: Obj,
    displayed: Option<Status>,
    pub(super) overview: Overview,
}

// A template version of the three-node branch in scripts/icon.swift. AppKit
// supplies the tint for the current desktop and the selected menu.
fn icon() -> Obj {
    let image: Obj = unsafe {
        let a: Allocated<AnyObject> = msg_send![class!(NSImage), alloc];
        msg_send![a,initWithSize:size(18.,18.)]
    };
    set!(image, lockFocus);
    art::curve(pt(5., 5.5), pt(5., 12.5), 1.8, 0);
    art::curve(pt(5., 5.5), pt(13., 10.5), 1.8, 0);
    for (x, y) in [(5., 3.5), (5., 14.5), (13., 12.5)] {
        art::stroke_round(rect(x - 2., y - 2., 4., 4.), 2., 1.7, 0, 1.);
    }
    set!(image, unlockFocus);
    set!(image,setTemplate:true);
    image
}

fn system_bar() -> Obj {
    unsafe { msg_send![class!(NSStatusBar), systemStatusBar] }
}

// Keep the native menu layout, but give read-only information normal label
// contrast instead of the faint text AppKit uses for unavailable commands.
fn status_line(menu: &Obj, line: &str, heading: bool) {
    let row = menu::item(menu, line, "", "");
    row.enable(false);
    let label: Obj = unsafe { msg_send![class!(NSTextField),labelWithString:&*ns(line)] };
    let color = if heading { NSColor::labelColor() } else { NSColor::secondaryLabelColor() };
    set!(label,setTextColor:&*color);
    set!(label,setFont:&*font(if heading { 13. } else { 12. }, heading));
    set!(label,setLineBreakMode:5usize);
    set!(label, sizeToFit);
    let width = label.w().ceil().min(400.);
    let height = if heading { 25. } else { 20. };
    let view = new_view!(NSView, rect(0., 0., width + 30., height));
    label.set_frame(rect(14., ((height - label.h()) / 2.).floor(), width, label.h()));
    view.add(&label);
    set!(row,setView:&*view);
}

impl MenuBar {
    fn new() -> Option<Self> {
        // NSVariableStatusItemLength sizes the item to its icon and optional text.
        let item: Obj = send!(system_bar(),statusItemWithLength:-1.0f64);
        let button: Option<Obj> = send!(item, button);
        let Some(button) = button else {
            set!(system_bar(),removeStatusItem:&*item);
            return None;
        };
        set!(button,setImage:&*icon());
        Some(Self { item, button, displayed: None, overview: Overview::default() })
    }

    fn update(&mut self, status: Status) {
        if self.displayed.as_ref() == Some(&status) {
            return;
        }
        set!(self.button,setTitle:&*ns(&status.title));
        set!(self.button,setImagePosition:if status.title.is_empty() { 1usize } else { 2usize });
        let mut description = format!("Gitaa\n{}", status.lines.join("\n"));
        for row in &status.rows {
            description.push('\n');
            description.push_str(&row.title);
        }
        self.button.tip(&description);
        set!(self.button,setAccessibilityLabel:&*ns(&description));
        let m = menu::context(&[]);
        for (i, line) in status.lines.iter().enumerate() {
            status_line(&m, line, i == 0);
        }
        for row in &status.rows {
            let item = menu::item(&m, &row.title, &format!("menuRepo:{}", row.root.display()), "");
            item.tip(&row.tip);
            if row.selected {
                set!(item,setState:1isize);
            }
        }
        menu::item(&m, "-", "", "");
        menu::item(&m, "显示主窗口", "showWindow", "");
        if status.has_worktree {
            let label = if status.rows.is_empty() {
                "查看文件状态"
            } else {
                "查看当前仓库文件状态"
            };
            menu::item(&m, label, "showWindow:status", "");
        }
        if !status.rows.is_empty() {
            menu::item(&m, "刷新全部仓库", "refreshOverview", "");
        } else if let Some(enabled) = status.refresh {
            menu::item(&m, "刷新仓库", "refresh", "").enable(enabled);
        }
        menu::item(&m, "打开仓库…", "showWindow:open", "");
        menu::item(&m, "-", "", "");
        menu::item(&m, "设置…", "showWindow:settings", "");
        menu::item(&m, "退出 Gitaa", "quit", "");
        set!(self.item,setMenu:&*m);
        self.displayed = Some(status);
    }
}

impl Drop for MenuBar {
    fn drop(&mut self) {
        set!(system_bar(),removeStatusItem:&*self.item);
    }
}

#[derive(Default, PartialEq)]
struct Status {
    title: String,
    lines: Vec<String>,
    rows: Vec<Row>,
    has_worktree: bool,
    refresh: Option<bool>,
}

// Retain only the menu's small summary for background tabs, never a file list.
#[derive(Default)]
struct Brief {
    branch: String,
    suffix: String,
    details: Vec<String>,
    changed: bool,
    conflicts: bool,
    in_progress: bool,
    bare: bool,
    ahead: usize,
    behind: usize,
}

fn short(text: &str, limit: usize) -> String {
    let text = text.replace(char::is_control, " ");
    let len = text.chars().count();
    if len <= limit {
        return text;
    }
    let head: String = text.chars().take(limit / 2).collect();
    let tail: String = text.chars().skip(len - (limit - 1) / 2).collect();
    format!("{head}…{tail}")
}

impl Brief {
    fn new(snapshot: &Snapshot, bare: bool) -> Self {
        let branch = match snapshot.branch.as_str() {
            "" | "(detached)" if !snapshot.head.is_empty() => {
                format!("HEAD @ {}", snapshot.head.chars().take(7).collect::<String>())
            }
            "" => "尚无提交".into(),
            branch => short(branch, 36),
        };
        let mut brief = Self { branch, bare, ..Self::default() };
        if bare {
            brief.details.push("裸仓库".into());
            return brief;
        }
        let (mut changed, mut staged, mut conflicts) = (0usize, 0, 0);
        for file in snapshot.files.iter().filter(|f| f.work != '!') {
            changed += 1;
            staged += usize::from(file.staged());
            conflicts += usize::from(file.conflict);
        }
        brief.changed = changed > 0;
        brief.conflicts = conflicts > 0;
        brief.in_progress = !snapshot.operation.is_empty();
        if changed == 0 {
            brief.details.push("工作区干净".into());
            if snapshot.operation.is_empty() {
                brief.suffix.push_str(" ✓");
            }
        } else {
            let mut detail = format!("{changed} 个文件有改动");
            if staged > 0 {
                detail.push_str(&format!("  ·  已暂存 {staged} 个"));
            }
            if conflicts > 0 {
                detail.push_str(&format!("  ·  冲突 {conflicts} 个"));
                brief.suffix.push_str(&format!(" !{conflicts}"));
            } else {
                brief.suffix.push_str(&format!(" ±{changed}"));
            }
            brief.details.push(detail);
        }
        if !snapshot.operation.is_empty() {
            brief.details.push(format!("{} 进行中", snapshot.operation));
            if conflicts == 0 {
                brief.suffix.push_str(" …");
            }
        }
        if !snapshot.upstream.is_empty() {
            brief.ahead = snapshot.ahead;
            brief.behind = snapshot.behind;
            let mut upstream = format!("上游  {}", short(&snapshot.upstream, 32));
            for (count, arrow, label) in [(snapshot.ahead, "↑", "领先"), (snapshot.behind, "↓", "落后")]
            {
                if count > 0 {
                    brief.suffix.push_str(&format!(" {arrow}{count}"));
                    upstream.push_str(&format!("  ·  {label} {count}"));
                }
            }
            brief.details.push(upstream);
        }
        brief
    }
}

impl App {
    pub(super) fn update_menu_bar(&mut self) {
        let Some(bar) = &mut self.menu_bar else { return };
        let mut status = Status::default();
        let active = self.repo.as_ref().map(|repo| {
            let busy = self.tasks.busy(&repo.root) || self.tasks.has(Slot::Status, &repo.root);
            status.refresh = Some(!busy);
            status.has_worktree = !repo.bare;
            let reading = if self.s.initialized && !self.s.status_failed {
                Reading::Ready(Brief::new(&self.s.snapshot, repo.bare))
            } else if busy {
                Reading::Loading
            } else {
                Reading::Unavailable
            };
            (repo.root.as_path(), reading)
        });
        if self.cfg.menu_bar_scope == MenuBarScope::Open
            && self.cfg.open.len() > usize::from(active.is_some())
        {
            bar.overview.populate(&self.cfg, active, &mut status);
        } else {
            bar.overview = Overview::default();
            if let Some((root, reading)) = active {
                let name = short(&self.cfg.title(root), 32);
                match reading {
                    Reading::Ready(brief) => {
                        status.title = format!("{}{}", short(&brief.branch, 14), brief.suffix);
                        status.lines.push(format!("{name}  ·  {}", brief.branch));
                        status.lines.extend(brief.details);
                    }
                    Reading::Loading => {
                        status.title = "…".into();
                        status.lines.push(name);
                        status.lines.push("正在读取仓库…".into());
                    }
                    _ => {
                        status.title = "!".into();
                        status.lines.push(name);
                        status.lines.push("无法读取仓库状态，请刷新重试".into());
                    }
                }
            } else {
                status.lines.push("未打开仓库".into());
            }
        }
        if !self.cfg.menu_bar_summary {
            status.title.clear();
        }
        bar.update(status);
    }

    pub(super) fn apply_icon_placement(&mut self) {
        let placement = self.cfg.icon_placement;
        if placement != IconPlacement::Dock && self.menu_bar.is_none() {
            self.menu_bar = MenuBar::new();
            if self.menu_bar.is_none() {
                self.notify("无法创建菜单栏图标，已保留程序坞图标");
            }
        }
        // Establish the new entry point before removing the old one.
        let policy = if placement == IconPlacement::MenuBar && self.menu_bar.is_some() {
            Policy::Accessory
        } else {
            Policy::Regular
        };
        let app = NSApplication::sharedApplication(mtm());
        if app.activationPolicy() != policy && !app.setActivationPolicy(policy) {
            self.notify("无法切换图标显示位置");
            return;
        }
        if placement == IconPlacement::Dock {
            self.menu_bar = None;
        }
    }

    pub(super) fn show_window(&self) {
        let app = NSApplication::sharedApplication(mtm());
        if app.isHidden() {
            app.unhide(None);
        }
        if send!(self.window, isMiniaturized) {
            set!(self.window,deminiaturize:Option::<&AnyObject>::None);
        }
        set!(self.window,makeKeyAndOrderFront:Option::<&AnyObject>::None);
        if self.screen.is_none() {
            #[allow(deprecated)]
            app.activateIgnoringOtherApps(true);
        }
    }
}
