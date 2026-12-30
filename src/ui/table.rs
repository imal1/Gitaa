use super::{
    art::{canvas, update},
    emit,
    native::*,
    target,
};
use objc2::{
    DefinedClass, MainThreadOnly, class, define_class, msg_send,
    rc::{Allocated, Retained},
    runtime::AnyObject,
};
use objc2_app_kit::{NSOutlineView, NSTableRowView, NSTableViewSelectionHighlightStyle};
use objc2_foundation::{NSObject, NSObjectProtocol};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

type BranchHit = Box<dyn Fn(usize) -> Option<String>>;
define_class!(
    // Clicking a branch jumps to history and can replace the entire outline
    // before AppKit dispatches doubleAction. Hit-test the actual second click.
    #[unsafe(super=NSOutlineView)]
    #[thread_kind=MainThreadOnly]
    #[ivars=RefCell<Option<BranchHit>>]
    struct GitaaNavigation;
    unsafe impl NSObjectProtocol for GitaaNavigation {}
    impl GitaaNavigation {
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &AnyObject) {
            let clicks:isize=send!(event,clickCount);
            if clicks==2 && let Some(hit)=self.ivars().borrow().as_ref() {
                let point:NSPoint=send!(event,locationInWindow);
                let local:NSPoint=send!(self,convertPoint:point,fromView:Option::<&AnyObject>::None);
                let row:isize=send!(self,rowAtPoint:local);
                if row>=0 {
                    let item:Option<Obj>=send!(self,itemAtRow:row);
                    if let Some(target)=item.and_then(|v|hit(item_index(&v))) {
                        emit(format!("double.branch:{target}"));
                        return;
                    }
                }
            }
            unsafe{let _:()=msg_send![super(self),mouseDown:event];}
        }
    }
);

define_class!(
    #[unsafe(super=NSTableRowView)]
    #[thread_kind=MainThreadOnly]
    #[ivars=u32]
    struct GitaaNavRow;
    unsafe impl NSObjectProtocol for GitaaNavRow {}
    impl GitaaNavRow{
        #[unsafe(method(drawBackgroundInRect:))]
        fn paint_background(&self,_rect:Rect){
            let r:Rect=unsafe{msg_send![self,bounds]};
            let pill=rect(4.,2.,(r.size.width-8.).max(0.),(r.size.height-4.).max(0.));
            super::art::round(pill,8.,*self.ivars());
        }
    }
);

