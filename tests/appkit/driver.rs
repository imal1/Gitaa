//! Only compiled into the test executable. Never supplies replies to production dialogs.
use super::{
    app::{self, App},
    native::*,
};
use objc2::runtime::AnyObject;
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    path::PathBuf,
};

mod account;
pub use account::{intercept_link, keychain};

#[derive(Default)]
struct Driver {
    queue: VecDeque<Value>,
    responses: VecDeque<Value>,
    expected: String,
    reports: Vec<Value>,
}
fn fail(msg: &str) -> ! {
    eprintln!("AppKit assertion failed: {msg}");
    account::close();
    std::process::exit(1)
}
thread_local! {
    static DRIVER:RefCell<Driver>=RefCell::new({
        let mut driver=Driver::default();
        if let Some(path)=std::env::var_os("GITAA_TEST_SCENARIO"){
            driver.queue=serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            if let Some(mode)=std::env::args().nth(1).filter(|s|s.starts_with("--edit-")){
                let edits:Value=serde_json::from_str(&std::env::var("GITAA_EDITOR_INPUT").unwrap_or_default()).unwrap();
                driver.responses.push_back(edits[mode].clone());
            }
        }
        driver
    });
}
fn enabled() -> bool {
    std::env::var_os("GITAA_TEST_SCENARIO").is_some()
}
fn destination(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("GITAA_TEST_OUTPUT").unwrap()).join(name)
}
pub fn expected_error(message: &str) -> bool {
    if !enabled() {
        return false;
    }
    let expected = DRIVER.with_borrow_mut(|v| std::mem::take(&mut v.expected));
    if expected.is_empty() || !message.contains(&expected) {
        fail(message)
    }
    true
}
fn respond(title: &str) -> Value {
    let Some(response) = DRIVER.with_borrow_mut(|d| d.responses.pop_front()) else {
        fail(&format!("unexpected dialog {title}"))
    };
    let expected = response["title"].as_str().unwrap_or("");
    if !title.contains(expected) {
        fail(&format!("dialog {title} instead of {expected}"))
    }
    response
}
fn input(field: &Obj, value: &Value) {
    if let Some(text) = value.as_str() {
        let is_text: bool = send!(field,respondsToSelector:objc2::sel!(setString:));
        if is_text { set!(field,setString:&*ns(text)) } else { field.set_value(text) }
    } else if let Some(on) = value.as_bool() {
        set!(field,setState:isize::from(on))
    } else if let Some(idx) = value.as_i64() {
        let valid: bool = send!(field,respondsToSelector:objc2::sel!(selectItemAtIndex:));
        if valid {
            set!(field,selectItemAtIndex:idx as isize)
        } else {
            set!(field,setSelectedSegment:idx as isize)
        }
    } else {
        fail("unexpected field type")
    }
}
struct LivePanel {
    root: Obj,
    fields: HashMap<String, Obj>,
    steps: VecDeque<Value>,
    ticks: usize,
}
thread_local! {static PANEL:RefCell<Option<LivePanel>>=const{RefCell::new(None)};}
pub fn modal_pulse() {
    PANEL.with_borrow_mut(|store| {
        let Some(panel) = store.as_mut() else { return };
        panel.ticks += 1;
        if panel.ticks > 600 {
            fail("modal event loop stalled")
        }
        let Some(step) = panel.steps.front() else { fail("modal test ran out of steps") };
        for (key, expected) in step["waitFor"].as_object().into_iter().flatten() {
            let value = panel.fields[key].value();
            if !value.contains(expected.as_str().unwrap()) {
                if panel.ticks == 280 && matches!(key.as_str(), "state" | "commit" | "local" | "path") {
                    eprintln!("Modal waiting for {key} ({expected}), saw {value:?}");
                }
                return;
            }
        }
        let step = panel.steps.pop_front().unwrap();
        for (key, value) in step["set"].as_object().into_iter().flatten() {
            input(&panel.fields[key], value)
        }
        if let Some(event) = step["action"].as_str() {
            let sender = &panel.fields[event];
            let receiver: Obj = send!(sender, target);
            set!(receiver,fire:&**sender);
        }
        if let Some(key) = step["select"].as_str() {
            let table = &panel.fields[key];
            let idx = step["at"].as_u64().unwrap() as usize;
            let count: isize = send!(table, numberOfRows);
            if idx >= count as usize {
                fail("modal row out of range")
            }
            let rows: Obj =
                unsafe { objc2::msg_send![objc2::class!(NSIndexSet),indexSetWithIndex:idx] };
            set!(table,selectRowIndexes:&*rows,byExtendingSelection:false);
        }
        if let Some(name) = step["capture"].as_str() {
            shot(&panel.root, name)
        }
        if let Some(accept) = step["accept"].as_bool() {
            if !panel.steps.is_empty() {
                fail("pending modal actions at dismissal")
            }
            *store = None;
            super::dialog::respond(if accept { "modal.ok" } else { "modal.cancel" });
        }
    })
}
pub fn dialog(
    title: &str,
    fields: &HashMap<String, Obj>,
    root: &Obj,
    handler: Option<&dyn Fn(&str)>,
) -> Option<bool> {
    if !enabled() {
        return None;
    }
    let response = respond(title);
    if let Some(steps) = response["live"].as_array() {
        PANEL.with_borrow_mut(|v| {
            *v = Some(LivePanel {
                root: root.clone(),
                fields: fields.clone(),
                steps: steps.clone().into(),
                ticks: 0,
            })
        });
        return None;
    }
    if let Some(form) = response["fields"].as_object() {
        for (key, v) in form {
            input(fields.get(key).unwrap_or_else(|| fail(&format!("{title} missing {key}"))), v)
        }
    }
    if let Some(changes) = response["interactions"].as_array() {
        for action in changes {
            if let Some(values) = action["set"].as_object() {
                for (key, v) in values {
                    input(fields.get(key).unwrap_or_else(|| fail(key)), v)
                }
            }
            if let Some(event) = action["event"].as_str() {
                handler.unwrap_or_else(|| fail("missing dialog handler"))(event)
            }
            if let Some(expected) = action["expect"].as_object() {
                for (key, value) in expected {
                    let f = fields.get(key).unwrap_or_else(|| fail(key));
                    let actual = if value.is_boolean() {
                        json!(f.on())
                    } else if value.is_number() {
                        json!(f.picked())
                    } else if value.is_array() {
                        let values: Obj = send!(f, objectValues);
                        let n: usize = send!(values, count);
                        json!(
                            (0..n)
                                .map(|i| {
                                    let value: Str = send!(values,objectAtIndex:i);
                                    value.to_string()
                                })
                                .collect::<Vec<_>>()
                        )
                    } else {
                        json!(f.value())
                    };
                    if actual != *value {
                        fail(&format!("{key} expected {value}, got {actual}"))
                    }
                }
            }
        }
    }
    if let Some(name) = response["capture"].as_str() {
        shot(root, name)
    }
    Some(!response["cancel"].as_bool().unwrap_or(false))
}
pub fn path(title: &str) -> Option<Option<PathBuf>> {
    if !enabled() {
        return None;
    }
    let response = respond(title);
    Some(response["path"].as_str().map(PathBuf::from))
}
pub fn alert(title: &str, detail: &str, buttons: &[&str], custom: Option<&Obj>) -> Option<usize> {
    if !enabled() {
        return None;
    }
    let response = respond(title);
    if let Some(expected) = response["detailContains"].as_str()
        && !detail.contains(expected)
    {
        fail(&format!("alert {title} didn't contain {expected}"))
    }
    if let Some(path) = response["rewrite"].as_str() {
        let p = PathBuf::from(path).canonicalize().unwrap();
        if !p.starts_with(std::env::var_os("GITAA_TEST_ROOT").map(PathBuf::from).unwrap())
            || !p.is_file()
        {
            fail("outside fixture")
        }
        std::fs::write(p, response["contents"].as_str().unwrap()).unwrap();
    }
    if let Some(expected) = response["reportContains"].as_array() {
        let parent = custom.unwrap_or_else(|| fail("missing report"));
        let children: Obj = send!(parent, subviews);
        let scroll: Obj = send!(children, firstObject);
        let text: Obj = send!(scroll, documentView);
        let content: Str = send!(text, string);
        let content = content.to_string();
        for part in expected {
            if !content.contains(part.as_str().unwrap()) {
                fail(&format!("report {title} missing {part} in {content}"))
            }
        }
        if let Some(excluded) = response["reportExcludes"].as_array() {
            for part in excluded {
                if content.contains(part.as_str().unwrap()) {
                    fail(&format!("report {title} unexpectedly contains {part}"))
                }
            }
        }
    }
    if let Some(values) = response["values"].as_array() {
        let parent = custom.unwrap_or_else(|| fail("missing alert accessory"));
        let children: Obj = send!(parent, subviews);
        for (n, value) in values.iter().enumerate() {
            let field: Obj = send!(children,objectAtIndex:2*n+1);
            input(&field, value);
        }
    }
    let answer = response["answer"].as_u64().unwrap_or(0) as usize;
    if answer >= buttons.len() {
        fail("invalid alert choice")
    }
    Some(answer)
}
fn shot(view: &Obj, name: &str) {
    if !app::capture(view, &destination(&format!("{name}.png")).to_string_lossy()) {
        fail("rendering failed")
    }
}
fn check_backdrop(app: &App, material: &str) {
    // cacheDisplayInRect omits the scene behind the window. Check the live
    // window and the bottom view, not a temporary glass notification.
    let root: Obj = send!(app.window, contentView);
    let children: Obj = send!(root, subviews);
    let backdrop: Obj = send!(children, firstObject);
    let opaque: bool = send!(app.window, isOpaque);
    let bg: Color = send!(app.window, backgroundColor);
    let solid = material == "solid" || (material == "standard" && reduce_transparency());
    let alpha = if solid { 1. } else { 0. };
    if opaque != solid || bg.alphaComponent() != alpha {
        fail("window opacity does not match its material")
    }
    if backdrop.bounds().size != root.bounds().size {
        fail("backdrop does not cover the window")
    }
    if let Some(cls) = objc2::runtime::AnyClass::get(c"NSGlassEffectView") {
        let glass: bool = send!(backdrop, isKindOfClass: cls);
        if glass == solid {
            fail("unexpected window glass effect")
        }
        if glass {
            let style: isize = send!(backdrop, style);
            let expected = if material == "clear" { 1 } else { 0 };
            if style != expected {
                fail("wrong window glass style")
            }
        }
    } else if !solid {
        let effect: bool = send!(backdrop, isKindOfClass: objc2::class!(NSVisualEffectView));
        if !effect {
            fail("missing fallback visual effect")
        }
        let mode: isize = send!(backdrop, blendingMode);
        if mode != 0 {
            fail("missing behind-window effect")
        }
    }
    if !solid {
        for (key, table) in &app.layout.tables {
            let clip: Obj = send!(table.scroll, contentView);
            let scroll_bg: bool = send!(table.scroll, drawsBackground);
            let clip_bg: bool = send!(clip, drawsBackground);
            let color: Color = send!(table.view, backgroundColor);
            if scroll_bg || clip_bg || color.alphaComponent() != 0. {
                fail(&format!("{key} obscures the window glass"))
            }
        }
        for key in ["description", "draft"] {
            if let Some(view) = app.layout.get(key) {
                let draws: bool = send!(view, drawsBackground);
                if draws {
                    fail(&format!("{key} obscures the window glass"))
                }
            }
        }
    }
}
fn coords(view: &Obj, root: &Obj) -> Value {
    let r: Rect = send!(view,convertRect:view.bounds(),toView:&**root);
    json!([r.origin.x, r.origin.y, r.size.width, r.size.height])
}
fn check_rounded_selection(view: &Obj, key: &str) {
    let style: isize = send!(view, selectionHighlightStyle);
    if style != -1 {
        fail(&format!("rectangular system highlight behind {key}"))
    }
    let row: isize = send!(view, selectedRow);
    if row < 0 {
        fail(&format!("no selection in {key}"))
    }
    let cell: Obj = send!(view,viewAtColumn:0isize,row:row,makeIfNecessary:true);
    let bounds = cell.bounds();
    let rep: Obj = send!(cell,bitmapImageRepForCachingDisplayInRect:bounds);
    set!(cell,cacheDisplayInRect:bounds,toBitmapImageRep:&*rep);
    let width: isize = send!(rep, pixelsWide);
    let height: isize = send!(rep, pixelsHigh);
    let sample = |x: f64, y: f64| {
        let x = (x * width as f64 / bounds.size.width) as isize;
        let y = (y * height as f64 / bounds.size.height) as isize;
        let mut pixel = [0usize; 8];
        set!(rep,getPixel:pixel.as_mut_ptr(),atX:x,y:y);
        pixel
    };
    let middle = bounds.size.height / 2.;
    // Inside the horizontal inset, the corner must still expose the background.
    let edge = sample(1., middle);
    if sample(5., middle) == edge || sample(5., 1.) != edge {
        fail(&format!("missing rounded selection in {key}"))
    }
}
fn inspect(app: &App, name: &str) {
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
    let root: Obj = send!(app.window, contentView);
    let mut frames = json!({});
    for (k, b) in &app.layout.fields {
        frames[k] = coords(b, &root);
    }
    for (k, t) in &app.layout.tables {
        frames[k] = coords(&t.scroll, &root);
    }
    for (k, s, _) in &app.layout.splits {
        frames[format!("split-{k}")] = coords(s, &root);
    }
    let s = &app.s;
    let navigation = app.nav.iter().map(|n| n.title.as_str()).collect::<Vec<_>>();
    let submitted = app
        .tasks
        .history
        .iter()
        .filter(|e| e.contains("$ git") || e.contains("$ hg"))
        .cloned()
        .collect::<Vec<_>>();
    let diff_viewport=app.layout.tables.get("diff").map(|t|{
        let count:isize=send!(t.view,numberOfRows);
        let mut h=0.0f64;
        for idx in 0..count.min(20){
            let row:Rect=send!(t.view,rectOfRow:idx);
            h=h.max(row.size.height)
        }
        json!({"left":t.origin().x,"height":h,"width":t.view.w(),"count":count,"wrap":app.cfg.wrap_diff,"split":app.layout.split_diff})
    });
    let mut report = json!({"name":name,"page":format!("{:?}",app.page),"frames":frames,"size":[root.w(),root.h()],
        "branch":s.snapshot.branch,"files":s.snapshot.files.len(),"staged":s.snapshot.count(true),"pending":s.snapshot.count(false),
        "imageBytes":s.images.as_ref().map(|p|[p.before.as_ref().map(Vec::len),p.after.as_ref().map(Vec::len)]),
        "annotated":s.annotations.as_ref().map(|v|v.iter().take(16).map(|line|(&line.commit.id,&line.code)).collect::<Vec<_>>()),
        "rows":s.rows.len(),"work":s.work_row,"file":s.file.as_ref().map(|f|f.path.clone()),"revision":s.revision,
        "portraits":app.portraits.count(),"columns":app.cfg.splits,"diffRows":app.layout.selected("diff"),"canPatch":app.can_patch(),"stats":s.stats.map(|n|[n.added,n.deleted,n.binary as u64]),"detail":s.detail.oid,"paths":s.detail.files.iter().map(|f|f.path.clone()).collect::<Vec<_>>(),"draft":s.draft,"nav":navigation,"diff":s.patch.changes().count(),"notice":app.notice,
        "tabs":app.cfg.open.len(),"tabPaths":app.cfg.open,"bookmarks":app.cfg.bookmarks.len(),"allBookmarks":app.cfg.bookmarks,"filtered":app.bookmark_ids,"selected":s.selected_paths,"offset":s.log_start,"more":s.more,"source":format!("{:?}",s.source),
        "scrollY":app.layout.tables.get("log").map(|t|t.origin().y),
        "row":s.revision.first().and_then(|oid|s.rows.iter().position(|r|r.commit.oid==*oid)),
        "first":s.rows.first().map(|r|r.commit.oid.clone()),"groups":app.cfg.groups,"commands":submitted,"theme":app.cfg.theme,"operation":s.snapshot.operation});
    report["head"] = json!(s.snapshot.head);
    report["material"] = json!(app.cfg.material);
    report["fullDiff"] = json!(s.full_diff);
    report["binary"] = json!(s.patch.binary);
    report["truncated"] = json!(s.patch.truncated);
    report["diffView"] = json!(diff_viewport);
    report["hosted"] = json!(app.hosted);
    report["accounts"] = json!(app.cfg.accounts.len());
    let application = NSApplication::sharedApplication(mtm());
    let visible: bool = send!(app.window, isVisible);
    report["windowVisible"] = json!(visible);
    report["dock"] = json!(application.activationPolicy() == NSApplicationActivationPolicy::Regular);
    if let Some(bar) = &app.menu_bar {
        let button: Obj = send!(bar.item, button);
        let image: Obj = send!(button, image);
        let template: bool = send!(image, isTemplate);
        let title: Str = send!(button, title);
        let tip: Str = send!(button, toolTip);
        let menu: Obj = send!(bar.item, menu);
        let count: isize = send!(menu, numberOfItems);
        let mut repositories = vec![];
        let actions = (0..count)
            .filter_map(|i| {
                let row: Obj = send!(menu,itemAtIndex:i);
                let enabled: bool = send!(row, isEnabled);
                let id = identifier(&row);
                if id.starts_with("menuRepo:") {
                    let title: Str = send!(row, title);
                    let tip: Str = send!(row, toolTip);
                    let state: isize = send!(row, state);
                    repositories.push(json!({"title":title.to_string(), "tip":tip.to_string(),
                        "selected":state==1}));
                }
                enabled.then_some(id)
            })
            .collect::<Vec<_>>();
        report["menuBar"] = json!({"title":title.to_string(),"tip":tip.to_string(),
            "template":template,"actions":actions,"repositories":repositories});
    }
    if app.page == app::Page::Clone {
        report["verifiedSource"] = json!(app.form.verification);
        report["repoName"] = json!(app.form.name);
    }
    DRIVER.with_borrow_mut(|d| d.reports.push(report));
}
fn check_finished() {
    DRIVER.with_borrow(|d| {
        if !d.expected.is_empty() || !d.responses.is_empty() {
            fail(&format!("unconsumed expectations {:?} {:?}", d.expected, d.responses))
        }
    });
}
pub fn drive(app: &mut App) -> bool {
    if !enabled() {
        return false;
    }
    if app.ticks < 3 {
        return true;
    }
    let during = DRIVER.with_borrow(|d| {
        d.queue.front().is_some_and(|s| {
            s["press"] == "cancelFormJob"
                || app.tasks.active().is_some_and(|t| s["duringTask"] == t.title)
        })
    });
    if !app.tasks.is_idle() && !during {
        return true;
    }
    app.ticks = 0;
    check_finished();
    let Some(step) = DRIVER.with_borrow_mut(|d| d.queue.pop_front()) else {
        let result = DRIVER.with_borrow(|d| serde_json::to_vec_pretty(&d.reports).unwrap());
        std::fs::write(destination("inspect.json"), result).unwrap();
        account::close();
        app.quit();
        return true;
    };
    if step["duringTask"].is_string() && !during {
        fail("expected the background task to still be running")
    }
    DRIVER.with_borrow_mut(|d| {
        d.responses = step["dialogs"].as_array().cloned().unwrap_or_default().into();
        d.expected = step["error"].as_str().unwrap_or("").to_string();
    });
    if step["temporaryKeychain"] == true {
        account::create();
        return true;
    }
    if let Some(fields) = step["fields"].as_object() {
        for (key, val) in fields {
            input(app.layout.get(key).unwrap_or_else(|| fail(&format!("field {key} missing"))), val)
        }
    }
    if let Some(action) = step["editDraft"].as_str() {
        use objc2_foundation::NSRange;
        let text = app.layout.get("draft").unwrap();
        if step["focus"] == true {
            let ok: bool = send!(app.window,makeFirstResponder:&**text);
            if !ok {
                fail("cannot focus draft")
            }
        }
        let focus: Obj = send!(app.window, firstResponder);
        if !std::ptr::eq(&*focus, &**text) {
            fail("draft lost first responder")
        }
        let value = step["text"].as_str().unwrap_or_default();
        let um: Obj = send!(text, undoManager);
        // Timer-driven actions have no NSEvent boundary, so give each edit
        // the undo group that a keyboard event would ordinarily provide.
        let mutating = matches!(action, "insert" | "composition");
        if mutating {
            set!(um,setGroupsByEvent:false);
            set!(um, beginUndoGrouping)
        }
        match action {
            "insert" => {
                let selection: NSRange = send!(text, selectedRange);
                set!(text,insertText:&*ns(value),replacementRange:selection);
                set!(text, breakUndoCoalescing);
            }
            "composition" => {
                let range: NSRange = send!(text, selectedRange);
                set!(text,setMarkedText:&*ns("zhongwen"),selectedRange:NSRange::new(8,0),replacementRange:range);
                if !app.composing() {
                    fail("IME detected as finished")
                }
                let marked: NSRange = send!(text, markedRange);
                set!(text,insertText:&*ns(value),replacementRange:marked);
                set!(text, unmarkText);
                set!(text, breakUndoCoalescing);
                if app.composing() {
                    fail("IME detected as active")
                }
            }
            "undo" | "redo" => {
                let undo: Obj = send!(text, undoManager);
                if action == "undo" { set!(undo, undo) } else { set!(undo, redo) }
            }
            "select" => set!(text,setSelectedRange:NSRange::new(1,2)),
            "check" => {
                let range: NSRange = send!(text, selectedRange);
                if contents(text) != value {
                    fail(&format!("expected {value:?}, found {:?}", contents(text)))
                }
                if let Some(caret) = step["caret"].as_array()
                    && (range.location != caret[0].as_u64().unwrap() as usize
                        || range.length != caret[1].as_u64().unwrap() as usize)
                {
                    fail(&format!("incorrect caret: {range:?}"))
                }
            }
            "expire" => {
                app.notice = "pending".into();
                app.notice_at = std::time::Instant::now() - std::time::Duration::from_secs(9)
            }
            _ => fail("unsupported draft test"),
        }
        if mutating {
            set!(um, endUndoGrouping);
            set!(um,setGroupsByEvent:true)
        }
    }
    if let Some(name) = step["file"].as_str() {
        let key = step["list"].as_str().unwrap_or("revisionFiles");
        let t = &app.layout.tables[key];
        let id = app.file_sets[key]
            .iter()
            .position(|f| f.path.to_string_lossy() == name)
            .unwrap_or_else(|| fail(&format!("no file {name}")));
        t.select(&[id], true);
        app.handle(key)
    }
    if let Some(name) = step["expand"].as_str() {
        let t = &app.layout.tables["nav"];
        t.expand(app.nav.iter().position(|n| n.title == name).unwrap(), true);
    }
    if let Some(name) = step["nav"].as_str() {
        let t = &app.layout.tables["nav"];
        let id = app
            .nav
            .iter()
            .position(|n| {
                n.title.starts_with(name)
                    && (step["remote"] != true
                        || n.action
                            .strip_prefix("ref:")
                            .and_then(|s| s.parse::<usize>().ok())
                            .and_then(|idx| app.s.snapshot.refs.get(idx))
                            .is_some_and(|r| r.kind == gitaa::vcs::repo::RefKind::Remote))
            })
            .unwrap_or_else(|| fail(&format!("no nav item {name}")));
        t.select(&[id], true);
        if t.selected() != [id] {
            fail(&format!("could not select {name}"))
        }
        if step["double"] == true {
            // Deliver the second click to the current outline, even if the first
            // click's jump to history has replaced the original table.
            let view = &t.view;
            let row: isize = send!(view, selectedRow);
            let area: Rect = send!(view,rectOfRow:row);
            let point = pt(area.size.width * 0.65, area.origin.y + area.size.height / 2.);
            let loc: NSPoint = send!(view,convertPoint:point,toView:Option::<&AnyObject>::None);
            let number: isize = send!(app.window, windowNumber);
            let event = |kind: usize| -> Obj {
                unsafe {
                    msg_send![class!(NSEvent),mouseEventWithType:kind,location:loc,modifierFlags:0usize,timestamp:0.0f64,windowNumber:number,context:Option::<&AnyObject>::None,eventNumber:1isize,clickCount:2isize,pressure:1.0f32]
                }
            };
            let application: Obj = unsafe { msg_send![class!(NSApplication), sharedApplication] };
            set!(application,postEvent:&*event(2),atStart:true);
            set!(view,mouseDown:&*event(1));
        } else if step["context"].as_bool() != Some(true) {
            app.handle("nav")
        }
    }
    if let Some(rows) = step["rapidLog"].as_array() {
        for row in rows {
            let row = row.as_u64().unwrap() as usize;
            app.layout.tables["log"].select(&[row], true);
            app.handle("log");
            if !app.s.detail.oid.is_empty()
                || app.s.file.is_some()
                || !app.s.patch.raw.is_empty()
                || app.enabled("applyLines")
            {
                fail("stale detail after selecting another commit")
            }
        }
    }
    if let Some(key) = step["select"].as_str() {
        let t = app.layout.tables.get(key).unwrap_or_else(|| fail(&format!("table {key} missing")));
        let ids = step["ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_u64().unwrap() as usize)
            .collect::<Vec<_>>();
        t.select(&ids, true);
        if ids != t.selected() {
            fail(&format!("selection {key} {:?} expected {:?}", t.selected(), ids))
        }
        app.handle(key);
    }
    if let Some(prefix) = step["parent"].as_str() {
        let tx = app.layout.get("description").unwrap();
        let s = contents(tx);
        let index = s.find(prefix).unwrap_or_else(|| fail(&format!("missing parent in {s}")));
        let offset = s[..index].encode_utf16().count();
        let storage: Obj = send!(tx, textStorage);
        let link: Option<Obj> = send!(storage,attribute:&*ns("NSLink"),atIndex:offset,effectiveRange:std::ptr::null_mut::<objc2_foundation::NSRange>());
        let link = link.unwrap_or_else(|| fail("missing parent link"));
        let delegate: Obj = send!(tx, delegate);
        let ok: bool = send!(delegate,textView:&**tx,clickedOnLink:&*link,atIndex:offset);
        if !ok {
            fail("parent navigation failed")
        }
    }
    if let Some(paths) = step["service"].as_array() {
        let board: Obj = unsafe { msg_send![class!(NSPasteboard), pasteboardWithUniqueName] };
        let array: Obj = unsafe { msg_send![class!(NSMutableArray), new] };
        for path in paths.iter().filter_map(|p| p.as_str()) {
            let url: Obj = unsafe { msg_send![class!(NSURL),fileURLWithPath:&*ns(path)] };
            set!(array,addObject:&*url)
        }
        let written: bool = send!(board,writeObjects:&*array);
        if !written {
            fail("write Finder pasteboard")
        }
        let app: Obj = unsafe { msg_send![class!(NSApplication), sharedApplication] };
        let provider: Obj = send!(app, servicesProvider);
        let mut error: *mut NSString = std::ptr::null_mut();
        set!(provider,openInGitaa:&*board,userData:Option::<&NSString>::None,error:&mut error as *mut *mut NSString);
        set!(board, releaseGlobally);
        if !error.is_null() {
            fail("Finder service rejected local file URLs")
        }
    }
    if let Some(from) = step["drag"].as_str() {
        drag(app, from, step["to"].as_str().unwrap(), step["rows"].as_array().unwrap());
    }
    if let Some(expected) = step["menuEnabled"].as_object() {
        CHECKS.with_borrow_mut(|checks| {
            checks.extend(expected.iter().map(|(k, v)| (k.clone(), v.as_bool().unwrap())))
        })
    }
    if let Some(required) = step["ax"].as_object() {
        for (key, want) in required {
            let view = app
                .layout
                .get(key)
                .or_else(|| app.layout.tables.get(key).map(|t| &t.view))
                .unwrap_or_else(|| fail(key));
            let label: Option<Str> = send!(view, accessibilityLabel);
            let value = label.map(|s| s.to_string()).unwrap_or_default();
            if !value.contains(want.as_str().unwrap()) {
                fail(&format!("AX label {key}: {value} expected {want}"))
            }
        }
    }
    if let Some(key) = step["shortcut"].as_str() {
        KEY.with_borrow_mut(|k| *k = key.to_string())
    }
    if let Some(name) = step["menuReport"].as_str() {
        REPORT.with_borrow_mut(|r| *r = name.to_string())
    }
    if let Some(key) = step["copyFrom"].as_str() {
        let table = &app.layout.tables.get(key).unwrap().view;
        let ok: bool = send!(app.window,makeFirstResponder:&**table);
        if !ok || app.copy_selection().as_deref() != step["expected"].as_str() {
            fail(&format!("copy from {key} {:?}", app.copy_selection()))
        }
    }
    if let Some(key) = step["editing"].as_str() {
        let obj = app.layout.get(key).unwrap();
        let editor: Option<Obj> = send!(obj, currentEditor);
        if editor.is_none() {
            fail(&format!("focus did not reach {key}"))
        }
    }
    if let Some(key) = step["menu"].as_str() {
        let table = &app.layout.tables.get(key).unwrap().view;
        let menu: Obj = send!(table, menu);
        let delegate: Obj = send!(menu, delegate);
        set!(delegate,menuNeedsUpdate:&*menu);
        let n: isize = send!(menu, numberOfItems);
        let mut ids = vec![];
        for i in 0..n {
            let item: Obj = send!(menu,itemAtIndex:i);
            let sep: bool = send!(item, isSeparatorItem);
            if !sep {
                ids.push(identifier(&item))
            }
        }
        for key in ["includes", "excludes"] {
            for item in step[key].as_array().into_iter().flatten() {
                if ids.iter().any(|s| s == item.as_str().unwrap()) != (key == "includes") {
                    fail(&format!("menu {ids:?} failed {key} {item}"))
                }
            }
        }
    }
    if step["checkPinned"] == true {
        // Inspect actual drawRect: coverage before cacheDisplayInRect forces a full repaint.
        let t = &app.layout.tables["diff"];
        for row in 0..3isize {
            let cell: Option<Obj> = send!(t.view,viewAtColumn:0isize,row:row,makeIfNecessary:false);
            let Some(cell) = cell else { fail("missing visible diff row") };
            let painted = super::art::take_last_draw(&cell);
            if step["offsetX"].is_null() {
                let visible: Rect = send!(cell, visibleRect);
                let Some(dirty) = painted else { fail("diff row was not redrawn") };
                if dirty.origin.x > visible.origin.x
                    || dirty.origin.x + dirty.size.width < visible.origin.x + visible.size.width
                {
                    fail(&format!("diff row {row} redrew only {dirty:?} of {visible:?}"));
                }
            }
        }
    }
    if let Some(offset) = step["offsetX"].as_f64() {
        let t = &app.layout.tables["diff"];
        let before = t.origin();
        t.restore(pt(offset, 0.));
        if step["checkPinned"] == true {
            if t.origin().x == before.x {
                fail("diff did not scroll horizontally");
            }
            DRIVER.with_borrow_mut(|d| d.queue.push_front(json!({"checkPinned":true})));
        }
    }
    if let Some(fields) = step["enabled"].as_object() {
        for (key, value) in fields {
            let button = app.layout.get(key).unwrap_or_else(|| fail(&format!("button {key} missing")));
            let enabled: bool = send!(button, isEnabled);
            if Some(enabled) != value.as_bool() {
                fail(&format!("button {key} expected {value} but got {enabled}"))
            }
        }
    }
    if let Some(key) = step["press"].as_str() {
        let button = app.layout.get(key).unwrap_or_else(|| fail(&format!("button {key} missing")));
        let enabled: bool = send!(button, isEnabled);
        if !enabled {
            fail(&format!("button {key} disabled"))
        }
        set!(button,performClick:Option::<&AnyObject>::None);
    }
    if step["closeWindow"] == true {
        set!(app.window,performClose:Option::<&AnyObject>::None);
    }
    if let Some(title) = step["menuBar"].as_str() {
        let bar = app.menu_bar.as_ref().unwrap_or_else(|| fail("missing menu bar icon"));
        let menu: Obj = send!(bar.item, menu);
        let idx: isize = send!(menu,indexOfItemWithTitle:&*ns(title));
        if idx < 0 {
            fail(&format!("missing menu bar action {title}"));
        }
        let item: Obj = send!(menu,itemAtIndex:idx);
        let enabled: bool = send!(item, isEnabled);
        if !enabled {
            fail(&format!("disabled menu bar action {title}"));
        }
        set!(menu,performActionForItemAtIndex:idx);
    }
    if let Some(name) = step["captureMenuBar"].as_str() {
        let button: Obj = send!(app.menu_bar.as_ref().unwrap().item, button);
        shot(&button, name);
    }
    if let Some(key) = step["popup"].as_str() {
        let popup = app.layout.get(key).unwrap_or_else(|| fail(&format!("popup {key} missing")));
        let menu: Obj = send!(popup, menu);
        set!(menu, update);
        let title = step["choose"].as_str().unwrap();
        let idx: isize = send!(popup,indexOfItemWithTitle:&*ns(title));
        if idx < 0 {
            fail(&format!("{key} has no option {title}"))
        }
        let item: Obj = send!(menu,itemAtIndex:idx);
        let enabled: bool = send!(popup, isEnabled);
        let selectable: bool = send!(item, isEnabled);
        if !enabled || !selectable {
            fail(&format!("{key} option {title} disabled"))
        }
        set!(menu,performActionForItemAtIndex:idx);
    }
    if let Some(x) = step["headerDrag"].as_f64() {
        let header = app.layout.get("historyHeaders").unwrap();
        let pos: NSPoint = send!(header,convertPoint:pt(x,10.),toView:Option::<&AnyObject>::None);
        let number: isize = send!(app.window, windowNumber);
        let n = if step["double"].as_bool().unwrap_or(false) { 2isize } else { 1 };
        let delta = step["dx"].as_f64().unwrap_or(0.);
        for kind in [1usize, 6, 2] {
            let loc = pt(pos.x + if kind == 1 { 0. } else { delta }, pos.y);
            let event: Obj = unsafe {
                msg_send![class!(NSEvent),mouseEventWithType:kind,location:loc,modifierFlags:0usize,timestamp:0.0f64,windowNumber:number,context:Option::<&AnyObject>::None,eventNumber:1isize,clickCount:n,pressure:1.0f32]
            };
            match kind {
                1 => set!(header,mouseDown:&*event),
                6 => set!(header,mouseDragged:&*event),
                _ => set!(header,mouseUp:&*event),
            }
        }
    }
    if let Some(key) = step["split"].as_str() {
        let (_, split, _) = app.layout.splits.iter().find(|(id, _, _)| id == key).unwrap();
        set!(split,setPosition:step["at"].as_f64().unwrap(),ofDividerAtIndex:0isize);
    }
    if let Some(size) = step["resize"].as_array() {
        set!(app.window,setContentSize:super::native::size(size[0].as_f64().unwrap(),size[1].as_f64().unwrap()))
    }
    if let Some(cmd) = step.as_str().or(step["cmd"].as_str()) {
        app.handle(cmd)
    }
    if let Some(material) = step["checkBackdrop"].as_str() {
        check_backdrop(app, material);
    }
    if let Some(keys) = step["rounded"].as_array() {
        for key in keys.iter().filter_map(Value::as_str) {
            check_rounded_selection(&app.layout.tables[key].view, key);
        }
    }
    if let Some(name) = step["capture"].as_str() {
        let root: Obj = send!(app.window, contentView);
        shot(&root, name);
        inspect(app, name);
    } else if let Some(name) = step["inspect"].as_str() {
        inspect(app, name)
    }
    if let Some(file) = step["write"].as_str() {
        let root =
            step["writeTab"].as_u64().map_or_else(|| app.root(), |n| app.cfg.open[n as usize].clone());
        if !root.starts_with(std::env::var_os("GITAA_TEST_ROOT").map(PathBuf::from).unwrap())
            || file.contains('/')
            || file.starts_with('.')
        {
            fail("outside fixture")
        }
        // FSEvents ignores the application's own writes.
        use std::io::Write;
        use std::process::{Command, Stdio};
        let mut writer = Command::new("/usr/bin/tee")
            .arg(root.join(file))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        writer.stdin.take().unwrap().write_all(b"external change\n").unwrap();
        if !writer.wait().unwrap().success() {
            fail("write failed")
        }
    }
    if let Some(n) = step["wait"].as_u64() {
        DRIVER.with_borrow_mut(|d| {
            for _ in 0..n {
                d.queue.push_front(json!({}));
            }
        });
    }
    true
}

thread_local! {
    static CHECKS:RefCell<HashMap<String,bool>>=RefCell::default();
    static KEY:RefCell<String>=RefCell::default();
    static REPORT:RefCell<String>=RefCell::default();
}
pub fn validate_menu() {
    let checks = CHECKS.with_borrow_mut(std::mem::take);
    let key = KEY.with_borrow_mut(std::mem::take);
    let report = REPORT.with_borrow_mut(std::mem::take);
    if checks.is_empty() && key.is_empty() && report.is_empty() {
        return;
    }
    let mut items = vec![];
    let application: Obj = unsafe { objc2::msg_send![objc2::class!(NSApplication), sharedApplication] };
    let main: Obj = send!(application, mainMenu);
    let n: isize = send!(main, numberOfItems);
    let mut actual = HashMap::new();
    for i in 0..n {
        let group: Obj = send!(main,itemAtIndex:i);
        let submenu: Option<Obj> = send!(group, submenu);
        if let Some(sub) = submenu {
            set!(sub, update);
            let title: Str = send!(group, title);
            let count: isize = send!(sub, numberOfItems);
            for j in 0..count {
                let item: Obj = send!(sub,itemAtIndex:j);
                let enabled: bool = send!(item, isEnabled);
                let name: Str = send!(item, title);
                let shortcut: Str = send!(item, keyEquivalent);
                let modifiers: usize = send!(item, keyEquivalentModifierMask);
                if !name.is_empty() {
                    let mut label = String::new();
                    if !shortcut.is_empty() {
                        if modifiers & (1 << 17) != 0
                            || shortcut.to_string().chars().any(|c| c.is_ascii_uppercase())
                        {
                            label.push('⇧')
                        }
                        if modifiers & (1 << 19) != 0 {
                            label.push('⌥')
                        }
                        if modifiers & (1 << 18) != 0 {
                            label.push('⌃')
                        }
                        if modifiers & (1 << 20) != 0 {
                            label.push('⌘')
                        }
                        label.push_str(&shortcut.to_string().replace('\r', "↩").to_uppercase());
                    }
                    items.push(json!({"menu":title.to_string(),"name":name.to_string(),"action":identifier(&item),"shortcut":label,"enabled":enabled}));
                }
                actual.insert(identifier(&item), enabled);
            }
        }
    }
    if !report.is_empty() {
        std::fs::write(
            destination(&format!("{report}.json")),
            serde_json::to_vec_pretty(&items).unwrap(),
        )
        .unwrap();
    }
    if !key.is_empty() {
        let number: isize = super::APP.with_borrow(|a| send!(a.as_ref().unwrap().window, windowNumber));
        let (key, expected) = key.split_once(':').unwrap_or((&key, ""));
        let code = match key.to_ascii_lowercase().as_str() {
            "k" => 40u16,
            "s" => 1,
            "1" => 18,
            "2" => 19,
            "3" => 20,
            "f" => 3,
            "p" => 35,
            "m" => 46,
            "o" => 31,
            "l" => 37,
            "c" => 8,
            "escape" => 53,
            _ => fail("unknown test shortcut"),
        };
        let (key, flags) = if code == 53 {
            ("\u{1b}", 0usize)
        } else {
            (
                key,
                (1usize << 20) | if key.as_bytes()[0].is_ascii_uppercase() { 1usize << 17 } else { 0 },
            )
        };
        let event: Obj = unsafe {
            msg_send![class!(NSEvent),keyEventWithType:10usize,location:pt(0.,0.),modifierFlags:flags,timestamp:0.0f64,windowNumber:number,context:Option::<&AnyObject>::None,characters:&*ns(key),charactersIgnoringModifiers:&*ns(key),isARepeat:false,keyCode:code]
        };
        let accepted: bool = if code == 53 {
            super::APP.with_borrow(|a| send!(a.as_ref().unwrap().window,performKeyEquivalent:&*event))
        } else {
            send!(main,performKeyEquivalent:&*event)
        };
        if !accepted {
            fail(&format!("shortcut {key} disabled"))
        }
        if !expected.is_empty() {
            let cmd = super::EVENTS.with_borrow_mut(|e| e.pop_back()).unwrap_or_default();
            if cmd != expected {
                fail(&format!("key {key} expected {expected}, got {cmd}"))
            }
        }
    }
    for (key, val) in &checks {
        if actual.get(key) != Some(val) {
            fail(&format!("menu {key} expected {val} got {:?}", actual.get(key)))
        }
    }
}

use objc2::{DefinedClass, MainThreadOnly, class, define_class, msg_send, rc::Retained};
use objc2_foundation::NSObject;
define_class!(
    #[unsafe(super=NSObject)]
    #[thread_kind=MainThreadOnly]
    #[ivars=(Obj,Obj)]
    struct TestDragInfo;
    impl TestDragInfo{
        #[unsafe(method_id(draggingSource))]
        fn source(&self)->Obj{self.ivars().0.clone()}
        #[unsafe(method_id(draggingPasteboard))]
        fn board(&self)->Obj{self.ivars().1.clone()}
    }
);
fn drag(app: &App, from: &str, to: &str, ids: &[Value]) {
    let src = &app.layout.tables[from];
    let target = &app.layout.tables[to].view;
    let source: Obj = send!(src.view, dataSource);
    let accept: Obj = send!(target, dataSource);
    let array: Obj = unsafe { msg_send![class!(NSMutableArray), new] };
    for id in ids.iter().filter_map(|v| v.as_i64()) {
        let item: Obj = if src.outline {
            let node: Obj = send!(src.view,itemAtRow:id as isize);
            send!(source,outlineView:&*src.view,pasteboardWriterForItem:&*node)
        } else {
            send!(source,tableView:&*src.view,pasteboardWriterForRow:id as isize)
        };
        set!(array,addObject:&*item)
    }
    let board: Obj = unsafe { msg_send![class!(NSPasteboard), pasteboardWithUniqueName] };
    let ok: bool = send!(board,writeObjects:&*array);
    if !ok {
        fail("pasteboard write")
    }
    let info: Retained<TestDragInfo> = unsafe {
        let o = TestDragInfo::alloc(mtm()).set_ivars((src.view.clone(), board.clone()));
        msg_send![super(o), init]
    };
    let (accepted, done): (usize, bool) = if src.outline {
        (
            send!(accept,outlineView:&**target,validateDrop:&*info,proposedItem:Option::<&AnyObject>::None,proposedChildIndex:-1isize),
            send!(accept,outlineView:&**target,acceptDrop:&*info,item:Option::<&AnyObject>::None,childIndex:-1isize),
        )
    } else {
        (
            send!(accept,tableView:&**target,validateDrop:&*info,proposedRow:0isize,proposedDropOperation:0usize),
            send!(accept,tableView:&**target,acceptDrop:&*info,row:0isize,dropOperation:0usize),
        )
    };
    set!(board, releaseGlobally);
    if accepted != 16 || !done {
        fail("AppKit rejected drag")
    }
}
