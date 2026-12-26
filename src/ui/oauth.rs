//! Browser-based authorization using the user's registered OAuth client.
//! Secrets, codes and PKCE verifiers are sent to curl via stdin, never argv.
use super::{
    credentials,
    hosting::{base, quoted},
};
use gitaa::{
    Result,
    config::Account,
    runner::{Job, Runner},
};
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    os::unix::{fs::OpenOptionsExt, io::AsRawFd},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use url::{Url, form_urlencoded};
pub const CALLBACK: &str = "http://127.0.0.1:48763/gitaa/oauth";
const SOCKET: &str = "127.0.0.1:48763";
#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecRandomCopyBytes(random: *const std::ffi::c_void, count: usize, data: *mut u8) -> i32;
}
unsafe extern "C" {
    fn CC_SHA256(bytes: *const u8, n: u32, digest: *mut u8) -> *mut u8;
}
fn base64url(data: &[u8]) -> String {
    use objc2::{class, msg_send};
    let bytes: super::native::Obj = unsafe {
        msg_send![class!(NSData),dataWithBytes:data.as_ptr().cast::<std::ffi::c_void>(),length:data.len()]
    };
    let result: super::native::Str = send!(bytes,base64EncodedStringWithOptions:0usize);
    result.to_string().trim_end_matches('=').replace('+', "-").replace('/', "_")
}
fn nonce() -> Result<String> {
    let mut bytes = [0u8; 32];
    if unsafe { SecRandomCopyBytes(std::ptr::null(), bytes.len(), bytes.as_mut_ptr()) } != 0 {
        return Err("系统随机源暂不可用".into());
    }
    Ok(base64url(&bytes))
}
pub(super) fn challenge(verifier: &str) -> String {
    base64url(&sha256(verifier))
}
pub(super) fn sha256(verifier: &str) -> [u8; 32] {
    let mut hash = [0; 32];
    // CommonCrypto writes exactly 32 bytes for SHA-256.
    unsafe {
        CC_SHA256(verifier.as_ptr(), verifier.len() as u32, hash.as_mut_ptr());
    }
    hash
}
pub fn scopes(provider: &str) -> &'static str {
    match provider {
        "GitHub" | "GitHub Enterprise" => "repo read:org",
        "GitLab" => "api",
        "Azure DevOps" => "499b84ac-1321-427f-aa17-267ca6975798/.default offline_access",
        "Bitbucket Server" => "REPO_WRITE",
        _ => "",
    }
}
pub fn endpoints(a: &Account) -> Result<(String, String)> {
    base(a)?;
    let host = &a.server;
    Ok(match a.provider.as_str() {
        "GitHub" | "GitHub Enterprise" => {
            (format!("{host}/login/oauth/authorize"), format!("{host}/login/oauth/access_token"))
        }
        "GitLab" => (format!("{host}/oauth/authorize"), format!("{host}/oauth/token")),
        "Bitbucket Cloud" => {
            (format!("{host}/site/oauth2/authorize"), format!("{host}/site/oauth2/access_token"))
        }
        "Bitbucket Server" => {
            (format!("{host}/rest/oauth2/latest/authorize"), format!("{host}/rest/oauth2/latest/token"))
        }
        "Azure DevOps" if Url::parse(host).is_ok_and(|u| u.host_str() == Some("dev.azure.com")) => {
            let service = "https://login.microsoftonline.com/organizations/oauth2/v2.0";
            (format!("{service}/authorize"), format!("{service}/token"))
        }
        _ => return Err("此服务地址请使用个人访问令牌，或选择支持 OAuth 的云端地址。".into()),
    })
}
pub fn authorize_url(a: &Account, state: &str, verifier: &str) -> Result<Url> {
    let (auth, _) = endpoints(a)?;
    let mut url = Url::parse(&auth).map_err(|e| e.to_string())?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("client_id", &a.oauth_client)
            .append_pair("response_type", "code")
            .append_pair("state", state)
            .append_pair("redirect_uri", CALLBACK);
        if !a.oauth_scope.is_empty() {
            q.append_pair("scope", &a.oauth_scope);
        }
        if a.provider != "Bitbucket Cloud" {
            q.append_pair("code_challenge_method", "S256")
                .append_pair("code_challenge", &challenge(verifier));
        }
    }
    Ok(url)
}

