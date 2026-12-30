//! Gitaa-scoped HTTP transport settings. Never write these to a user's Git or Hg config.
use crate::Result;
use serde::{Deserialize, Serialize};
use std::{path::Path, process::Command};
use url::Url;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Inherit,
    System,
    Direct,
    Manual,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Network {
    pub mode: Mode,
    pub proxy: String,
    pub bypass: String,
    pub ca_bundle: String,
}

#[derive(Default)]
struct Routes {
    http: String,
    https: String,
    bypass: String,
}

fn endpoint(addr: &str) -> Result<String> {
    let invalid = "请使用不包含账号、密码和路径的 HTTP 代理地址，例如 http://localhost:8080";
    if addr.contains(['\\', '?', '#', '@']) || addr.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(invalid.into());
    }
    let url = Url::parse(addr).map_err(|_| invalid)?;
    if url.scheme() != "http"
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.port() == Some(0)
    {
        return Err(invalid.into());
    }
    Ok(url.as_str().trim_end_matches('/').into())
}

fn exceptions(value: &str) -> Result<String> {
    let mut names = vec![];
    for token in value.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let name = token.strip_prefix("*.").unwrap_or(token);
        if name.is_empty()
            || name.contains(['@', '?', '#', '\\', '\0'])
            || name.chars().any(|c| c.is_whitespace() || c.is_control())
            || (name.contains('*') && name != "*")
            || name.contains("://")
        {
            return Err("请用逗号分隔不走代理的主机名、域名或 IP 地址。".into());
        }
        names.push(name);
    }
    Ok(names.join(","))
}
impl Network {
    pub fn validate(&mut self) -> Result<()> {
        self.proxy = self.proxy.trim().to_string();
        // Reject credentials even in an inactive input field.
        if !self.proxy.is_empty() || self.mode == Mode::Manual {
            self.proxy = endpoint(&self.proxy)?;
        }
        self.bypass = exceptions(&self.bypass)?;
        if !self.ca_bundle.is_empty() {
            let path = crate::config::expand(self.ca_bundle.trim());
            if !path.is_absolute() || !path.is_file() || std::fs::File::open(&path).is_err() {
                return Err("请指定可读取的 PEM 证书包文件，或留空以使用工具的信任设置。".into());
            }
            self.ca_bundle = path.display().to_string();
        }
        if self.mode == Mode::System {
            system_routes()?;
        }
        Ok(())
    }

    /// Return a per-process Git configuration override if one is needed. The
    /// proxy server receives HTTPS via CONNECT. TLS verification stays enabled.
    pub(crate) fn apply(&self, cmd: &mut Command, program: &str) -> Result<Option<&str>> {
        if !matches!(
            program,
            "git" | "hg" | "git-lfs" | "git-flow" | "git-subtree" | "/usr/bin/curl" | "gh"
        ) {
            return Ok(None);
        }
        if !self.ca_bundle.is_empty() {
            let path = Path::new(&self.ca_bundle);
            if !path.is_absolute() {
                return Err("证书包需要使用绝对路径".into());
            }
            cmd.env("GIT_SSL_CAINFO", path).env("CURL_CA_BUNDLE", path);
            if program == "gh" {
                cmd.env("SSL_CERT_FILE", path);
            }
            if program == "hg" {
                cmd.arg("--config").arg(format!("web.cacerts={}", self.ca_bundle));
            }
        }
        let routes = match self.mode {
            Mode::Inherit => return Ok(None),
            Mode::Direct => Routes { bypass: "*".into(), ..Routes::default() },
            Mode::System => system_routes()?,
            Mode::Manual => {
                let addr = endpoint(&self.proxy)?;
                Routes { http: addr.clone(), https: addr, bypass: exceptions(&self.bypass)? }
            }
        };
        for k in ["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy", "ALL_PROXY", "all_proxy"] {
            cmd.env_remove(k);
        }
        if !routes.http.is_empty() {
            cmd.env("http_proxy", &routes.http);
        }
        if !routes.https.is_empty() {
            cmd.env("https_proxy", &routes.https).env("HTTPS_PROXY", &routes.https);
        }
        cmd.env("no_proxy", &routes.bypass).env("NO_PROXY", &routes.bypass);
        if program == "hg" {
            let host = if routes.https.is_empty() { &routes.http } else { &routes.https };
            cmd.args([
                "--config",
                &format!("http_proxy.host={}", host.trim_start_matches("http://")),
                "--config",
                &format!("http_proxy.no={}", routes.bypass),
            ]);
        }
        Ok(match self.mode {
            Mode::Direct => Some(""),
            Mode::Manual => Some(&self.proxy),
            _ => None,
        })
    }
}

#[cfg(not(target_os = "macos"))]
fn system_routes() -> Result<Routes> {
    Err("系统代理需要 macOS".into())
}

#[cfg(target_os = "macos")]
fn system_routes() -> Result<Routes> {
    use objc2::{
        msg_send,
        rc::{Retained, autoreleasepool},
        runtime::AnyObject,
    };
    use objc2_foundation::NSString;
    #[link(name = "SystemConfiguration", kind = "framework")]
    unsafe extern "C" {
        fn SCDynamicStoreCopyProxies(store: *const std::ffi::c_void) -> *mut AnyObject;
    }
    autoreleasepool(|_| {
        // This Copy function returns a retained immutable CFDictionary, toll-free
        // bridged to NSDictionary. Keys below are from SCSchemaDefinitions.h.
        let Some(dict) = (unsafe { Retained::from_raw(SCDynamicStoreCopyProxies(std::ptr::null())) })
        else {
            return Ok(Routes::default());
        };
        let get = |key: &str| -> Option<Retained<AnyObject>> {
            unsafe { msg_send![&*dict,objectForKey:&*NSString::from_str(key)] }
        };
        let enabled = |key: &str| get(key).is_some_and(|n| unsafe { msg_send![&*n, boolValue] });
        let address = |protocol: &str| -> Result<String> {
            if !enabled(&format!("{protocol}Enable")) {
                return Ok(String::new());
            }
            let host = get(&format!("{protocol}Proxy")).ok_or("系统代理未设置主机")?;
            let port = get(&format!("{protocol}Port")).ok_or("系统代理未设置端口")?;
            let host: Retained<NSString> = unsafe { msg_send![&*host, description] };
            let port: i32 = unsafe { msg_send![&*port, intValue] };
            let mut host = host.to_string();
            if host.contains(':') && !host.starts_with('[') {
                host = format!("[{host}]");
            }
            endpoint(&format!("http://{host}:{port}"))
        };
        let mut bypass = String::new();
        if let Some(list) = get("ExceptionsList") {
            let joined: Retained<NSString> =
                unsafe { msg_send![&*list,componentsJoinedByString:&*NSString::from_str(",")] };
            bypass = joined
                .to_string()
                .split(',')
                .map(|s| s.strip_prefix("*.").unwrap_or(s))
                .collect::<Vec<_>>()
                .join(",");
        }
        Ok(Routes { http: address("HTTP")?, https: address("HTTPS")?, bypass })
    })
}
