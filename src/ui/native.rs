//! AppKit message boundary. Every object in this module remains on the main thread.
use super::target;
use objc2::{
    class, msg_send,
    rc::{Allocated, Retained},
    runtime::{AnyClass, AnyObject},
};
use objc2_app_kit::{NSColor, NSFont};
pub use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString};
pub type Obj = Retained<AnyObject>;
pub type Rect = NSRect;
pub type Color = Retained<NSColor>;
pub type Font = Retained<NSFont>;
pub type Str = Retained<NSString>;
pub fn ns(s: &str) -> Str {
    NSString::from_str(s)
}
pub fn mtm() -> MainThreadMarker {
    MainThreadMarker::new().expect("AppKit requires the main thread")
}

macro_rules! send {
    ($target:expr, $($tokens:tt)+) => {{
        let obj: &objc2::runtime::AnyObject = &$target;
        unsafe{objc2::msg_send![obj,$($tokens)+]}
    }}
}
macro_rules! set {
    ($target:expr, $($tokens:tt)+) => {{let _:()=send!($target,$($tokens)+);}}
}
macro_rules! new_view {
    ($class:ident,$frame:expr) => {
        $crate::ui::native::new_view(objc2::class!($class), $frame)
    };
}
pub const FLEX_W: usize = 2;
pub const FLEX_H: usize = 16;
pub const FILL: usize = FLEX_W | FLEX_H;
pub const RIGHT: usize = 1;
pub const BOTTOM: usize = 8;
pub fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect::new(NSPoint::new(x, y), NSSize::new(w.max(0.), h.max(0.)))
}
pub fn pt(x: f64, y: f64) -> NSPoint {
    NSPoint::new(x, y)
}
pub fn size(w: f64, h: f64) -> NSSize {
    NSSize::new(w, h)
}
pub fn new_view(cls: &'static AnyClass, r: Rect) -> Obj {
    unsafe {
        let a: Allocated<AnyObject> = msg_send![cls, alloc];
        msg_send![a,initWithFrame:r]
    }
}
pub fn color(rgb: u32) -> Color {
    alpha(rgb, 1.)
}
pub fn alpha(rgb: u32, a: f64) -> Color {
    NSColor::colorWithSRGBRed_green_blue_alpha(
        ((rgb >> 16) & 255) as f64 / 255.,
        ((rgb >> 8) & 255) as f64 / 255.,
        (rgb & 255) as f64 / 255.,
        a,
    )
}
pub fn font(n: f64, bold: bool) -> Font {
    if bold { NSFont::boldSystemFontOfSize(n) } else { NSFont::systemFontOfSize(n) }
}
pub fn mono(n: f64) -> Font {
    let result: Option<Font> =
        unsafe { msg_send![class!(NSFont),monospacedSystemFontOfSize:n,weight:0.0f64] };
    result.unwrap_or_else(|| font(n, false))
}
pub fn identifier(o: &AnyObject) -> String {
    let key: Option<Str> = unsafe { msg_send![o, identifier] };
    key.map(|s| s.to_string()).unwrap_or_default()
}