pub struct Pending {
    listener: TcpListener,
    state: String,
    verifier: String,
    client_secret: String,
    pub url: Url,
}
pub struct Binding {
    pub account: Account,
    pub previous: Option<String>,
    pub assign: Option<std::path::PathBuf>,
    pub secret: String,
}
impl Pending {
    pub fn begin(a: &Account, client_secret: String) -> Result<Self> {
        if a.oauth_client.is_empty() {
            return Err("请输入注册应用的客户端 ID".into());
        }
        if client_secret.is_empty()
            && matches!(a.provider.as_str(), "GitHub" | "GitHub Enterprise" | "Bitbucket Cloud")
        {
            return Err("该平台的授权码流程需要客户端密钥。".into());
        }
        let listener =
            TcpListener::bind(SOCKET).map_err(|e| format!("无法监听授权回调 {SOCKET}，{e}"))?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let state = nonce()?;
        let verifier = nonce()?;
        let url = authorize_url(a, &state, &verifier)?;
        Ok(Self { listener, state, verifier, client_secret, url })
    }
    pub fn exchange(self, r: &Runner, a: &Account) -> Result<String> {
        let code = wait_callback(&self.listener, &self.state, r)?;
        let token = request(r, a, &self.client_secret, Grant::Authorization(&code, &self.verifier))?;
        token.pack()
    }
}
fn query_code(target: &str, state: &str) -> Option<Result<String>> {
    let (path, params) = target.split_once('?')?;
    if path != "/gitaa/oauth" {
        return None;
    }
    let data = form_urlencoded::parse(params.as_bytes()).collect::<Vec<_>>();
    let mut states = data.iter().filter(|(k, _)| k == "state");
    if states.next()?.1 != state || states.next().is_some() {
        return None;
    }
    if data.iter().any(|(k, _)| k == "error") {
        return Some(Err("浏览器未授予访问权限。".into()));
    }
    let mut codes = data.iter().filter(|(k, _)| k == "code");
    let code = &codes.next()?.1;
    if code.is_empty() || codes.next().is_some() {
        return None;
    }
    Some(Ok(code.to_string()))
}
fn connection(mut stream: TcpStream, state: &str) -> Option<Result<String>> {
    // Darwin may inherit O_NONBLOCK from the listener. Read a split request
    // with a bounded wait even when the browser connects before sending headers.
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_millis(700))).ok()?;
    stream.set_write_timeout(Some(Duration::from_millis(700))).ok()?;
    let mut line = String::new();
    let mut buf = BufReader::new((&stream).take(16384));
    buf.read_line(&mut line).ok()?;
    let mut req = line.split_ascii_whitespace();
    if req.next()? != "GET" {
        return None;
    }
    let result = query_code(req.next()?, state);
    let mut host = false;
    loop {
        let mut header = String::new();
        if buf.read_line(&mut header).ok()? == 0 {
            return None;
        }
        if header.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.eq_ignore_ascii_case("host")
        {
            if host || value.trim() != SOCKET {
                return None;
            }
            host = true;
        }
    }
    if !host {
        return None;
    }
    let (code, body) = match &result {
        Some(Ok(_)) => ("200 OK", "授权响应已送达 Gitaa，可以关闭此页面并返回应用。"),
        Some(Err(_)) => ("403 Forbidden", "未获得访问权限，可以关闭此页面。"),
        None => ("400 Bad Request", "无效的授权回调。"),
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {code}\r\nCache-Control: no-store\r\nConnection: close\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    result
}
fn wait_callback(listener: &TcpListener, state: &str, r: &Runner) -> Result<String> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(240) {
        if r.cancel.stopped() {
            return Err("已取消".into());
        }
        match listener.accept() {
            Ok((stream, addr)) if addr.ip().is_loopback() => {
                if let Some(code) = connection(stream, state) {
                    return code;
                }
            }
            Ok(_) => continue,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(75))
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("等待浏览器授权超时，请重新开始。".into())
}

