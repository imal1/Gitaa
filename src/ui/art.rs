//! Draw only the visible list rows. Each canvas retains the immutable row data it needs.
use super::native::*;
use objc2::{
    DefinedClass, MainThreadOnly, class, define_class, msg_send, rc::Retained, runtime::AnyObject,
};
use objc2_app_kit::NSView;
use objc2_foundation::NSObjectProtocol;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Material {
    #[default]
    Standard,
    Clear,
    Solid,
}
impl Material {
    pub fn from_str(s: &str) -> Self {
        match s {
            "clear" | "透亮" => Self::Clear,
            "solid" | "降低透明度" => Self::Solid,
            _ => Self::Standard,
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Clear => "clear",
            Self::Solid => "solid",
        }
    }
    pub fn effective(self, reduced: bool) -> Self {
        if reduced && self != Self::Clear { Self::Solid } else { self }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub paper: u32,
    pub bar: u32,
    pub files: u32,
    pub code: u32,
    pub selected_text: u32,
    pub fg: u32,
    pub muted: u32,
    pub hint: u32,
    pub line: u32,
    pub soft: u32,
    pub blue: u32,
    pub accent: u32,
    pub select: u32,
    pub added: u32,
    pub removed: u32,
    pub green: u32,
    pub red: u32,
    pub amber: u32,
    pub code_kw: u32,
    pub code_fn: u32,
    pub code_str: u32,
    pub code_ln: u32,
    pub dark: bool,
    pub material: Material,
}
impl Palette {
    pub fn new(dark: bool) -> Self {
        Self::with_material(dark, Material::Standard)
    }
    pub fn with_material(dark: bool, material: Material) -> Self {
        if dark {
            Self {
                paper: 0x1c2027,
                bar: 0x242932,
                files: 0x1c2027,
                code: 0x1c2027,
                selected_text: 0xf3f5fb,
                fg: 0xf3f5fb,
                muted: 0xbdc6d5,
                hint: 0xabb7c7,
                line: 0x353f4e,
                soft: 0x29313e,
                blue: 0x67b5ff,
                accent: 0x0876e6,
                select: 0x244673,
                added: 0x163d30,
                removed: 0x49262e,
                green: 0x66dcab,
                red: 0xff9692,
                amber: 0xf0a84b,
                code_kw: 0xed99d6,
                code_fn: 0x7fbaff,
                code_str: 0xffac8e,
                code_ln: 0xa2b1c6,
                dark,
                material,
            }
        } else {
            Self {
                paper: 0xffffff,
                bar: 0xf6f8fb,
                files: 0xffffff,
                code: 0xffffff,
                selected_text: 0x19212c,
                fg: 0x19212c,
                muted: 0x566375,
                hint: 0x637184,
                line: 0xdce2ea,
                soft: 0xeef2f7,
                blue: 0x006ee6,
                accent: 0x0071e3,
                select: 0xdbeaff,
                added: 0xe0f7e8,
                removed: 0xffe9ea,
                green: 0x098458,
                red: 0xc63839,
                amber: 0xbb6a04,
                code_kw: 0x9c358e,
                code_fn: 0x165aaf,
                code_str: 0xb1392b,
                code_ln: 0x647387,
                dark,
                material,
            }
        }
    }
    pub fn toolbar_tint(self) -> (u32, f64) {
        match (self.dark, self.material) {
            (_, Material::Solid) => (self.bar, 1.0),
            (false, _) => (0xffffff, 0.28),
            (true, _) => (0x263245, 0.30),
        }
    }
    pub fn sidebar_tint(self) -> (u32, f64) {
        match (self.dark, self.material) {
            (_, Material::Solid) => (self.bar, 1.0),
            (false, _) => (0xf4f9ff, 0.33),
            (true, _) => (0x1c2634, 0.24),
        }
    }
    // Apply the reading surface once, above the same glass as the sidebar.
    // Nested splits and scrolling content must leave that surface visible.
    pub fn content_opacity(self) -> f64 {
        match self.material {
            Material::Standard => 0.44,
            Material::Clear => 0.34,
            Material::Solid => 1.,
        }
    }
    pub fn surface(self, parent: &Obj, r: Rect, rgb: u32, mask: usize) -> Obj {
        let v = tinted_panel(r, rgb, self.content_opacity());
        v.resize(mask);
        parent.add(&v);
        v
    }
    pub fn highlight(self, r: Rect, rgb: u32) {
        fill_alpha(r, rgb, if self.material == Material::Solid { 1. } else { 0.68 });
    }
    pub fn selection(self, r: Rect) {
        let inset = rect(r.origin.x + 4., r.origin.y + 1., r.size.width - 8., r.size.height - 2.);
        round_alpha(inset, 7., self.select, if self.material == Material::Solid { 1. } else { 0.8 });
    }
    pub fn row_alt(self) -> u32 {
        if self.dark { 0x21262f } else { 0xf9fafc }
    }
}
pub type Drawing = Rc<dyn Fn(Rect, bool)>;
#[derive(Default)]
struct PaintState {
    draw: RefCell<Option<Drawing>>,
    hovered: std::cell::Cell<bool>,
    #[cfg(test)]
    last_draw: std::cell::Cell<Option<Rect>>,
}
define_class!(
    // SAFETY: immutable drawing closure plus main-thread AppKit view.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[ivars = PaintState]
    struct GitaaCanvas;
    unsafe impl NSObjectProtocol for GitaaCanvas {}
    impl GitaaCanvas {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self)->bool{true}
        #[unsafe(method(drawRect:))]
        fn draw(&self,_dirty:Rect){
            #[cfg(test)]
            self.ivars().last_draw.set(Some(_dirty));
            if let Some(draw)=self.ivars().draw.borrow().as_ref(){
                let p:Option<Obj>=unsafe{msg_send![self,superview]};
                let selected=p.is_some_and(|p|{
                    let ok:bool=send!(p,respondsToSelector:objc2::sel!(isSelected));
                    ok && {let b:bool=send!(p,isSelected);b}
                });
                if !selected&&self.ivars().hovered.get(){
                    let r=self.bounds();
                    round_alpha(rect(2.,1.,r.size.width-4.,r.size.height-2.),8.,0x2684ff,0.12);
                }
                draw(self.bounds(),selected);
            }
        }
        #[unsafe(method(mouseEntered:))]
        fn enter(&self,_event:&AnyObject){self.ivars().hovered.set(true);self.setNeedsDisplay(true)}
        #[unsafe(method(mouseExited:))]
        fn leave(&self,_event:&AnyObject){self.ivars().hovered.set(false);self.setNeedsDisplay(true)}
        #[unsafe(method(draggingEntered:))]
        fn drop_type(&self,_sender:&AnyObject)->usize{1}
        #[unsafe(method(performDragOperation:))]
        fn drop_files(&self,sender:&AnyObject)->bool{
            let paste:Obj=unsafe{msg_send![sender,draggingPasteboard]};
            open_files(&paste)
        }
    }
);
#[cfg(test)]
pub fn take_last_draw(view: &Obj) -> Option<Rect> {
    view.downcast_ref::<GitaaCanvas>().expect("canvas").ivars().last_draw.take()
}
pub fn canvas(r: Rect, draw: Drawing) -> Obj {
    let obj = GitaaCanvas::alloc(mtm()).set_ivars(PaintState::default());
    let obj: Retained<GitaaCanvas> = unsafe { msg_send![super(obj),initWithFrame:r] };
    obj.ivars().draw.replace(Some(draw));
    unsafe { Retained::cast_unchecked(obj) }
}
pub fn hover_on_visible_row(view: &Obj) {
    let area: Obj = unsafe {
        let o: objc2::rc::Allocated<AnyObject> = msg_send![class!(NSTrackingArea), alloc];
        // Enter/exit tracking, active in the key window, following the visible rectangle.
        msg_send![o,initWithRect:view.bounds(),options:0x221usize,owner:&**view,userInfo:Option::<&AnyObject>::None]
    };
    set!(view,addTrackingArea:&*area)
}
pub fn update(view: &Obj, draw: Drawing) {
    let v = view.downcast_ref::<GitaaCanvas>().expect("canvas");
    v.ivars().hovered.set(false);
    v.ivars().draw.replace(Some(draw));
    v.setNeedsDisplay(true);
}
pub fn panel(r: Rect, rgb: u32) -> Obj {
    canvas(r, Rc::new(move |r, _| fill(r, rgb)))
}
pub fn clear_panel(r: Rect) -> Obj {
    canvas(r, Rc::new(|_, _| {}))
}
pub fn tinted_panel(r: Rect, rgb: u32, a: f64) -> Obj {
    canvas(r, Rc::new(move |r, _| fill_alpha(r, rgb, a)))
}
pub fn child(parent: &Obj, r: Rect, rgb: u32, mask: usize) -> Obj {
    let v = panel(r, rgb);
    v.resize(mask);
    parent.add(&v);
    v
}
pub fn glass_backdrop(parent: &Obj, r: Rect, p: Palette) -> Obj {
    if p.material == Material::Solid {
        return child(parent, r, p.bar, FILL);
    }
    // The glass must sample the transparent window directly, without another
    // visual effect or the web prototype's blue background underneath.
    let backdrop = if let Some(cls) = objc2::runtime::AnyClass::get(c"NSGlassEffectView") {
        let view = new_view(cls, r);
        let style: isize = if p.material == Material::Clear { 1 } else { 0 };
        set!(view, setStyle: style);
        // Our labels have fixed colors. Preserve contrast even over a black
        // or white window, especially with the less diffused clear style.
        let (rgb, opacity) = if p.dark { (0x000000, 0.55) } else { (0xffffff, 0.42) };
        let contrast = tinted_panel(view.bounds(), rgb, opacity);
        contrast.resize(FILL);
        set!(view, setContentView: &*contrast);
        view
    } else {
        let view = new_view(class!(NSVisualEffectView), r);
        let mat: isize = if p.material == Material::Clear { 13 } else { 7 };
        set!(view, setMaterial: mat);
        set!(view, setBlendingMode: 0isize); // BehindWindow
        set!(view, setState: 1isize); // Active
        view
    };
    backdrop.resize(FILL);
    parent.add(&backdrop);
    backdrop
}
pub fn glass_pill(parent: &Obj, r: Rect, radius: f64, p: Palette, mask: usize) -> Obj {
    if p.material != Material::Solid
        && let Some(cls) = objc2::runtime::AnyClass::get(c"NSGlassEffectView")
    {
        let view = new_view(cls, r);
        let style: isize = if p.material == Material::Clear { 1 } else { 0 };
        set!(view, setStyle: style);
        set!(view, setCornerRadius: radius);
        let (rgb, a) = if p.dark { (0x242a35, 0.72) } else { (0xfafcff, 0.78) };
        set!(view, setTintColor: &*alpha(rgb, a));
        view.resize(mask);
        parent.add(&view);
        let content = clear_panel(view.bounds());
        content.resize(FILL);
        set!(view, setContentView: &*content);
        return content;
    }
    let rgb = if p.dark { 0x242a35 } else { 0xfafcff };
    let v = canvas(
        r,
        Rc::new(move |r, _| {
            round_alpha(r, radius, rgb, if p.material == Material::Solid { 1.0 } else { 0.94 });
            stroke_round(
                rect(0.5, 0.5, r.size.width - 1., r.size.height - 1.),
                radius,
                1.,
                p.line,
                0.9,
            );
        }),
    );
    v.resize(mask);
    parent.add(&v);
    v
}
pub fn line(parent: &Obj, x: f64, y: f64, w: f64, h: f64, rgb: u32, mask: usize) {
    child(parent, rect(x, y, w, h), rgb, mask);
}
pub fn fill(r: Rect, rgb: u32) {
    fill_alpha(r, rgb, 1.)
}
pub fn fill_alpha(r: Rect, rgb: u32, a: f64) {
    if r.size.width <= 0. || r.size.height <= 0. {
        return;
    }
    alpha(rgb, a).setFill();
    unsafe {
        let _: () = msg_send![class!(NSBezierPath),fillRect:r];
    }
}
pub fn round(r: Rect, radius: f64, rgb: u32) {
    round_alpha(r, radius, rgb, 1.)
}
pub fn round_alpha(r: Rect, radius: f64, rgb: u32, a: f64) {
    if r.size.width <= 0. || r.size.height <= 0. {
        return;
    }
    let path: Obj = unsafe {
        msg_send![class!(NSBezierPath),bezierPathWithRoundedRect:r, xRadius:radius, yRadius:radius]
    };
    alpha(rgb, a).setFill();
    set!(path, fill);
}
pub fn stroke_round(r: Rect, radius: f64, width: f64, rgb: u32, a: f64) {
    if r.size.width <= 0. || r.size.height <= 0. {
        return;
    }
    let path: Obj = unsafe {
        msg_send![class!(NSBezierPath),bezierPathWithRoundedRect:r, xRadius:radius, yRadius:radius]
    };
    set!(path, setLineWidth: width);
    alpha(rgb, a).setStroke();
    set!(path, stroke);
}
pub fn dash_line(a: NSPoint, b: NSPoint, thickness: f64, rgb: u32) {
    let p: Obj = unsafe { msg_send![class!(NSBezierPath), bezierPath] };
    set!(p, moveToPoint: a);
    set!(p, lineToPoint: b);
    set!(p, setLineWidth: thickness);
    let pattern: [f64; 2] = [3.0, 3.0];
    set!(p, setLineDash: pattern.as_ptr(), count: 2isize, phase: 0.0f64);
    color(rgb).setStroke();
    set!(p, stroke);
}
pub fn oval(x: f64, y: f64, rad: f64, rgb: u32) {
    let path: Obj = unsafe {
        msg_send![class!(NSBezierPath),bezierPathWithOvalInRect:rect(x-rad,y-rad,rad*2.,rad*2.)]
    };
    color(rgb).setFill();
    set!(path, fill);
}
pub fn curve(a: NSPoint, b: NSPoint, thickness: f64, rgb: u32) {
    let p: Obj = unsafe { msg_send![class!(NSBezierPath), bezierPath] };
    set!(p,moveToPoint:a);
    if a.x == b.x || a.y == b.y {
        set!(p,lineToPoint:b)
    } else {
        let mid = (b.y + a.y) / 2.;
        set!(p,curveToPoint:b, controlPoint1:pt(a.x,mid), controlPoint2:pt(b.x,mid));
    }
    set!(p,setLineWidth:thickness);
    color(rgb).setStroke();
    set!(p, stroke);
}
pub fn path(points: &[(f64, f64)], thickness: f64, rgb: u32) {
    if points.is_empty() {
        return;
    }
    let p: Obj = unsafe { msg_send![class!(NSBezierPath), bezierPath] };
    for (idx, &(x, y)) in points.iter().enumerate() {
        if idx == 0 { set!(p,moveToPoint:pt(x,y)) } else { set!(p,lineToPoint:pt(x,y)) }
    }
    set!(p,setLineWidth:thickness);
    set!(p,setLineCapStyle:1usize);
    set!(p,setLineJoinStyle:1usize);
    color(rgb).setStroke();
    set!(p, stroke);
}
pub fn attributes(face: &Font, rgb: u32) -> Obj {
    let d: Obj = unsafe { msg_send![class!(NSMutableDictionary), dictionary] };
    set!(d,setObject:&**face, forKey:&*ns("NSFont"));
    set!(d,setObject:&*color(rgb), forKey:&*ns("NSColor"));
    d
}
pub fn print(r: Rect, s: &str, face: &Font, rgb: u32, align: i8) {
    if r.size.width < 1. || r.size.height < 1. || s.is_empty() {
        return;
    }
    let attr = attributes(face, rgb);
    let text = ns(s);
    let dim: NSSize = send!(text,sizeWithAttributes:&*attr);
    let x = match align {
        1 => r.origin.x + (r.size.width - dim.width) / 2.,
        2 => r.origin.x + r.size.width - dim.width,
        _ => r.origin.x,
    };
    let y = r.origin.y + (r.size.height - dim.height) / 2.;
    unsafe {
        let _: () = msg_send![class!(NSGraphicsContext), saveGraphicsState];
        let _: () = msg_send![class!(NSBezierPath),clipRect:r];
        let _: () = msg_send![&*text,drawAtPoint:pt(x.round(),y.round()), withAttributes:&*attr];
        let _: () = msg_send![class!(NSGraphicsContext), restoreGraphicsState];
    }
}
pub fn symbol(name: &str, r: Rect, rgb: u32) {
    let img: Option<Obj> = unsafe {
        msg_send![class!(NSImage),imageWithSystemSymbolName:&*ns(name), accessibilityDescription:Option::<&NSString>::None]
    };
    if let Some(img) = img {
        let config: Obj = unsafe {
            msg_send![class!(NSImageSymbolConfiguration),configurationWithPointSize:r.size.height, weight:0.0f64]
        };
        let colors: Obj = unsafe { msg_send![class!(NSArray),arrayWithObject:&*color(rgb)] };
        let palette: Obj = unsafe {
            msg_send![class!(NSImageSymbolConfiguration),configurationWithPaletteColors:&*colors]
        };
        let config: Obj = send!(config,configurationByApplyingConfiguration:&*palette);
        let image: Option<Obj> = send!(img,imageWithSymbolConfiguration:&*config);
        if let Some(image) = image {
            let dim: NSSize = send!(image, size);
            let factor = (r.size.width / dim.width.max(1.)).min(r.size.height / dim.height.max(1.));
            let w = dim.width * factor;
            let h = dim.height * factor;
            let dest = rect(
                (r.origin.x + (r.size.width - w) / 2.).round(),
                (r.origin.y + (r.size.height - h) / 2.).round(),
                w,
                h,
            );
            set!(image,drawInRect:dest, fromRect:rect(0.,0.,0.,0.), operation:2usize, fraction:1.0f64, respectFlipped:true, hints:Option::<&AnyObject>::None);
        }
    }
}
pub fn drag_target(root: &Obj) {
    let types: Obj = unsafe { msg_send![class!(NSMutableArray), array] };
    for ty in ["public.file-url", "NSFilenamesPboardType"] {
        set!(types,addObject:&*ns(ty))
    }
    set!(root,registerForDraggedTypes:&*types);
}
pub fn open_files(board: &AnyObject) -> bool {
    let classes: Obj = unsafe { msg_send![class!(NSArray),arrayWithObject:class!(NSURL)] };
    let urls: Option<Obj> =
        send!(board,readObjectsForClasses:&*classes,options:Option::<&AnyObject>::None);
    let mut paths = vec![];
    if let Some(urls) = urls {
        let n: usize = send!(urls, count);
        for i in 0..n {
            let url: Obj = send!(urls,objectAtIndex:i);
            let file: bool = send!(url, isFileURL);
            if !file {
                continue;
            }
            let host: Option<Str> = send!(url, host);
            if host.is_some_and(|h| !h.is_empty() && h.to_string() != "localhost") {
                continue;
            }
            let path: Option<Str> = send!(url, path);
            if let Some(p) = path {
                paths.push(p.to_string())
            }
        }
    }
    if paths.is_empty()
        && let Some(names) = send!(board,propertyListForType:&*ns("NSFilenamesPboardType"))
    {
        let names: Obj = names;
        let array: bool = send!(names,isKindOfClass:class!(NSArray));
        if !array {
            return false;
        }
        let n: usize = send!(names, count);
        for i in 0..n {
            let file: Obj = send!(names,objectAtIndex:i);
            let string: bool = send!(file,isKindOfClass:class!(NSString));
            if string {
                let path: Str = send!(file, description);
                paths.push(path.to_string())
            }
        }
    }
    let mut any = false;
    for path in paths {
        if std::path::Path::new(&path).is_absolute() && !path.contains('\0') {
            super::emit(format!("open_path:{path}"));
            any = true
        }
    }
    any
}