pub type Painter = Rc<dyn Fn(usize, Rect, bool)>;
#[derive(Default, Clone)]
pub struct Tree {
    pub children: Vec<Vec<usize>>,
    pub roots: Vec<usize>,
}
impl Tree {
    pub fn add(&mut self, parent: Option<usize>) -> usize {
        let i = self.children.len();
        self.children.push(vec![]);
        if let Some(p) = parent {
            self.children[p].push(i)
        } else {
            self.roots.push(i)
        }
        i
    }
}
struct Rows {
    count: usize,
    paint: Painter,
    label: Rc<dyn Fn(usize) -> String>,
    tree: Option<Tree>,
    items: Vec<Obj>,
}
impl Rows {
    fn children(&self, item: Option<&AnyObject>) -> &[usize] {
        let Some(tree) = &self.tree else { return &[] };
        match item {
            None => &tree.roots,
            Some(i) => tree.children.get(item_index(i)).map(|v| v.as_slice()).unwrap_or_default(),
        }
    }
}
fn item_index(item: &AnyObject) -> usize {
    unsafe { msg_send![item, unsignedIntegerValue] }
}
#[derive(Copy, Clone)]
pub struct RowStyle {
    pub height: f64,
    pub color: Option<u32>,
    pub disclosure: bool,
}
const FILE_DRAG: &str = "local.gitaa.status-row";
const DRAG_MOVE: usize = 16;
type ContextItems = Vec<(&'static str, &'static str)>;
type MenuFactory = Rc<dyn Fn(usize, usize) -> ContextItems>;
#[derive(Default)]
struct State {
    viewport: Rc<Cell<(f64, f64)>>,
    factory: RefCell<Option<MenuFactory>>,
    data: RefCell<Option<Rows>>,
    quiet: Cell<bool>,
    key: RefCell<String>,
    table: RefCell<Option<Obj>>,
    style: RefCell<Vec<RowStyle>>,
}
define_class!(
    #[unsafe(super=NSObject)]
    #[thread_kind=MainThreadOnly]
    #[ivars=State]
    struct GitaaRows;
    unsafe impl NSObjectProtocol for GitaaRows {}
    impl GitaaRows{
        #[unsafe(method(clipChanged:))]
        fn clip_changed(&self, note:&AnyObject){
            let clip:Obj=send!(note,object);
            let bounds:Rect=send!(clip,bounds);
            let next=(bounds.origin.x,bounds.size.width);
            if self.ivars().viewport.replace(next)==next{return}
            // The table and its cell canvases have separate backing layers.
            // Invalidate only the visible, already materialized diff cells.
            let document:Option<Obj>=send!(clip,documentView);
            if let Some(view)=document{
                let rows:objc2_foundation::NSRange=send!(view,rowsInRect:bounds);
                for row in rows.location..rows.end(){
                    let cell:Option<Obj>=send!(view,viewAtColumn:0isize,row:row as isize,makeIfNecessary:false);
                    if let Some(cell)=cell {
                        let visible:Rect=send!(cell,visibleRect);
                        set!(cell,setNeedsDisplayInRect:visible);
                    }
                }
            }
        }
        #[unsafe(method_id(tableView:pasteboardWriterForRow:))]
        fn writer(&self,_t:&AnyObject,row:isize)->Option<Obj>{self.drag_writer(row as usize)}
        #[unsafe(method_id(outlineView:pasteboardWriterForItem:))]
        fn outline_writer(&self,_t:&AnyObject,item:&AnyObject)->Option<Obj>{self.drag_writer(item_index(item))}
        #[unsafe(method(tableView:validateDrop:proposedRow:proposedDropOperation:))]
        fn can_receive(&self,t:&AnyObject,info:&AnyObject,_row:isize,_op:usize)->usize{
            if self.drag_source(t,info).is_none(){return 0}
            set!(t,setDropRow:-1isize,dropOperation:0usize);DRAG_MOVE
        }
        #[unsafe(method(outlineView:validateDrop:proposedItem:proposedChildIndex:))]
        fn can_receive_items(&self,t:&AnyObject,info:&AnyObject,_item:Option<&AnyObject>,_idx:isize)->usize{
            if self.drag_source(t,info).is_none(){return 0}
            set!(t,setDropItem:Option::<&AnyObject>::None,dropChildIndex:-1isize);DRAG_MOVE
        }
        #[unsafe(method(tableView:acceptDrop:row:dropOperation:))]
        fn receive(&self,t:&AnyObject,info:&AnyObject,_row:isize,_op:usize)->bool{self.accept_files(t,info)}
        #[unsafe(method(outlineView:acceptDrop:item:childIndex:))]
        fn receive_items(&self,t:&AnyObject,info:&AnyObject,_item:Option<&AnyObject>,_idx:isize)->bool{self.accept_files(t,info)}
        #[unsafe(method(numberOfRowsInTableView:))]
        fn count(&self,_t:&AnyObject)->isize{self.ivars().data.borrow().as_ref().map_or(0,|d|d.count) as isize}
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn row(&self,t:&AnyObject,_col:Option<&AnyObject>,idx:isize)->Retained<AnyObject>{
            self.make_cell(t,idx as usize)
        }
        #[unsafe(method(tableView:heightOfRow:))]
        fn table_height(&self,t:&AnyObject,row:isize)->f64{
            self.ivars().style.borrow().get(row as usize).map_or_else(||unsafe{msg_send![t,rowHeight]},|r|r.height)
        }
        #[unsafe(method(outlineView:heightOfRowByItem:))]
        fn height(&self,t:&AnyObject,item:&AnyObject)->f64{
            self.ivars().style.borrow().get(item_index(item)).map_or_else(||unsafe{msg_send![t,rowHeight]},|r|r.height)
        }
        #[unsafe(method(outlineView:shouldShowOutlineCellForItem:))]
        fn disclosure(&self,_t:&AnyObject,item:&AnyObject)->bool{
            self.ivars().style.borrow().get(item_index(item)).is_none_or(|s|s.disclosure)
        }
        #[unsafe(method_id(outlineView:rowViewForItem:))]
        fn row_background(&self,_t:&AnyObject,item:&AnyObject)->Option<Obj>{
            self.ivars().style.borrow().get(item_index(item)).and_then(|s|s.color).map(|rgb|{
                let alloc=GitaaNavRow::alloc(mtm()).set_ivars(rgb);
                let row:Retained<GitaaNavRow>=unsafe{msg_send![super(alloc),initWithFrame:rect(0.,0.,100.,25.)]};
                unsafe{Retained::cast_unchecked(row)}
            })
        }
        #[unsafe(method(outlineView:numberOfChildrenOfItem:))]
        fn count_children(&self,_t:&AnyObject,parent:Option<&AnyObject>)->isize{
            self.ivars().data.borrow().as_ref().map_or(0,|d|d.children(parent).len()) as isize
        }
        #[unsafe(method(outlineView:isItemExpandable:))]
        fn expandable(&self,_t:&AnyObject,parent:Option<&AnyObject>)->bool{
            self.ivars().data.borrow().as_ref().is_some_and(|d|!d.children(parent).is_empty())
        }
        #[unsafe(method_id(outlineView:child:ofItem:))]
        fn child(&self,_t:&AnyObject,index:isize,parent:Option<&AnyObject>)->Option<Retained<AnyObject>>{
            self.ivars().data.borrow().as_ref().and_then(|data|data.children(parent).get(index as usize).and_then(|i|data.items.get(*i).cloned()))
        }
        #[unsafe(method_id(outlineView:viewForTableColumn:item:))]
        fn item(&self,t:&AnyObject,_col:Option<&AnyObject>,item:&AnyObject)->Retained<AnyObject>{
            self.make_cell(t,item_index(item))
        }
        #[unsafe(method(menuNeedsUpdate:))]
        fn update_menu(&self,menu:&AnyObject){
            let state=self.ivars();
            let factory=state.factory.borrow();
            let Some(choices)=factory.as_ref()else{return};
            let view=state.table.borrow();
            let Some(table)=view.as_ref()else{return};
            let click:isize=send!(table,clickedRow);
            let row=if click>=0{click}else{send!(table,selectedRow)};
            if row<0{return}
            let selected:bool=send!(table,isRowSelected:row);
            let n=if selected{send!(table,numberOfSelectedRows)}else{1usize};
            let id=if state.data.borrow().as_ref().is_some_and(|d|d.tree.is_some()){
                let Some(item):Option<Obj>=send!(table,itemAtRow:row)else{return};
                item_index(&item)
            }else{row as usize};
            let menu=unsafe{Retained::retain(menu as *const AnyObject as *mut AnyObject)}.unwrap();
            super::menu::replace(&menu,&choices(id,n));
        }
        // AppKit's clickedRow is transient. Resolve it while the contextual menu is opening.
        #[unsafe(method(menuWillOpen:))]
        fn opening(&self,menu:&AnyObject){
            let view=self.ivars().table.borrow();
            let Some(table)=view.as_ref()else{return};
            let row:isize=send!(table,clickedRow);
            if row<0{
                let selected:isize=send!(table,selectedRow);
                if selected<0{unsafe{let _:()=msg_send![menu,cancelTracking];}}
                return
            }
            let selected:bool=send!(table,isRowSelected:row);
            if !selected{
                let rows:Obj=unsafe{msg_send![class!(NSIndexSet),indexSetWithIndex:row as usize]};
                self.ivars().quiet.set(*self.ivars().key.borrow()=="nav");
                set!(table,selectRowIndexes:&*rows,byExtendingSelection:false);
                self.ivars().quiet.set(false);
            }
        }
        #[unsafe(method(tableViewSelectionDidChange:))]
        fn changed(&self,_note:&AnyObject){self.notify()}
        #[unsafe(method(outlineViewSelectionDidChange:))]
        fn outline_changed(&self,_note:&AnyObject){self.notify()}
    }
);
impl GitaaRows {
    fn drag_writer(&self, index: usize) -> Option<Obj> {
        if !matches!(self.ivars().key.borrow().as_str(), "pending" | "staged") {
            return None;
        }
        let item: Obj = unsafe { msg_send![class!(NSPasteboardItem), new] };
        let ok: bool = send!(item,setString:&*ns(&index.to_string()),forType:&*ns(FILE_DRAG));
        ok.then_some(item)
    }
    fn drag_source(&self, t: &AnyObject, info: &AnyObject) -> Option<Obj> {
        let src: Option<Obj> = send!(info, draggingSource);
        let src = src?;
        let is_table: bool = send!(src,isKindOfClass:class!(NSTableView));
        if !is_table {
            return None;
        }
        let a: Option<Obj> = send!(src, window);
        let b: Option<Obj> = send!(t, window);
        if !std::ptr::eq(&*a?, &*b?) {
            return None;
        }
        matches!(
            (identifier(&src).as_str(), identifier(t).as_str()),
            ("pending", "staged") | ("staged", "pending")
        )
        .then_some(src)
    }
    fn accept_files(&self, t: &AnyObject, info: &AnyObject) -> bool {
        let Some(src) = self.drag_source(t, info) else { return false };
        let board: Obj = send!(info, draggingPasteboard);
        let Some(items): Option<Obj> = send!(board, pasteboardItems) else { return false };
        let n: usize = send!(items, count);
        if n == 0 {
            return false;
        }
        let mut ids = Vec::with_capacity(n);
        for i in 0..n {
            let item: Obj = send!(items,objectAtIndex:i);
            let value: Option<Str> = send!(item,stringForType:&*ns(FILE_DRAG));
            let Some(value) = value else { return false };
            ids.push(value.to_string());
        }
        emit(format!("stageDrop:{}:{:p}:{}", identifier(&src), &*src, ids.join(",")));
        true
    }
    fn notify(&self) {
        if !self.ivars().quiet.get() {
            if let Some(table) = self.ivars().table.borrow().as_ref() {
                set!(table,setNeedsDisplay:true)
            }
            let key = self.ivars().key.borrow().clone();
            if !super::dialog::respond(&key) {
                emit(key)
            }
        }
    }
    fn make_cell(&self, table: &AnyObject, index: usize) -> Obj {
        let cached: Option<Obj> =
            unsafe { msg_send![table,makeViewWithIdentifier:&*ns("gt-cell"),owner:self] };
        let data = self.ivars().data.borrow();
        let (paint, accessibility) = match data.as_ref().filter(|d| index < d.count) {
            Some(r) => {
                let painter = r.paint.clone();
                let paint: super::art::Drawing =
                    Rc::new(move |bounds, chosen| painter(index, bounds, chosen));
                (paint, (r.label)(index))
            }
            None => (Rc::new(|_: Rect, _: bool| {}) as super::art::Drawing, String::new()),
        };
        let view = if let Some(o) = cached {
            update(&o, paint);
            o
        } else {
            let o = canvas(rect(0., 0., 120., 20.), paint);
            o.set_id("gt-cell");
            if self.ivars().key.borrow().as_str() == "bookmarks" {
                super::art::hover_on_visible_row(&o)
            }
            o
        };
        set!(view,setAccessibilityElement:true);
        set!(view,setAccessibilityRole:&*ns("AXStaticText"));
        set!(view,setAccessibilityLabel:&*ns(&accessibility));
        view
    }
}