enum Grant<'a> {
    Authorization(&'a str, &'a str),
    Refresh(&'a str),
}
#[derive(Serialize, Deserialize)]
struct Token {
    access: String,
    refresh: String,
    expires_at: u64,
    client_secret: String,
}
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}
impl Token {
    fn pack(&self) -> Result<String> {
        serde_json::to_string(self).map_err(|e| e.to_string())
    }
    fn parse(raw: &[u8], secret: &str, previous: &str) -> Result<Self> {
        let value: serde_json::Value =
            serde_json::from_slice(raw).map_err(|_| "授权服务没有返回有效的 JSON。")?;
        let field = |name: &str| {
            value[name].as_str().filter(|s| !s.is_empty() && !s.contains(['\n', '\r', '\0']))
        };
        let access =
            field("access_token").ok_or("未获得访问令牌，请检查客户端、回调 URL 和权限后重试。")?;
        let refresh = field("refresh_token").unwrap_or(previous);
        let lifetime =
            value["expires_in"].as_u64().or_else(|| field("expires_in").and_then(|s| s.parse().ok()));
        Ok(Self {
            access: access.to_owned(),
            refresh: refresh.into(),
            expires_at: lifetime.map_or(0, |n| now().saturating_add(n)),
            client_secret: secret.into(),
        })
    }
}
fn token_request(a: &Account, secret: &str, grant: Grant<'_>) -> Result<Job> {
    let (_, endpoint) = endpoints(a)?;
    let mut body = form_urlencoded::Serializer::new(String::new());
    let mut config = String::from("header = \"Content-Type: application/x-www-form-urlencoded\"\n");
    if a.provider == "Bitbucket Cloud" {
        config.push_str(&format!("user = \"{}:{}\"\n", quoted(&a.oauth_client)?, quoted(secret)?));
    } else {
        body.append_pair("client_id", &a.oauth_client);
        if !secret.is_empty() {
            body.append_pair("client_secret", secret);
        }
    }
    match grant {
        Grant::Authorization(code, verifier) => {
            body.append_pair("grant_type", "authorization_code")
                .append_pair("code", code)
                .append_pair("redirect_uri", CALLBACK);
            if a.provider != "Bitbucket Cloud" {
                body.append_pair("code_verifier", verifier);
            }
        }
        Grant::Refresh(refresh) => {
            body.append_pair("grant_type", "refresh_token").append_pair("refresh_token", refresh);
        }
    }
    if a.provider == "Azure DevOps" {
        body.append_pair("scope", &a.oauth_scope);
    }
    config.push_str(&format!("data-raw = \"{}\"\n", quoted(&body.finish())?));
    Ok(Job::new(
        "/usr/bin/curl",
        [
            "-q",
            "--silent",
            "--show-error",
            "--fail",
            "--max-time",
            "40",
            "--connect-timeout",
            "10",
            "--proto",
            "=https",
            "-H",
            "Accept: application/json",
            "--config",
            "-",
            "--",
            &endpoint,
        ],
    )
    .input(config.into_bytes())
    .with_limit(1024 * 1024))
}
fn request(r: &Runner, a: &Account, secret: &str, grant: Grant<'_>) -> Result<Token> {
    let previous = if let Grant::Refresh(previous) = &grant { *previous } else { "" };
    let raw = r.bytes(token_request(a, secret, grant)?).map_err(|_| {
        if r.cancel.stopped() {
            "已取消"
        } else {
            "令牌交换失败，请检查授权配置、网络和访问范围。"
        }
    })?;
    Token::parse(&raw, secret, previous)
}
/// Serialize rotating refresh tokens across the UI and Git credential helper
/// processes. No token or account data is ever written to this lock file.
pub fn access(r: &Runner, a: &Account) -> Result<String> {
    if a.oauth_client.is_empty() {
        return credentials::token(a);
    }
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(gitaa::config::data_dir().join("oauth.lock"))
        .map_err(|e| e.to_string())?;
    let start = Instant::now();
    while unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        if r.cancel.stopped() {
            return Err("已取消".into());
        }
        if std::io::Error::last_os_error().kind() != std::io::ErrorKind::WouldBlock
            || start.elapsed() > Duration::from_secs(50)
        {
            return Err("授权更新繁忙，请稍后重试。".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let old: Token =
        serde_json::from_str(&credentials::token(a)?).map_err(|_| "请重新执行浏览器授权。")?;
    if old.expires_at == 0 || old.expires_at > now() + 90 {
        return Ok(old.access);
    }
    if old.refresh.is_empty() {
        return Err("授权已过期，请重新执行浏览器授权。".into());
    }
    let next = request(r, a, &old.client_secret, Grant::Refresh(&old.refresh))?;
    credentials::update(a, Some(&next.pack()?))?;
    Ok(next.access)
}

#[cfg(test)]
#[path = "../../tests/unit/oauth.rs"]
mod checks;
