//! Draw only the visible list rows. Each canvas retains the immutable row data it needs.
use super::native::*;
use objc2::{
    DefinedClass, MainThreadOnly, class, define_class, msg_send, rc::Retained, runtime::AnyObject,
};
use objc2_app_kit::NSView;
use objc2_foundation::NSObjectProtocol;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub paper: u32,
    pub bar: u32,
    pub files: u32,
    pub code: u32,
    pub selected_text: u32,
    pub fg: u32,
    pub muted: u32,
    pub line: u32,
    pub blue: u32,
    pub select: u32,
    pub added: u32,
    pub removed: u32,
    pub top: u32,
    pub dark: bool,
}
impl Palette {
    pub fn new(dark: bool) -> Self {
        if dark {
            Self {
                paper: 0x1e2535,
                bar: 0x283042,
                files: 0x1b1f2c,
                code: 0x0c1421,
                selected_text: 0x071724,
                fg: 0xe2e7ef,
                muted: 0xa3b1c5,
                line: 0x444b56,
                blue: 0x76baff,
                select: 0x3c9bfa,
                added: 0x085153,
                removed: 0x5e2833,
                top: 0x0b46a0,
                dark,
            }
        } else {
            Self {
                paper: 0xffffff,
                bar: 0xf5f5f5,
                files: 0xffffff,
                code: 0xffffff,
                selected_text: 0xffffff,
                fg: 0x152a46,
                muted: 0x53657d,
                line: 0xcccccc,
                blue: 0x0065ef,
                select: 0x3399ff,
                added: 0xddffdd,
                removed: 0xfee8e9,
                top: 0x0747a6,
                dark,
            }
        }
    }
}
pub type Drawing = Rc<dyn Fn(Rect, bool)>;
#[derive(Default)]
struct PaintState {
    draw: RefCell<Option<Drawing>>,
    hovered: std::cell::Cell<bool>,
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
            if let Some(draw)=self.ivars().draw.borrow().as_ref(){
                let p:Option<Obj>=unsafe{msg_send![self,superview]};
                let selected=p.is_some_and(|p|{
                    let ok:bool=send!(p,respondsToSelector:objc2::sel!(isSelected));
                    ok && {let b:bool=send!(p,isSelected);b}
                });
                if !selected&&self.ivars().hovered.get(){
                    alpha(0x2684ff,0.12).setFill();
                    unsafe{let _:()=msg_send![class!(NSBezierPath),fillRect:self.bounds()];}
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
pub fn child(parent: &Obj, r: Rect, rgb: u32, mask: usize) -> Obj {
    let v = panel(r, rgb);
    v.resize(mask);
    parent.add(&v);
    v
}
pub fn line(parent: &Obj, x: f64, y: f64, w: f64, h: f64, rgb: u32, mask: usize) {
    child(parent, rect(x, y, w, h), rgb, mask);
}
pub fn fill(r: Rect, rgb: u32) {
    if r.size.width <= 0. || r.size.height <= 0. {
        return;
    }
    color(rgb).setFill();
    unsafe {
        let _: () = msg_send![class!(NSBezierPath),fillRect:r];
    }
}
pub fn round(r: Rect, radius: f64, rgb: u32) {
    let path: Obj = unsafe {
        msg_send![class!(NSBezierPath),bezierPathWithRoundedRect:r, xRadius:radius, yRadius:radius]
    };
    color(rgb).setFill();
    set!(path, fill);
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

/// Draw a stable local avatar without sending contributor addresses to a third party.
pub fn avatar(frame: Rect, name: &str, email: &str, p: Palette) -> Obj {
    let parts = name.split_whitespace().collect::<Vec<_>>();
    let initials = if parts.len() > 1 {
        parts.iter().take(2).filter_map(|s| s.chars().next()).collect::<String>()
    } else {
        name.chars().take(1).collect()
    }
    .to_uppercase();
    let palette = [0x226697, 0x326b64, 0x45588b, 0x674ba1, 0x906038, 0x356b86, 0x256285];
    let rgb = palette[email.bytes().map(usize::from).sum::<usize>() % palette.len()];
    let view = canvas(
        frame,
        Rc::new(move |r, _| {
            let n = r.size.height;
            round(r, 2., if initials.is_empty() { p.muted } else { rgb });
            print(r, &initials, &font(n * 0.44, true), 0xffffff, 1)
        }),
    );
    view.tip(&format!("{name}  {email}"));
    view
}
