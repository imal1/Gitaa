//! Per-scenario, explicitly addressed Keychain. Test builds never use a null
//! reference (the user's login Keychain), even on the background API thread.
use std::{
    ffi::{CString, c_void},
    io::{Read, Write},
    net::TcpStream,
    ptr,
    sync::atomic::{AtomicPtr, Ordering},
    time::Duration,
};

type Ref = *mut c_void;
static STORE: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecKeychainCreate(
        path: *const i8,
        size: u32,
        key: *const u8,
        prompt: bool,
        access: Ref,
        store: *mut Ref,
    ) -> i32;
    fn SecKeychainOpen(path: *const i8, store: *mut Ref) -> i32;
    fn SecKeychainDelete(store: Ref) -> i32;
    fn SecKeychainSetUserInteractionAllowed(allowed: bool) -> i32;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(value: Ref);
}

fn filename() -> CString {
    let root = std::env::var_os("GITAA_TEST_ROOT").unwrap();
    let path = std::path::Path::new(&root).join("scenario-auth.keychain");
    CString::new(path.as_os_str().as_encoded_bytes()).unwrap()
}

pub fn keychain() -> Ref {
    let mut handle = STORE.load(Ordering::Acquire);
    if handle.is_null() && super::enabled() && std::env::var_os("GITAA_ASKPASS").is_some() {
        // Git launches this same test executable in a fresh process per prompt.
        // The test app already created the store. Only that app may delete it.
        unsafe {
            assert_eq!(SecKeychainSetUserInteractionAllowed(false), 0);
            assert_eq!(SecKeychainOpen(filename().as_ptr(), &mut handle), 0);
        }
    }
    assert!(!handle.is_null(), "Credential test requires a private Keychain");
    handle
}

pub fn create() {
    let path = filename();
    let key = b"Gitaa-test-data-only";
    let mut handle = ptr::null_mut();
    assert!(STORE.load(Ordering::Acquire).is_null());
    // The path is inside a fresh TemporaryDirectory and the keychain is
    // passed explicitly to every query. No default/search-list changes.
    unsafe {
        assert_eq!(SecKeychainSetUserInteractionAllowed(false), 0);
        assert_eq!(
            SecKeychainCreate(
                path.as_ptr(),
                key.len() as u32,
                key.as_ptr(),
                false,
                ptr::null_mut(),
                &mut handle
            ),
            0
        );
    }
    assert!(!handle.is_null());
    STORE.store(handle, Ordering::Release);
}

pub fn close() {
    let handle = STORE.swap(ptr::null_mut(), Ordering::AcqRel);
    if !handle.is_null() {
        // All requests have completed before the scenario exits.
        let status = unsafe { SecKeychainDelete(handle) };
        unsafe { CFRelease(handle) }
        assert_eq!(status, 0);
    }
}

/// Replace only the browser handoff. The app must still validate the redirect,
/// make the HTTPS requests with curl and use the real macOS Security framework.
pub fn intercept_link(address: &str) -> bool {
    if !super::enabled() {
        return false;
    }
    let url = url::Url::parse(address).unwrap();
    let mut record = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(super::destination("links.jsonl"))
        .unwrap();
    writeln!(record, "{}", serde_json::to_string(address).unwrap()).unwrap();
    if url.path() == "/git/oauth/authorize" {
        assert_eq!(url.host_str(), Some("127.0.0.1"));
        let params = url.query_pairs().collect::<std::collections::BTreeMap<_, _>>();
        assert_eq!(params["redirect_uri"], super::super::oauth::CALLBACK);
        assert_eq!(params["code_challenge_method"], "S256");
        assert_eq!(params["client_id"], "local-client");
        let state = &params["state"];
        assert!(state.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')));
        let mut stream = TcpStream::connect("127.0.0.1:48763").unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        write!(
            stream,
            "GET /gitaa/oauth?state={state}&code=local%2Bcode HTTP/1.1\r\nHost: 127.0.0.1:48763\r\n\r\n"
        )
        .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 200"));
    }
    true
}
