#[macro_use]
mod native;
mod ai;
mod app;
mod art;
mod chrome;
mod commands;
mod history_header;
mod layout;
mod menu;
mod menu_bar;
mod portrait;
mod preview;
mod table;
mod tasks;
mod workspace;
use app::App;
use native::*;
use objc2::{
    MainThreadOnly, class, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject},
};
use objc2_app_kit::{NSApplication, NSApplicationDelegate};
use objc2_foundation::{NSNotification, NSObject, NSObjectProtocol};
use std::{cell::RefCell, collections::VecDeque};

thread_local! {
    static APP:RefCell<Option<App>>=const{RefCell::new(None)};
    static EVENTS:RefCell<VecDeque<String>>=const{RefCell::new(VecDeque::new())};
    static TARGET:Retained<GitaaController>=unsafe{
        let o=GitaaController::alloc(mtm()).set_ivars(());
        msg_send![super(o),init]
    };
}
fn target() -> Retained<GitaaController> {
    TARGET.with(Clone::clone)
}
fn emit(s: impl Into<String>) {
    EVENTS.with_borrow_mut(|v| v.push_back(s.into()))
}
fn pulse() {
    APP.with(|app| {
        let Ok(mut borrow) = app.try_borrow_mut() else { return };
        if let Some(app) = borrow.as_mut() {
            if app.composing() {
                return;
            }
            for _ in 0..64 {
                let Some(key) = EVENTS.with_borrow_mut(|q| q.pop_front()) else { break };
                if !key.is_empty() {
                    app.handle(&key);
                }
            }
            app.tick()
        }
    })
}
define_class!(
    // SAFETY: AppKit sends all delegate messages on the main thread. Events
    // are queued to avoid borrowing App twice during layout and modal sessions.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = ()]
    struct GitaaController;
    unsafe impl NSObjectProtocol for GitaaController {}
    unsafe impl NSApplicationDelegate for GitaaController {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn started(&self,_note:&NSNotification){
            APP.with_borrow_mut(|a|*a=Some(App::new()));
            unsafe{
                let _:Obj=msg_send![class!(NSTimer),scheduledTimerWithTimeInterval:0.033f64, target:self, selector:objc2::sel!(pulse:), userInfo:Option::<&AnyObject>::None, repeats:true];
            }
            unsafe{
                let app:Obj=msg_send![class!(NSApplication),sharedApplication];
                let _:()=msg_send![&*app,setServicesProvider:self];
            }
            if std::env::var_os("GITAA_CAPTURE").is_none(){
                #[allow(deprecated)]
                NSApplication::sharedApplication(mtm()).activateIgnoringOtherApps(true);
            }
        }
        #[unsafe(method(applicationWillTerminate:))]
        fn will_end(&self,_note:&NSNotification){
            APP.with(|a|if let Ok(mut a)=a.try_borrow_mut() && let Some(app)=a.as_mut(){app.close()});
        }
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn reopen(&self,_app:&NSApplication,visible:bool)->bool{
            if !visible { emit("showWindow"); }
            visible
        }
    }
    impl GitaaController {
        #[unsafe(method(openInGitaa:userData:error:))]
        fn open_service(&self,board:&AnyObject,_user_data:Option<&NSString>,error:*mut *mut NSString){
            if !art::open_files(board)&&!error.is_null(){
                // NSService errors are returned autoreleased in the caller's pool.
                unsafe{*error=Retained::autorelease_ptr(ns("请选择本地仓库或仓库内的文件。"));}
            }
        }
        #[unsafe(method(application:openFile:))]
        fn open_file(&self,_app:&AnyObject,file:&NSString)->bool{
            emit(format!("open_path:{file}"));true
        }
        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self,_app:&AnyObject,urls:&AnyObject){
            let count:usize=unsafe{msg_send![urls,count]};
            for idx in 0..count{
                let u:Obj=unsafe{msg_send![urls,objectAtIndex:idx]};
                let f:bool=send!(u,isFileURL);
                if f{let p:Str=send!(u,path);emit(format!("open_path:{p}"))}
                else{let url:Str=send!(u,absoluteString);emit(format!("url:{url}"))}
            }
        }
        #[unsafe(method(splitView:constrainMinCoordinate:ofSubviewAt:))]
        fn divider_min(&self,s:&AnyObject,proposed:f64,_index:isize)->f64{proposed.max(layout::split_limits(s).0)}
        #[unsafe(method(splitView:constrainMaxCoordinate:ofSubviewAt:))]
        fn divider_max(&self,s:&AnyObject,proposed:f64,_index:isize)->f64{proposed.min(layout::split_limits(s).1)}
        #[unsafe(method(splitView:constrainSplitPosition:ofSubviewAt:))]
        fn divider_pos(&self,s:&AnyObject,proposed:f64,_index:isize)->f64{let (min,max)=layout::split_limits(s);proposed.clamp(min,max)}
        #[unsafe(method(windowDidEndLiveResize:))]
        fn resized(&self,_note:&NSNotification){emit("relayout")}
        #[unsafe(method(windowWillClose:))]
        fn on_close(&self,_note:&NSNotification){
            emit("windowClosed");
        }
        #[unsafe(method(textView:clickedOnLink:atIndex:))]
        fn follow_parent(&self,_text:&AnyObject,link:&AnyObject,_idx:usize)->bool{
            let is_url:bool=send!(link,isKindOfClass:class!(NSURL));
            if is_url{
                let address:Str=send!(link,absoluteString);
                if let Some(id)=address.to_string().strip_prefix("gitaa-commit://").filter(|id|gitaa::vcs::repo::valid_oid(id)){
                    emit(format!("jumpTo:{id}"));
                }
            }
            true
        }
        #[unsafe(method(validateMenuItem:))]
        fn validate(&self,sender:&AnyObject)->bool{
            let cmd=identifier(sender);
            APP.with(|a|a.try_borrow().ok().and_then(|v|v.as_ref().map(|app|app.enabled(&cmd))).unwrap_or(false))
        }
        #[unsafe(method(copy:))]
        fn copy(&self,_sender:&AnyObject){
            APP.with(|a|{
                if let Ok(a)=a.try_borrow()&&let Some(text)=a.as_ref().and_then(App::copy_selection){clip(&text)}
            })
        }
        #[unsafe(method(fire:))]
        fn fire(&self,sender:&AnyObject){let cmd=identifier(sender);if !cmd.is_empty()&&!dialog::respond(&cmd){emit(cmd)}}
        #[unsafe(method(mouseFire:))]
        fn mouse(&self,sender:&AnyObject){
            let window:Option<Obj>=unsafe{msg_send![sender,window]};
            if let Some(window)=window{
                let p:NSPoint=send!(window,mouseLocationOutsideOfEventStream);
                let local:NSPoint=unsafe{msg_send![sender,convertPoint:p,fromView:Option::<&AnyObject>::None]};
                let visible:Rect=unsafe{msg_send![sender,visibleRect]};
                let id=identifier(sender);
                if id=="diff"{
                    let row:isize=send!(sender,clickedRow);
                    if row<0{return}
                    let area:Rect=send!(sender,rectOfRow:row);
                    let button=files::hunk_button(visible.origin.x+visible.size.width,area.size.height);
                    let y=local.y-area.origin.y-button.origin.y;
                    if (0.0..=button.size.width).contains(&(local.x-button.origin.x))&&(0.0..=button.size.height).contains(&y){
                        emit(format!("mouse.diff:{row}"))
                    }
                }else if local.x>=visible.size.width-23.&&local.x<=visible.size.width{emit(format!("mouse.{id}"))}
            }
        }
        #[unsafe(method(doubleFire:))]
        fn double_fire(&self,sender:&AnyObject){let id=identifier(sender);if !id.starts_with("dialog."){emit(format!("double.{id}"))}}
        #[unsafe(method(modalPulse:))]
        fn modal_pulse(&self,_sender:&AnyObject){dialog::respond("dialog.tick");#[cfg(test)] testing::modal_pulse();}
        #[unsafe(method(pulse:))]
        fn timer(&self,_sender:&AnyObject){pulse();#[cfg(test)] testing::validate_menu()}
    }
);
mod branches;
mod merge;
pub fn run() {
    let mut args = std::env::args_os().skip(1);
    if let (Some(mode), Some(file)) = (args.next(), args.next())
        && (mode == "--edit-message" || mode == "--edit-rebase")
    {
        let result = objc2::rc::autoreleasepool(|_| {
            branches::edit_git_file(std::path::Path::new(&file), mode == "--edit-rebase")
        });
        if let Err(e) = result {
            eprintln!("{e}");
            std::process::exit(1)
        }
        return;
    }
    if std::env::var_os("GITAA_ASKPASS").is_some()
        && let Some(prompt) = std::env::args().nth(1)
    {
        let result = if prompt == "--credential" {
            credentials::helper(&std::env::args().nth(2).unwrap_or_default())
        } else {
            credentials::askpass(&prompt)
        };
        if result.is_err() {
            std::process::exit(1)
        }
        return;
    }
    objc2::rc::autoreleasepool(|_| {
        let app = NSApplication::sharedApplication(mtm());
        app.setDelegate(Some(ProtocolObject::from_ref(&*target())));
        app.run();
    });
}
mod advanced;
mod browser;
mod credentials;
mod dialog;
mod file_actions;
mod files;
pub(crate) mod hosting;
mod network;
pub(crate) mod oauth;
mod operations;
mod preferences;
mod services;
mod sourcetree;
#[cfg(test)]
#[path = "../../tests/appkit/driver.rs"]
mod testing;
mod update;
mod watch;
