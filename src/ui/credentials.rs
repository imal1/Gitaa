//! Store access tokens under Gitaa's own service in the login Keychain.
#[cfg(test)]
use super::testing::keychain;
use gitaa::{
    Result,
    config::{Account, Config},
};
#[cfg(not(test))]
use std::ptr::null_mut as keychain;
use std::{ffi::c_void, ptr};
use url::Url;
type Ref = *mut c_void;
#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecKeychainFindGenericPassword(
        k: Ref,
        sl: u32,
        s: *const u8,
        al: u32,
        a: *const u8,
        len: *mut u32,
        p: *mut Ref,
        item: *mut Ref,
    ) -> i32;
    fn SecKeychainAddGenericPassword(
        k: Ref,
        sl: u32,
        s: *const u8,
        al: u32,
        a: *const u8,
        len: u32,
        p: *const u8,
        item: *mut Ref,
    ) -> i32;
    fn SecKeychainItemModifyAttributesAndData(item: Ref, attr: Ref, len: u32, data: *const u8) -> i32;
    fn SecKeychainItemFreeContent(attrs: Ref, data: Ref) -> i32;
    fn SecKeychainItemDelete(item: Ref) -> i32;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(item: Ref);
}
const SERVICE: &[u8] = b"local.gitaa.desktop.credentials";
pub fn token(a: &Account) -> Result<String> {
    let id = a.id();
    let mut n = 0u32;
    let mut data = ptr::null_mut();
    // Security allocates the returned buffer and must release it even for non-UTF-8 values.
    unsafe {
        let code = SecKeychainFindGenericPassword(
            keychain(),
            SERVICE.len() as u32,
            SERVICE.as_ptr(),
            id.len() as u32,
            id.as_ptr(),
            &mut n,
            &mut data,
            ptr::null_mut(),
        );
        if code != 0 || data.is_null() {
            return Err(format!("从钥匙串读取 {} 失败 ({code})，请重新授权。", a.user));
        }
        let result =
            String::from_utf8(std::slice::from_raw_parts(data as *const u8, n as usize).to_vec())
                .map_err(|e| e.to_string());
        SecKeychainItemFreeContent(ptr::null_mut(), data);
        result
    }
}
pub fn update(a: &Account, token: Option<&str>) -> Result<()> {
    let id = a.id();
    let mut item = ptr::null_mut();
    if token.is_some_and(|s| s.is_empty() || s.contains(['\r', '\n', '\0'])) {
        return Err("访问令牌格式不正确".into());
    }
    let code = unsafe {
        let code = SecKeychainFindGenericPassword(
            keychain(),
            SERVICE.len() as u32,
            SERVICE.as_ptr(),
            id.len() as u32,
            id.as_ptr(),
            ptr::null_mut(),
            ptr::null_mut(),
            &mut item,
        );
        if code == 0 && !item.is_null() {
            let status = match token {
                Some(s) => SecKeychainItemModifyAttributesAndData(
                    item,
                    ptr::null_mut(),
                    s.len() as u32,
                    s.as_ptr(),
                ),
                None => SecKeychainItemDelete(item),
            };
            CFRelease(item);
            status
        } else if code == -25300 {
            if let Some(s) = token {
                SecKeychainAddGenericPassword(
                    keychain(),
                    SERVICE.len() as u32,
                    SERVICE.as_ptr(),
                    id.len() as u32,
                    id.as_ptr(),
                    s.len() as u32,
                    s.as_ptr(),
                    ptr::null_mut(),
                )
            } else {
                0
            }
        } else {
            code
        }
    };
    if code == 0 { Ok(()) } else { Err(format!("无法更新钥匙串 ({code})")) }
}
pub fn askpass(prompt: &str) -> Result<()> {
    let cfg = Config::load()?;
    let Some(text) = prompt.split('\'').nth(1) else { return Err("身份验证地址无效".into()) };
    let dest = Url::parse(text).map_err(|e| e.to_string())?;
    if dest.scheme() != "https" {
        return Err("仅通过 HTTPS 提供访问令牌".into());
    }
    let selected = std::env::var("GITAA_SELECTED_ACCOUNT").unwrap_or_default();
    let mut matching = cfg.accounts.iter().filter(|a| {
        (selected.is_empty() || selected == a.id())
            && a.matches_url(&dest)
            && (dest.username().is_empty()
                || percent_encoding::percent_decode_str(dest.username())
                    .decode_utf8()
                    .is_ok_and(|u| u == a.git_user()))
    });
    let a = matching.next().ok_or("没有匹配账户")?;
    if matching.next().is_some() {
        return Err("请指定仓库的托管账户".into());
    }
    if prompt.starts_with("Username") {
        println!("{}", a.git_user())
    } else if prompt.starts_with("Password") {
        let r = gitaa::runner::Runner::new(gitaa::config::data_dir(), cfg.clone());
        println!("{}", super::oauth::access(&r, a)?)
    } else {
        return Err("不支持此凭据类型".into());
    }
    Ok(())
}

/// Git's bearer-capable credential protocol is required by Azure Repos when
/// authenticating with Entra tokens. Never persist arbitrary store/erase input.
pub fn helper(action: &str) -> Result<()> {
    use std::io::{BufRead, Read};
    if action == "capability" {
        println!("version 0\ncapability authtype");
        return Ok(());
    }
    let mut bearer = false;
    let mut https = false;
    let mut host = String::new();
    let mut path = String::new();
    for line in std::io::stdin().lock().take(65536).lines() {
        let line = line.map_err(|e| e.to_string())?;
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once('=') {
            match k {
                "capability[]" if v == "authtype" => bearer = true,
                "protocol" => https = v == "https",
                "host" => host = v.to_owned(),
                "path" => path = v.to_owned(),
                _ => {}
            }
        }
    }
    if action != "get"
        || !https
        || !bearer
        || host.is_empty()
        || host.contains(['@', '/', '\\', '?', '#'])
    {
        return Ok(());
    }
    let mut url = Url::parse(&format!("https://{host}")).map_err(|e| e.to_string())?;
    url.set_path(&path);
    let selected = std::env::var("GITAA_SELECTED_ACCOUNT").unwrap_or_default();
    let cfg = Config::load()?;
    let mut accounts = cfg.accounts.iter().filter(|a| {
        !a.oauth_client.is_empty()
            && matches!(a.provider.as_str(), "Azure DevOps" | "Bitbucket Server")
            && (selected.is_empty() || a.id() == selected)
            && a.matches_url(&url)
    });
    let Some(account) = accounts.next() else { return Ok(()) };
    if accounts.next().is_some() {
        return Err("请选择仓库关联的账户。".into());
    }
    let r = gitaa::runner::Runner::new(gitaa::config::data_dir(), cfg.clone());
    let key = super::oauth::access(&r, account)?;
    if key.contains(['\r', '\n', '\0']) {
        return Err("无效的凭据".into());
    }
    println!("capability[]=authtype\nauthtype=bearer\ncredential={key}\nephemeral=true\n");
    Ok(())
}
