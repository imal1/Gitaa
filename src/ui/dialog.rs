use super::{art::*, native::*};
use gitaa::Result;
use objc2::{class, msg_send, rc::Allocated, runtime::AnyObject};
use std::collections::HashMap;

type DialogEvent = Box<dyn Fn(&str)>;
thread_local! {
    static CALLBACK:std::cell::RefCell<Option<DialogEvent>>=const { std::cell::RefCell::new(None) };
}
pub struct Dialog {
    root: Obj,
    y: f64,
    p: Palette,
    compact_actions: bool,
    ticking: bool,
    action_frames: Option<(Rect, Rect)>,
    fields: HashMap<String, Obj>,
    first: Option<Obj>,
    callback: Option<DialogEvent>,
}
impl Dialog {
    pub fn new(p: Palette) -> Self {
        Self::wide(p, 560.)
    }
    pub fn wide(p: Palette, w: f64) -> Self {
        Self {
            root: panel(rect(0., 0., w, 30.), p.bar),
            y: 12.,
            p,
            compact_actions: false,
            ticking: false,
            action_frames: None,
            fields: HashMap::new(),
            first: None,
            callback: None,
        }
    }
    pub fn container(&self) -> Obj {
        self.root.clone()
    }
    pub fn pane(&mut self, parent: Obj, y: f64, build: impl FnOnce(&mut Self)) -> f64 {
        let prev_root = std::mem::replace(&mut self.root, parent);
        let prev_y = std::mem::replace(&mut self.y, y);
        build(self);
        let end = self.y;
        self.root = prev_root;
        self.y = prev_y;
        end
    }
    pub fn compact_actions(&mut self) {
        self.compact_actions = true;
    }
    pub fn position_actions(&mut self, primary: Rect, cancel: Rect) {
        self.action_frames = Some((primary, cancel))
    }
    pub fn tick_during_modal(&mut self) {
        self.ticking = true;
    }
    pub fn cursor(&mut self, y: f64) {
        self.y = y
    }
    pub fn focus(&mut self, view: &Obj) {
        self.first = Some(view.clone());
    }
    pub fn accept_title(root: &Obj, title: &str) {
        let button: Option<Obj> = send!(root,viewWithTag:907isize);
        if let Some(button) = button {
            set!(button,setTitle:&*ns(title));
            set!(button,setAccessibilityLabel:&*ns(title));
        }
    }
    pub fn on_change(&mut self, callback: impl Fn(&str) + 'static) {
        self.callback = Some(Box::new(callback))
    }
    fn label(&self, label: &str) {
        text(&self.root, rect(14., self.y + 4., 139., 22.), label, 12., self.p.fg, false);
    }
    pub fn note(&mut self, label: &str) {
        let v = text(
            &self.root,
            rect(14., self.y, self.root.w() - 28., 22.),
            label,
            12.,
            self.p.muted,
            false,
        );
        v.tip(label);
        self.y += 26.;
    }
    pub fn heading(&mut self, label: &str) {
        line(&self.root, 12., self.y, self.root.w() - 24., 1., self.p.line, 0);
        self.y += 5.;
        text(&self.root, rect(14., self.y, self.root.w() - 28., 23.), label, 13., self.p.fg, true);
        self.y += 25.;
    }
    pub fn field(&mut self, key: &str, label: &str, s: &str) {
        self.text_field(key, label, s, false)
    }
    pub fn secret(&mut self, key: &str, label: &str) {
        self.text_field(key, label, "", true)
    }
    fn text_field(&mut self, key: &str, label: &str, s: &str, secret: bool) {
        self.label(label);
        let pos = rect(151., self.y, self.root.w() - 166., 26.);
        let o = if secret { new_view!(NSSecureTextField, pos) } else { new_view!(NSTextField, pos) };
        o.set_value(s);
        set!(o,setFont:&*font(12.,false));
        set!(o,setAccessibilityLabel:&*ns(label));
        set!(o,setUsesSingleLineMode:true);
        set!(o,setLineBreakMode:2usize);
        self.root.add(&o);
        self.y += 34.;
        self.first.get_or_insert_with(|| o.clone());
        self.fields.insert(key.into(), o);
    }
    pub fn long_text(&mut self, key: &str, label: &str, s: &str, h: f64, code: bool) {
        self.note(label);
        let bg = child(&self.root, rect(14., self.y, self.root.w() - 28., h), self.p.line, 0);
        let (_, edit) =
            editor(&bg, rect(1., 1., bg.w() - 2., h - 2.), s, true, code, self.p.fg, self.p.paper);
        set!(edit,setAccessibilityLabel:&*ns(label));
        self.first.get_or_insert_with(|| edit.clone());
        self.fields.insert(key.into(), edit);
        self.y += h + 9.;
    }
    pub fn choose(&mut self, key: &str, label: &str, items: &[&str], idx: usize) {
        self.label(label);
        let c = popup(&self.root, rect(148., self.y - 1., self.root.w() - 160., 28.), items, idx, "");
        set!(c,setAccessibilityLabel:&*ns(label));
        self.fields.insert(key.into(), c);
        self.y += 34.;
    }
    pub fn tick(&mut self, key: &str, label: &str, on: bool) {
        let b = check(&self.root, rect(14., self.y, self.root.w() - 28., 22.), label, on, "");
        self.fields.insert(key.into(), b);
        self.y += 27.;
    }
    pub fn rows(&mut self, h: f64, content: f64) -> Obj {
        let list = scroll(&self.root, rect(13., self.y, self.root.w() - 26., h), self.p.paper, false);
        let doc = panel(rect(0., 0., self.root.w() - 44., content.max(h)), self.p.paper);
        set!(list,setDocumentView:&*doc);
        self.y += h + 8.;
        doc
    }
    pub fn at(&mut self, key: String, v: Obj) {
        self.fields.insert(key, v);
    }
    pub fn control(&self, key: &str) -> Obj {
        self.fields[key].clone()
    }
    pub fn val(&self, key: &str) -> String {
        self.fields.get(key).map(|v| v.value().trim().to_owned()).unwrap_or_default()
    }
    pub fn body(&self, key: &str) -> String {
        self.fields.get(key).map(contents).unwrap_or_default()
    }
    pub fn required(&self, key: &str) -> Result<String> {
        let value = self.val(key);
        if value.is_empty() {
            return Err("必填字段不能为空".into());
        }
        Ok(value)
    }
    pub fn reset_toggle(&self, key: &str) {
        if let Some(o) = self.fields.get(key) {
            set!(o,setState:0isize)
        }
    }
    pub fn on(&self, key: &str) -> bool {
        self.fields.get(key).is_some_and(Native::on)
    }
    pub fn idx(&self, key: &str) -> usize {
        self.fields.get(key).map_or(0, Native::picked)
    }
    pub fn choice(&self, key: &str) -> Result<String> {
        let popup = self.fields.get(key).ok_or("选项不可用")?;
        let s: Option<Str> = send!(popup, titleOfSelectedItem);
        s.map(|n| n.to_string()).ok_or_else(|| "请选择一项".into())
    }
    pub fn run(&mut self, title: &str, ok: &str) -> bool {
        let w = self.root.w();
        let h = self.y + 49.;
        self.root.set_frame(rect(0., 0., w, h));
        let (yes_box, no_box) = if let Some(boxes) = self.action_frames {
            boxes
        } else if self.compact_actions {
            (rect(w - 154., h - 33., 70., 25.), rect(w - 79., h - 33., 70., 25.))
        } else {
            line(&self.root, 0., self.y, w, 1., self.p.line, 0);
            (rect(w - 212., self.y + 10., 100., 28.), rect(w - 105., self.y + 10., 91., 28.))
        };
        let yes = button(&self.root, yes_box, ok, "modal.ok");
        set!(yes,setTag:907isize);
        set!(yes,setBezelColor:&*color(self.p.accent));
        let no = button(&self.root, no_box, "取消", "modal.cancel");
        set!(no,setTag:908isize);
        set!(yes,setKeyEquivalent:&*ns("\r"));
        set!(no,setKeyEquivalent:&*ns("\u{1b}"));
        let screen: Option<Obj> = unsafe { msg_send![class!(NSScreen), mainScreen] };
        let available = screen
            .map(|screen| {
                let frame: Rect = send!(screen, visibleFrame);
                (frame.size.height - 80.).max(260.)
            })
            .unwrap_or(700.);
        let visible_height = h.min(available);
        let wrapper = if h > visible_height {
            let wrapped = panel(rect(0., 0., w + 18., visible_height), self.p.bar);
            let scroll = scroll(&wrapped, wrapped.bounds(), self.p.bar, false);
            set!(scroll,setDocumentView:&*self.root);
            wrapped
        } else {
            self.root.clone()
        };
        let panel: Obj = unsafe {
            let a: Allocated<AnyObject> = msg_send![class!(NSPanel), alloc];
            msg_send![a,initWithContentRect:wrapper.bounds(),styleMask:1usize,backing:2usize,defer:false]
        };
        set!(panel,setTitle:&*ns(title));
        set!(panel,setReleasedWhenClosed:false);
        set!(panel,setContentView:&*wrapper);
        set!(panel, center);
        if let Some(first) = &self.first {
            set!(panel,setInitialFirstResponder:&**first)
        }
        let application: Obj = unsafe { msg_send![class!(NSApplication), sharedApplication] };
        #[cfg(test)]
        if let Some(response) =
            super::testing::dialog(title, &self.fields, &self.root, self.callback.as_deref())
        {
            return response;
        }
        if cfg!(debug_assertions)
            && let Some(path) = std::env::var_os("GITAA_CAPTURE_DIALOG")
        {
            set!(panel,orderFront:Option::<&AnyObject>::None);
            super::app::capture(&self.root, &path.to_string_lossy());
            set!(panel,orderOut:Option::<&AnyObject>::None);
            return false;
        }
        CALLBACK.with_borrow_mut(|cb| *cb = self.callback.take());
        // The default app timer is suspended by runModalForWindow:. Only the
        // picker, never the underlying workspace, may consume its completions.
        let timer=self.ticking.then(||unsafe{
            let timer:Obj=msg_send![class!(NSTimer),timerWithTimeInterval:0.035f64,target:&*super::target(),selector:objc2::sel!(modalPulse:),userInfo:Option::<&AnyObject>::None,repeats:true];
            let loop_:Obj=msg_send![class!(NSRunLoop),mainRunLoop];
            let _:()=msg_send![&*loop_,addTimer:&*timer,forMode:objc2_app_kit::NSModalPanelRunLoopMode];
            timer
        });
        let code: isize = send!(application,runModalForWindow:&*panel);
        if let Some(timer) = timer {
            set!(timer, invalidate)
        }
        CALLBACK.with_borrow_mut(|cb| *cb = None);
        set!(panel,orderOut:Option::<&AnyObject>::None);
        set!(yes, removeFromSuperview);
        set!(no, removeFromSuperview);
        code == 1
    }
}
pub fn respond(cmd: &str) -> bool {
    if let Some(id) = cmd.strip_prefix("dialog.") {
        CALLBACK.with_borrow(|f| {
            if let Some(action) = f {
                action(id)
            }
        });
        return true;
    }
    let answer = match cmd {
        "modal.ok" => 1isize,
        "modal.cancel" => 0isize,
        _ => return false,
    };
    let app: Obj = unsafe { msg_send![class!(NSApplication), sharedApplication] };
    set!(app,stopModalWithCode:answer);
    true
}