pub struct Table {
    pub view: Obj,
    pub scroll: Obj,
    initial_width: f64,
    source: Retained<GitaaRows>,
    pub outline: bool,
}
impl Table {
    pub fn new(
        parent: &Obj,
        r: Rect,
        key: &str,
        height: f64,
        bg: u32,
        outline: bool,
        multi: bool,
    ) -> Self {
        Self::build(parent, r, key, height, Some(bg), outline, multi)
    }
    pub fn new_transparent(
        parent: &Obj,
        r: Rect,
        key: &str,
        height: f64,
        outline: bool,
        multi: bool,
    ) -> Self {
        Self::build(parent, r, key, height, None, outline, multi)
    }
    fn build(
        parent: &Obj,
        r: Rect,
        key: &str,
        height: f64,
        bg: Option<u32>,
        outline: bool,
        multi: bool,
    ) -> Self {
        let source: Retained<GitaaRows> = unsafe {
            let o = GitaaRows::alloc(mtm()).set_ivars(State::default());
            msg_send![super(o), init]
        };
        source.ivars().key.replace(key.into());
        let scroll = if let Some(rgb) = bg {
            scroll(parent, r, rgb, true)
        } else {
            transparent_scroll(parent, r, key != "nav")
        };
        let f = rect(0., 0., r.size.width, r.size.height);
        let t = if key == "nav" {
            let alloc = GitaaNavigation::alloc(mtm()).set_ivars(RefCell::default());
            let nav: Retained<GitaaNavigation> = unsafe { msg_send![super(alloc),initWithFrame:f] };
            unsafe { Retained::cast_unchecked(nav) }
        } else if outline {
            new_view!(NSOutlineView, f)
        } else {
            new_view!(NSTableView, f)
        };
        t.set_id(key);
        if let Some(rgb) = bg {
            t.bg(rgb);
        } else {
            let clear: Color = unsafe { msg_send![class!(NSColor), clearColor] };
            set!(t, setBackgroundColor: &*clear);
        }
        t.resize(FLEX_W);
        let label = match key {
            "nav" => "工作区与引用",
            "log" => "提交历史",
            "diff" | "dialog.pickDiff" => "文件差异",
            "bookmarks" => "仓库列表",
            "combined" => "文件状态",
            "staged" => "已暂存文件",
            "pending" => "未暂存文件",
            "revisionFiles" => "提交文件",
            "annotation" => "逐行追溯",
            _ => key,
        };
        set!(t,setAccessibilityLabel:&*ns(label));
        set!(t,setStyle:4isize);
        set!(t,setRowHeight:height);
        set!(t,setIntercellSpacing:size(0.,0.));
        set!(t,setHeaderView:Option::<&AnyObject>::None);
        set!(t,setAllowsMultipleSelection:multi);
        set!(t,setAllowsEmptySelection:true);
        set!(t,setUsesAutomaticRowHeights:false);
        set!(t,setFocusRingType:1usize);
        // Our canvases paint the selection, including its transparent corners.
        set!(t,setSelectionHighlightStyle:NSTableViewSelectionHighlightStyle::None);
        set!(t,setColumnAutoresizingStyle:1usize);
        let col: Obj = unsafe {
            let a: Allocated<AnyObject> = msg_send![class!(NSTableColumn), alloc];
            msg_send![a,initWithIdentifier:&*ns("content")]
        };
        set!(col,setMinWidth:15.0f64);
        set!(col,setWidth:r.size.width);
        set!(col,setResizingMask:1usize);
        set!(t,addTableColumn:&*col);
        if outline {
            set!(t,setOutlineTableColumn:&*col);
            set!(t,setIndentationPerLevel:14.0f64);
            set!(t,setAutoresizesOutlineColumn:false);
        }
        set!(t,setDataSource:&*source);
        set!(t,setDelegate:&*source);
        set!(t,setTarget:&*target());
        set!(t,setDoubleAction:objc2::sel!(doubleFire:));
        if matches!(key, "staged" | "pending" | "combined" | "diff") {
            set!(t,setAction:objc2::sel!(mouseFire:));
        }
        if matches!(key, "staged" | "pending") {
            let types: Obj = unsafe { msg_send![class!(NSArray),arrayWithObject:&*ns(FILE_DRAG)] };
            set!(t,registerForDraggedTypes:&*types);
            set!(t,setDraggingSourceOperationMask:DRAG_MOVE,forLocal:true);
            set!(t,setDraggingSourceOperationMask:0usize,forLocal:false);
        }
        set!(scroll,setDocumentView:&*t);
        Self { view: t, scroll, source, outline, initial_width: r.size.width }
    }
    pub fn needs_reflow(&self) -> bool {
        (self.initial_width - self.scroll.w()).abs() >= 1.
    }
    pub fn style(&self, styles: Vec<RowStyle>) {
        self.source.ivars().style.replace(styles);
    }
    pub fn branch_hit(&self, hit: impl Fn(usize) -> Option<String> + 'static) {
        let nav = self.view.downcast_ref::<GitaaNavigation>().expect("navigation outline");
        nav.ivars().replace(Some(Box::new(hit)));
    }
    pub fn menu(&self, menu: &Obj) {
        self.source.ivars().table.replace(Some(self.view.clone()));
        set!(menu,setDelegate:&*self.source);
        set!(self.view,setMenu:&**menu)
    }
    pub fn contextual(&self, choices: impl Fn(usize, usize) -> ContextItems + 'static) {
        self.source.ivars().factory.replace(Some(Rc::new(choices)));
        self.menu(&super::menu::context(&[]));
    }
    pub fn watch_horizontal_scroll(&self) -> Rc<Cell<(f64, f64)>> {
        let clip: Obj = send!(self.scroll, contentView);
        let area: Rect = send!(clip, bounds);
        let viewport = self.source.ivars().viewport.clone();
        viewport.set((area.origin.x, area.size.width));
        set!(clip,setPostsBoundsChangedNotifications:true);
        let center: Obj = unsafe { msg_send![class!(NSNotificationCenter), defaultCenter] };
        set!(center,addObserver:&*self.source, selector:objc2::sel!(clipChanged:), name:&*ns("NSViewBoundsDidChangeNotification"),object:&*clip);
        viewport
    }
    pub fn width(&self, n: f64) {
        let cols: Obj = send!(self.view, tableColumns);
        let col: Obj = send!(cols,objectAtIndex:0usize);
        let width = n.max(self.scroll.w()).ceil();
        set!(self.view,setColumnAutoresizingStyle:0usize);
        set!(col,setResizingMask:0usize);
        set!(col,setMaxWidth:1e7f64);
        set!(col,setMinWidth:15.0f64);
        set!(col,setWidth:width);
        self.view.resize(0);
        set!(self.view,setFrameSize:size(width,self.view.h()));
    }
    pub fn load(
        &self,
        len: usize,
        tree: Option<Tree>,
        label: impl Fn(usize) -> String + 'static,
        paint: impl Fn(usize, Rect, bool) + 'static,
    ) {
        self.silent(|| {
            let items = if tree.is_some() {
                (0..len)
                    .map(|i| unsafe { msg_send![class!(NSNumber),numberWithUnsignedInteger:i] })
                    .collect()
            } else {
                vec![]
            };
            self.source.ivars().data.replace(Some(Rows {
                count: len,
                paint: Rc::new(paint),
                label: Rc::new(label),
                tree,
                items,
            }));
            set!(self.view, reloadData);
            if self.outline {
                set!(self.view,expandItem:Option::<&AnyObject>::None,expandChildren:true);
            }
        });
    }
    pub fn expand(&self, id: usize, yes: bool) {
        if let Some(items) = self.source.ivars().data.borrow().as_ref()
            && let Some(item) = items.items.get(id)
        {
            if yes { set!(self.view,expandItem:&**item) } else { set!(self.view,collapseItem:&**item) }
        }
    }
    pub fn expandable(&self, id: usize) -> bool {
        self.source
            .ivars()
            .data
            .borrow()
            .as_ref()
            .and_then(|d| d.tree.as_ref())
            .and_then(|tree| tree.children.get(id))
            .is_some_and(|c| !c.is_empty())
    }
    pub fn expanded(&self, id: usize) -> bool {
        if let Some(items) = self.source.ivars().data.borrow().as_ref()
            && let Some(item) = items.items.get(id)
        {
            send!(self.view,isItemExpanded:&**item)
        } else {
            false
        }
    }
    fn silent(&self, f: impl FnOnce()) {
        self.source.ivars().quiet.set(true);
        f();
        self.source.ivars().quiet.set(false)
    }
    pub fn select(&self, ids: &[usize], ensure: bool) {
        self.silent(|| {
            let set: Obj = unsafe { msg_send![class!(NSMutableIndexSet), indexSet] };
            let count: isize = send!(self.view, numberOfRows);
            let mut first = None;
            for &idx in ids {
                let row: isize = if self.outline {
                    if let Some(d) = self.source.ivars().data.borrow().as_ref()
                        && let Some(it) = d.items.get(idx)
                    {
                        send!(self.view,rowForItem:&**it)
                    } else {
                        -1
                    }
                } else {
                    idx as isize
                };
                if row >= 0 && row < count {
                    set!(set,addIndex:row as usize);
                    first.get_or_insert(row);
                }
            }
            set!(self.view,selectRowIndexes:&*set,byExtendingSelection:false);
            if let Some(row) = first
                && ensure
            {
                set!(self.view,scrollRowToVisible:row)
            }
        })
    }
    pub fn index(&self, row: isize) -> Option<usize> {
        if row < 0 {
            return None;
        }
        if self.outline {
            let it: Option<Obj> = send!(self.view,itemAtRow:row);
            it.map(|v| item_index(&v))
        } else {
            Some(row as usize)
        }
    }
    pub fn clicked(&self) -> Option<usize> {
        self.index(send!(self.view, clickedRow))
    }
    pub fn selected(&self) -> Vec<usize> {
        let ids: Obj = send!(self.view, selectedRowIndexes);
        let mut i: usize = send!(ids, firstIndex);
        let mut indices = vec![];
        while i < isize::MAX as usize {
            if let Some(idx) = self.index(i as isize) {
                indices.push(idx)
            }
            i = send!(ids,indexGreaterThanIndex:i);
        }
        indices
    }
    pub fn origin(&self) -> NSPoint {
        let area: Rect = send!(self.view, visibleRect);
        area.origin
    }
    pub fn restore(&self, p: NSPoint) {
        set!(self.view,scrollPoint:p)
    }
}
impl Drop for Table {
    fn drop(&mut self) {
        self.source.ivars().quiet.set(true);
        if self.source.ivars().viewport.get().1 > 0. {
            let center: Obj = unsafe { msg_send![class!(NSNotificationCenter), defaultCenter] };
            set!(center,removeObserver:&*self.source);
        }
        self.source.ivars().table.take();
        let menu: Option<Obj> = send!(self.view, menu);
        if let Some(menu) = menu {
            set!(menu,setDelegate:Option::<&AnyObject>::None)
        }
        set!(self.view,setDelegate:Option::<&AnyObject>::None);
        set!(self.view,setDataSource:Option::<&AnyObject>::None)
    }
}