/// Draw a circular initial avatar matching the design palette.
pub fn draw_avatar(r: Rect, name: &str, email: &str, p: Palette) {
    let parts = name.split_whitespace().collect::<Vec<_>>();
    let initials = if parts.len() > 1 {
        parts.iter().take(2).filter_map(|s| s.chars().next()).collect::<String>()
    } else if name.chars().all(|c| !c.is_ascii()) {
        name.chars().last().map(|c| c.to_string()).unwrap_or_default()
    } else {
        name.chars().take(1).collect()
    }
    .to_uppercase();
    let palette = [0x0079e9, 0x13a07b, 0x965bdf, 0xe38328, 0xdb5493, 0x4684a8];
    let seed = if email.is_empty() { name } else { email };
    let rgb = palette[seed.bytes().map(usize::from).sum::<usize>() % palette.len()];
    let d = r.size.width.min(r.size.height);
    let circle =
        rect(r.origin.x + (r.size.width - d) / 2., r.origin.y + (r.size.height - d) / 2., d, d);
    round(circle, d / 2., if initials.is_empty() { p.muted } else { rgb });
    print(circle, &initials, &font((d * 0.44).max(9.), true), 0xffffff, 1);
}

/// Draw a stable local avatar without sending contributor addresses to a third party.
pub fn avatar(frame: Rect, name: &str, email: &str, p: Palette) -> Obj {
    let name_owned = name.to_owned();
    let email_owned = email.to_owned();
    let view = canvas(frame, Rc::new(move |r, _| draw_avatar(r, &name_owned, &email_owned, p)));
    view.tip(&format!("{name}  {email}"));
    view
}