pub trait Native {
    fn bounds(&self) -> Rect;
    fn w(&self) -> f64 {
        self.bounds().size.width
    }
    fn h(&self) -> f64 {
        self.bounds().size.height
    }
    fn add(&self, child: &Obj);
    fn resize(&self, mask: usize);
    fn set_id(&self, key: &str);
    fn set_value(&self, s: &str);
    fn value(&self) -> String;
    fn on(&self) -> bool;
    fn tip(&self, s: &str);
    fn enable(&self, on: bool);
    fn action(&self, key: &str);
    fn bg(&self, rgb: u32);
    fn picked(&self) -> usize;
    fn set_frame(&self, r: Rect);
}
impl Native for Obj {
    fn bounds(&self) -> Rect {
        send!(self, bounds)
    }
    fn add(&self, child: &Obj) {
        set!(self,addSubview:&**child)
    }
    fn resize(&self, mask: usize) {
        set!(self,setAutoresizingMask:mask)
    }
    fn set_id(&self, key: &str) {
        set!(self,setIdentifier:&*ns(key))
    }
    fn set_value(&self, s: &str) {
        set!(self,setStringValue:&*ns(s))
    }
    fn value(&self) -> String {
        let v: Str = send!(self, stringValue);
        v.to_string()
    }
    fn on(&self) -> bool {
        let n: isize = send!(self, state);
        n != 0
    }
    fn tip(&self, s: &str) {
        set!(self,setToolTip:&*ns(s))
    }
    fn enable(&self, on: bool) {
        set!(self,setEnabled:on)
    }
    fn action(&self, key: &str) {
        self.set_id(key);
        set!(self,setTarget:&*target());
        set!(self,setAction:objc2::sel!(fire:))
    }
    fn bg(&self, rgb: u32) {
        set!(self,setBackgroundColor:&*color(rgb))
    }
    fn picked(&self) -> usize {
        let i: isize = if send!(self,respondsToSelector:objc2::sel!(selectedSegment)) {
            send!(self, selectedSegment)
        } else {
            send!(self, indexOfSelectedItem)
        };
        i.max(0) as usize
    }
    fn set_frame(&self, r: Rect) {
        set!(self,setFrame:r)
    }
}
pub fn text(parent: &Obj, r: Rect, s: &str, n: f64, rgb: u32, bold: bool) -> Obj {
    let label: Obj = unsafe { msg_send![class!(NSTextField),labelWithString:&*ns(s)] };
    label.set_frame(r);
    set!(label,setFont:&*font(n,bold));
    set!(label,setTextColor:&*color(rgb));
    set!(label,setLineBreakMode:4usize);
    set!(label,setUsesSingleLineMode:true);
    parent.add(&label);
    label
}
pub fn button(parent: &Obj, r: Rect, title: &str, cmd: &str) -> Obj {
    let b = new_view!(NSButton, r);
    b.action(cmd);
    set!(b,setTitle:&*ns(title));
    set!(b,setBezelStyle:1usize);
    let label = match cmd {
        "messages" => "最近的提交说明",
        "diffOptions" => "差异显示选项",
        "fileMenu" => "所选文件操作",
        "commitOptions" => "提交选项",
        "appmenu" => "操作菜单",
        "appearance" => "外观与透明度",
        "expand" => "放大差异",
        "browse" => "浏览目录",
        _ => title,
    };
    if label != title {
        b.tip(label)
    }
    set!(b,setFont:&*font(12.,false));
    set!(b,setAccessibilityLabel:&*ns(label));
    parent.add(&b);
    b
}
pub fn flat(parent: &Obj, r: Rect, label: &str, cmd: &str) -> Obj {
    let b = button(parent, r, label, cmd);
    set!(b,setBordered:false);
    set!(b,setFocusRingType:0usize);
    b
}
pub fn overlay(parent: &Obj, r: Rect, label: &str, cmd: &str) -> Obj {
    let b = flat(parent, r, "", cmd);
    set!(b,setButtonType:7usize);
    set!(b,setAccessibilityLabel:&*ns(label));
    b.tip(label);
    b
}
pub fn check(parent: &Obj, r: Rect, title: &str, state: bool, cmd: &str) -> Obj {
    let b = button(parent, r, title, cmd);
    set!(b,setButtonType:3usize);
    set!(b,setState:isize::from(state));
    b
}
pub fn input(parent: &Obj, r: Rect, s: &str, placeholder: &str, key: &str, search: bool) -> Obj {
    let field = if search { new_view!(NSSearchField, r) } else { new_view!(NSTextField, r) };
    field.action(key);
    field.set_value(s);
    set!(field,setPlaceholderString:&*ns(placeholder));
    set!(field,setAccessibilityLabel:&*ns(placeholder));
    set!(field,setFont:&*font(12.,false));
    if search {
        set!(field,setSendsSearchStringImmediately:false);
    }
    parent.add(&field);
    field
}
pub fn cancel_button(parent: &Obj, r: Rect, cmd: &str, tip: &str) -> Obj {
    let b = button(parent, r, "取消", cmd);
    set!(b,setKeyEquivalent:&*ns("\u{1b}"));
    b.tip(tip);
    b
}
pub fn popup(parent: &Obj, r: Rect, items: &[&str], idx: usize, key: &str) -> Obj {
    let b = new_view!(NSPopUpButton, r);
    // These items are values. Only the popup itself has a command to validate.
    set!(b,setAutoenablesItems:false);
    for item in items {
        set!(b,addItemWithTitle:&*ns(item))
    }
    if idx < items.len() {
        set!(b,selectItemAtIndex:idx as isize)
    }
    let label = match key {
        "order" => "提交排序",
        "branchFilter" => "筛选提交分支",
        "searchType" => "搜索字段",
        "imageMode" => "图片比较方式",
        "statusFilter" => "按文件状态筛选",
        "sort" => "文件排序",
        "account" => "托管账户",
        "group" => "书签分组",
        "dstGroup" => "目标书签分组",
        "kind" => "版本控制系统",
        "bookmarkSort" => "仓库排序",
        "dialog.remote" => "推送到远程仓库",
        _ => "",
    };
    if !label.is_empty() {
        set!(b,setAccessibilityLabel:&*ns(label))
    }
    set!(b,setFont:&*font(12.,false));
    b.action(key);
    parent.add(&b);
    b
}
pub fn scroll(parent: &Obj, r: Rect, bg: u32, horiz: bool) -> Obj {
    let s = new_view!(NSScrollView, r);
    set!(s,setBorderType:0usize);
    set!(s,setHasVerticalScroller:true);
    set!(s,setHasHorizontalScroller:horiz);
    set!(s,setAutohidesScrollers:true);
    s.bg(bg);
    parent.add(&s);
    s
}
pub fn transparent_scroll(parent: &Obj, r: Rect, horiz: bool) -> Obj {
    let s = new_view!(NSScrollView, r);
    set!(s,setBorderType:0usize);
    set!(s,setHasVerticalScroller:true);
    set!(s,setHasHorizontalScroller:horiz);
    set!(s,setAutohidesScrollers:true);
    set!(s,setDrawsBackground:false);
    let clip: Obj = send!(s, contentView);
    set!(clip,setDrawsBackground:false);
    parent.add(&s);
    s
}
pub fn is_chinese() -> bool {
    let langs: Obj = unsafe { msg_send![class!(NSLocale), preferredLanguages] };
    let first: Option<Str> = send!(langs, firstObject);
    first.is_none_or(|s| s.to_string().to_ascii_lowercase().starts_with("zh"))
}
pub fn reduce_transparency() -> bool {
    let ws: Obj = unsafe { msg_send![class!(NSWorkspace), sharedWorkspace] };
    send!(ws, accessibilityDisplayShouldReduceTransparency)
}
pub fn apply_window_material(win: &Obj, glass: bool, solid_bg: u32) {
    if glass {
        set!(win, setOpaque: false);
        let clear: Color = unsafe { msg_send![class!(NSColor), clearColor] };
        set!(win, setBackgroundColor: &*clear);
    } else {
        set!(win, setOpaque: true);
        set!(win, setBackgroundColor: &*color(solid_bg));
    }
}
pub fn editor(
    parent: &Obj,
    r: Rect,
    s: &str,
    edit: bool,
    monospace: bool,
    fg: u32,
    bg: u32,
) -> (Obj, Obj) {
    let scroll = scroll(parent, r, bg, false);
    let t = new_view!(NSTextView, rect(0., 0., r.size.width, r.size.height));
    set!(t,setRichText:false);
    set!(t,setEditable:edit);
    set!(t,setSelectable:true);
    set!(t,setAllowsUndo:true);
    set!(t,setAutomaticQuoteSubstitutionEnabled:false);
    set!(t,setAutomaticDashSubstitutionEnabled:false);
    set!(t,setAutomaticTextReplacementEnabled:false);
    set!(t,setTextContainerInset:size(5.,4.));
    set!(t,setVerticallyResizable:true);
    set!(t,setHorizontallyResizable:false);
    set!(t,setMaxSize:size(f64::MAX/2.,f64::MAX/2.));
    set!(t,setMinSize:size(0.,r.size.height));
    t.resize(FLEX_W);
    t.bg(bg);
    let face = if monospace { mono(11.) } else { font(12., false) };
    set!(t,setFont:&*face);
    set!(t,setTextColor:&*color(fg));
    set!(t,setString:&*ns(s));
    let container: Obj = send!(t, textContainer);
    set!(container,setWidthTracksTextView:true);
    set!(scroll,setDocumentView:&*t);
    (scroll, t)
}
pub fn contents(editor: &Obj) -> String {
    let s: Str = send!(editor, string);
    s.to_string()
}
pub fn clip(s: &str) {
    let board: Obj = unsafe { msg_send![class!(NSPasteboard), generalPasteboard] };
    let _: isize = send!(board, clearContents);
    let _: bool = send!(board,setString:&*ns(s), forType:&*ns("public.utf8-plain-text"));
}
pub fn open_url(url: &str) {
    #[cfg(test)]
    if super::testing::intercept_link(url) {
        return;
    }
    let addr: Option<Obj> = unsafe { msg_send![class!(NSURL),URLWithString:&*ns(url)] };
    if let Some(u) = addr {
        let ws: Obj = unsafe { msg_send![class!(NSWorkspace), sharedWorkspace] };
        let _: bool = send!(ws,openURL:&*u);
    }
}
pub fn choose_path(
    title: &str,
    directory: bool,
    save: bool,
    default: &str,
) -> Option<std::path::PathBuf> {
    #[cfg(test)]
    if let Some(answer) = super::testing::path(title) {
        return answer;
    }
    let panel: Obj = if save {
        unsafe { msg_send![class!(NSSavePanel), savePanel] }
    } else {
        unsafe { msg_send![class!(NSOpenPanel), openPanel] }
    };
    if !save {
        set!(panel,setCanChooseFiles:!directory);
        set!(panel,setCanChooseDirectories:directory);
        set!(panel,setAllowsMultipleSelection:false);
    }
    set!(panel,setCanCreateDirectories:true);
    set!(panel,setTitle:&*ns(title));
    if !default.is_empty() {
        set!(panel,setNameFieldStringValue:&*ns(default));
    }
    let answer: isize = send!(panel, runModal);
    if answer != 1 {
        return None;
    }
    let url: Obj = send!(panel, URL);
    let path: Str = send!(url, path);
    Some(path.to_string().into())
}
pub fn alert(
    title: &str,
    detail: &str,
    buttons: &[&str],
    destructive: bool,
    custom: Option<&Obj>,
) -> usize {
    let box_: Obj = unsafe { msg_send![class!(NSAlert), new] };
    set!(box_,setMessageText:&*ns(title));
    set!(box_,setInformativeText:&*ns(detail));
    set!(box_,setAlertStyle:if destructive{2usize}else{1usize});
    if let Some(view) = custom {
        set!(box_,setAccessoryView:&**view)
    }
    for (i, name) in buttons.iter().enumerate() {
        let b: Obj = send!(box_,addButtonWithTitle:&*ns(name));
        if i == 0 && destructive {
            set!(b,setHasDestructiveAction:true);
            set!(b,setKeyEquivalent:&*ns(""));
        }
        if *name == "取消" {
            set!(b,setKeyEquivalent:&*ns("\u{1b}"));
        }
    }
    #[cfg(test)]
    if let Some(response) = super::testing::alert(title, detail, buttons, custom) {
        return response;
    }
    let result: isize = send!(box_, runModal);
    result.checked_sub(1000).filter(|n| *n >= 0).unwrap_or(999) as usize
}
pub fn info(title: &str, msg: &str) {
    alert(title, msg, &["好"], false, None);
}
pub fn confirm(title: &str, msg: &str, button: &str) -> bool {
    alert(title, msg, &[button, "取消"], true, None) == 0
}
pub fn make_window(title: &str, w: f64, h: f64) -> Obj {
    let win: Obj = unsafe {
        let a: Allocated<AnyObject> = msg_send![class!(NSWindow), alloc];
        // Titled | Closable | Miniaturizable | Resizable | FullSizeContentView
        msg_send![a,initWithContentRect:rect(0.,0.,w,h), styleMask:32783usize, backing:2usize, defer:false]
    };
    set!(win,setReleasedWhenClosed:false);
    set!(win,setTitle:&*ns(title));
    set!(win,setTitleVisibility:1isize);
    set!(win,setTitlebarAppearsTransparent:true);
    set!(win,setMovableByWindowBackground:false);
    let toolbar: Obj = unsafe {
        let a: Allocated<AnyObject> = msg_send![class!(NSToolbar), alloc];
        msg_send![a,initWithIdentifier:&*ns("GitaaTitlebar")]
    };
    set!(win,setToolbar:&*toolbar);
    set!(win,setToolbarStyle:4isize);
    set!(win,setTitlebarSeparatorStyle:0isize);
    set!(win,setContentMinSize:size(925.,595.));
    set!(win,setDelegate:&*target());
    set!(win, center);
    win
}
