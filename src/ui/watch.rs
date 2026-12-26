//! FSEvents' callback only flips an atomic flag. AppKit drains it in the main run loop.
use super::native::*;
use objc2::{class, msg_send, rc::Retained};
use std::{
    ffi::c_void,
    os::raw::c_long,
    path::Path,
    ptr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

type Ptr = *mut c_void;
#[repr(C)]
struct Context {
    version: c_long,
    info: Ptr,
    retain: Option<unsafe extern "C" fn(Ptr) -> Ptr>,
    release: Option<unsafe extern "C" fn(Ptr)>,
    description: Option<unsafe extern "C" fn(Ptr) -> Ptr>,
}
type Callback = unsafe extern "C" fn(Ptr, Ptr, usize, Ptr, *const u32, *const u64);
#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn FSEventStreamCreate(
        allocator: Ptr,
        callback: Callback,
        context: *mut Context,
        paths: Ptr,
        since: u64,
        latency: f64,
        flags: u32,
    ) -> Ptr;
    fn FSEventStreamSetDispatchQueue(stream: Ptr, queue: Ptr);
    fn FSEventStreamStart(stream: Ptr) -> u8;
    fn FSEventStreamStop(stream: Ptr);
    fn FSEventStreamInvalidate(stream: Ptr);
    fn FSEventStreamRelease(stream: Ptr);
    fn dispatch_get_global_queue(identifier: c_long, flags: usize) -> Ptr;
}
unsafe extern "C" fn retain(ptr: Ptr) -> Ptr {
    unsafe { Arc::increment_strong_count(ptr.cast::<AtomicBool>()) };
    ptr
}
unsafe extern "C" fn release(ptr: Ptr) {
    unsafe { Arc::decrement_strong_count(ptr.cast::<AtomicBool>()) }
}
unsafe extern "C" fn changed(
    _: Ptr,
    ctx: Ptr,
    count: usize,
    paths: Ptr,
    flags: *const u32,
    _: *const u64,
) {
    // Without UseCFTypes the event paths are an array of count C strings.
    // Index snapshots and read-only Hg commands can update incidental caches.
    let relevant = paths.is_null()
        || flags.is_null()
        || (0..count).any(|i| unsafe {
            if *flags.add(i) & 0x0f != 0 {
                return true;
            }
            let ptr = *paths.cast::<*const std::ffi::c_char>().add(i);
            if ptr.is_null() {
                return true;
            }
            let file = std::ffi::CStr::from_ptr(ptr).to_string_lossy();
            !["/.hg/cache/", "/.hg/wcache/", "/.git/objects/", "/.git/logs/"]
                .iter()
                .any(|s| file.contains(s))
                && !file.ends_with("/.hg/wlock")
                && !file.ends_with("/.hg/store/lock")
                && !file.ends_with("/.git/index.lock")
        });
    // FSEvents retains the context through the callback, including during invalidation.
    if relevant {
        unsafe { &*ctx.cast::<AtomicBool>() }.store(true, Ordering::Release);
    }
}
pub struct Watch {
    stream: Ptr,
    flag: Arc<AtomicBool>,
}
impl Watch {
    pub fn start(root: &Path) -> Option<Self> {
        let list: Obj = unsafe { msg_send![class!(NSMutableArray), array] };
        set!(list,addObject:&*ns(&root.to_string_lossy()));
        let dotgit = root.join(".git");
        if dotgit.is_file()
            && let Ok(s) = std::fs::read_to_string(&dotgit)
            && let Some(relative) = s.strip_prefix("gitdir: ")
        {
            let gitdir = root.join(relative.trim());
            set!(list,addObject:&*ns(&gitdir.to_string_lossy()));
            if let Ok(path) = std::fs::read_to_string(gitdir.join("commondir"))
                && let Ok(common) = gitdir.join(path.trim()).canonicalize()
            {
                set!(list,addObject:&*ns(&common.to_string_lossy()));
            }
        }
        let flag = Arc::new(AtomicBool::new(false));
        let mut ctx = Context {
            version: 0,
            info: Arc::as_ptr(&flag) as Ptr,
            retain: Some(retain),
            release: Some(release),
            description: None,
        };
        unsafe {
            let stream = FSEventStreamCreate(
                ptr::null_mut(),
                changed,
                &mut ctx,
                Retained::as_ptr(&list) as Ptr,
                u64::MAX,
                0.28,
                0x4 | 0x8 | 0x10,
            );
            if stream.is_null() {
                return None;
            }
            FSEventStreamSetDispatchQueue(stream, dispatch_get_global_queue(0, 0));
            if FSEventStreamStart(stream) == 0 {
                FSEventStreamInvalidate(stream);
                FSEventStreamRelease(stream);
                return None;
            }
            Some(Self { stream, flag })
        }
    }
    pub fn take(&self) -> bool {
        self.flag.swap(false, Ordering::AcqRel)
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            FSEventStreamStop(self.stream);
            FSEventStreamInvalidate(self.stream);
            FSEventStreamRelease(self.stream);
        }
    }
}
