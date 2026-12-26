//! The table paints its graph and text together so tracks cross row boundaries
//! cleanly. Its header and visible rows share the same live column widths.
use super::{app::LogRow, art::*, native::*};
use objc2::{
    DefinedClass, MainThreadOnly, class, define_class, msg_send, rc::Retained, runtime::AnyObject,
};
use objc2_app_kit::NSView;
use objc2_foundation::NSObjectProtocol;
use std::{cell::Cell, rc::Rc};

pub const KEYS: [&str; 4] = ["log.graph", "log.date", "log.author", "log.id"];
const MIN: [f64; 4] = [36., 64., 52., 55.];
pub type Shared = Rc<Cell<Columns>>;
#[derive(Clone, Copy)]
pub struct Columns {
    widths: [f64; 4],
    lanes: usize,
}
impl Columns {
    pub fn new(lanes: usize, graph: Option<f64>) -> Self {
        let adaptive = (lanes as f64 * 12. + 14.).clamp(81., 245.);
        Self { widths: [graph.unwrap_or(adaptive), 115., 110., 60.], lanes }
    }
    pub fn stored(rows: &[Rc<LogRow>], cfg: &gitaa::config::Config) -> Self {
        let mut cols = Self::new(rows.iter().map(|r| r.graph.width).max().unwrap_or(1), None);
        for (i, key) in KEYS.iter().enumerate() {
            if let Some(v) = cfg.splits.get(*key) {
                cols.widths[i] = v.clamp(MIN[i], 3000.)
            }
        }
        cols
    }
    pub fn positions(self, width: f64) -> [f64; 5] {
        let end = width - 19.;
        let mut adjusted = self.widths;
        // Leave a readable subject column in compact windows without erasing the
        // user's preferred widths when resizing a window or its sidebar.
        let needed = adjusted.iter().sum::<f64>();
        let available = end - 104.;
        if needed > available {
            let floor = MIN.iter().sum::<f64>();
            let fraction = ((available - floor) / (needed - floor).max(1.)).clamp(0., 1.);
            for (i, col) in adjusted.iter_mut().enumerate() {
                *col = MIN[i] + ((*col - MIN[i]) * fraction).floor()
            }
        }
        let [graph, date, author, sha] = adjusted;
        [graph, end - date - author - sha, end - author - sha, end - sha, end]
    }
    pub fn step(self, graph: f64) -> f64 {
        ((graph - 20.) / (self.lanes.saturating_sub(1).max(1) as f64)).min(12.)
    }
    fn drag(self, width: f64, i: usize, delta: f64) -> Self {
        let x = self.positions(width);
        let mut next = self;
        next.widths = [x[0], x[2] - x[1], x[3] - x[2], x[4] - x[3]];
        let initial = next.widths[i];
        next.widths[i] = (initial + if i == 0 { delta } else { -delta })
            .round()
            .clamp(MIN[i], (initial + x[1] - x[0] - 104.).max(MIN[i]));
        next
    }
}
struct State {
    colors: Palette,
    layout: Shared,
    table: Obj,
    drag: Cell<Option<(usize, f64, Columns)>>,
}
impl State {
    fn hit(&self, width: f64, x: f64) -> Option<usize> {
        self.layout.get().positions(width)[..4].iter().position(|p| (*p - x).abs() <= 4.)
    }
}
define_class!(
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[ivars=State]
    struct GitaaLogHeader;
    unsafe impl NSObjectProtocol for GitaaLogHeader{}
    impl GitaaLogHeader{
        #[unsafe(method(isFlipped))]
        fn flipped(&self)->bool{true}
        #[unsafe(method(drawRect:))]
        fn draw(&self,_dirty:Rect){
            let r=self.bounds();
            let p=self.ivars().colors;
            fill(r,p.paper);
            let ends=self.ivars().layout.get().positions(r.size.width);
            let mut x=0.;
            for (end,label)in ends.into_iter().zip(["图谱","提交说明","日期","作者","提交"]){
                fill(rect(x,0.,1.,20.),if p.dark{p.line}else{0xe5e5e5});
                print(rect(x+1.,0.,end-x-2.,20.),label,&font(11.5,false),p.muted,1);
                x=end;
            }
            fill(rect(0.,19.,r.size.width,1.),p.line)
        }
        #[unsafe(method(resetCursorRects))]
        fn cursors(&self){
            let cursor:Obj=unsafe{msg_send![class!(NSCursor),resizeLeftRightCursor]};
            for x in self.ivars().layout.get().positions(self.bounds().size.width).into_iter().take(4){
                set!(self,addCursorRect:rect(x-4.,0.,8.,20.),cursor:&*cursor);
            }
        }
        #[unsafe(method(mouseDown:))]
        fn start_drag(&self,event:&AnyObject){
            let point:NSPoint=send!(event,locationInWindow);
            let local:NSPoint=send!(self,convertPoint:point,fromView:Option::<&AnyObject>::None);
            let state=self.ivars();
            if let Some(i)=state.hit(self.bounds().size.width,local.x){
                let count:isize=send!(event,clickCount);
                if count>1{super::emit(format!("columnReset:{i}"));return}
                state.drag.set(Some((i,point.x,state.layout.get())));
            }
        }
        #[unsafe(method(mouseDragged:))]
        fn drag(&self,event:&AnyObject){
            let state=self.ivars();
            if let Some((i,x,init))=state.drag.get(){
                let point:NSPoint=send!(event,locationInWindow);
                state.layout.set(init.drag(self.bounds().size.width,i,point.x-x));
                self.setNeedsDisplay(true);
                set!(state.table,setNeedsDisplay:true);
            }
        }
        #[unsafe(method(mouseUp:))]
        fn finish_drag(&self,event:&AnyObject){
            if let Some((i,_,_))=self.ivars().drag.get(){
                set!(self,mouseDragged:event);
                self.ivars().drag.set(None);
                super::emit(format!("columnWidth:{i}:{}",self.ivars().layout.get().widths[i]));
            }
        }
    }
);
pub fn install(host: &Obj, table: &Obj, layout: Shared, p: Palette) -> Obj {
    let state = State { colors: p, layout, table: table.clone(), drag: Cell::new(None) };
    let object = GitaaLogHeader::alloc(mtm()).set_ivars(state);
    let header: Retained<GitaaLogHeader> =
        unsafe { msg_send![super(object),initWithFrame:rect(0.,26.,host.w(),20.)] };
    let header: Obj = unsafe { Retained::cast_unchecked(header) };
    header.resize(FLEX_W);
    header.tip("拖动分隔线调整列宽，双击恢复默认宽度");
    set!(header,setAccessibilityElement:true);
    set!(header,setAccessibilityRole:&*ns("AXGroup"));
    set!(header,setAccessibilityLabel:&*ns("图谱、提交说明、日期、作者、提交 ID"));
    let menu =
        super::menu::context(&[("设置历史列宽…", "columnSettings"), ("恢复默认列宽", "columnReset")]);
    set!(header,setMenu:&*menu);
    host.add(&header);
    header
}
