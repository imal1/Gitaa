//! Check GitHub Releases for newer Gitaa versions and download verified release archives.
use crate::{
    Result,
    runner::{Job, Runner},
};
use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
};
use url::Url;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASE_API_URL: &str = "https://api.github.com/repos/imal1/Gitaa/releases/latest";
pub const RELEASES_PAGE_URL: &str = "https://github.com/imal1/Gitaa/releases";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag: String,
    pub version: String,
    pub name: String,
    pub notes: String,
    pub html_url: String,
    pub published_at: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub asset_size: Option<u64>,
    pub asset_digest: Option<String>,
}

impl ReleaseInfo {
    pub fn is_newer_than(&self, current: &str) -> bool {
        is_newer(current, &self.version)
    }
}

pub fn normalize_version(raw: &str) -> String {
    raw.trim().trim_start_matches(['v', 'V']).to_owned()
}

pub fn parse_version(raw: &str) -> Option<(u64, u64, u64, String)> {
    let clean = raw.trim().trim_start_matches(['v', 'V']);
    let without_build = clean.split('+').next().unwrap_or(clean);
    let (core, pre) = match without_build.split_once('-') {
        Some((c, p)) => (c, p.to_owned()),
        None => (without_build, String::new()),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch, pre))
}

pub fn is_newer(current: &str, latest: &str) -> bool {
    let (Some(cur), Some(lat)) = (parse_version(current), parse_version(latest)) else {
        return false;
    };
    let core_cmp = (lat.0, lat.1, lat.2).cmp(&(cur.0, cur.1, cur.2));
    if core_cmp != std::cmp::Ordering::Equal {
        return core_cmp == std::cmp::Ordering::Greater;
    }
    match (cur.3.is_empty(), lat.3.is_empty()) {
        (true, true) => false,
        (false, true) => true,
        (true, false) => false,
        (false, false) => compare_pre(&lat.3, &cur.3) == std::cmp::Ordering::Greater,
    }
}

fn compare_pre(a: &str, b: &str) -> std::cmp::Ordering {
    for (left, right) in a.split('.').zip(b.split('.')) {
        let ord = match (left.parse::<u64>(), right.parse::<u64>()) {
            (Ok(x), Ok(y)) => x.cmp(&y),
            (Ok(_), Err(_)) => std::cmp::Ordering::Less,
            (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
            (Err(_), Err(_)) => left.cmp(right),
        };
        if ord != std::cmp::Ordering::Equal {
            return ord;
        }
    }
    a.split('.').count().cmp(&b.split('.').count())
}

fn allowed_https_url(raw: &str, extra_origin: Option<&Url>) -> Option<String> {
    let parsed = Url::parse(raw).ok()?;
    if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    let host = parsed.host_str()?;
    let github =
        host == "github.com" || host == "api.github.com" || host.ends_with(".githubusercontent.com");
    let same_override = extra_origin.is_some_and(|origin| origin.origin() == parsed.origin());
    (github || same_override).then(|| parsed.to_string())
}

fn parse_digest(raw: Option<&str>) -> Option<String> {
    let value = raw?.trim();
    let hex = value.strip_prefix("sha256:").unwrap_or(value).to_ascii_lowercase();
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then_some(hex)
}

pub fn endpoint_url() -> Result<Url> {
    let raw = env::var("GITAA_UPDATE_URL")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| RELEASE_API_URL.to_owned());
    let url = Url::parse(&raw).map_err(|_| "更新检查地址无效")?;
    if url.scheme() != "https" || url.host_str().is_none() {
        return Err("更新检查地址必须使用 HTTPS".into());
    }
    Ok(url)
}

pub fn parse_release(bytes: &[u8], override_origin: Option<&Url>) -> Result<ReleaseInfo> {
    let value: Value = serde_json::from_slice(bytes).map_err(|_| "无法解析 GitHub Release 数据")?;
    if value["draft"].as_bool().unwrap_or(false) {
        return Err("最新 Release 为草稿状态".into());
    }
    let tag = value["tag_name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("Release 响应缺少版本号")?
        .to_owned();
    let version = normalize_version(&tag);
    if parse_version(&version).is_none() {
        return Err(format!("无法识别 Release 版本号：{tag}"));
    }
    let name =
        value["name"].as_str().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&tag).to_owned();
    let notes = value["body"].as_str().unwrap_or("").trim().to_owned();
    let html_url = value["html_url"]
        .as_str()
        .and_then(|u| allowed_https_url(u, override_origin))
        .unwrap_or_else(|| RELEASES_PAGE_URL.to_owned());
    let published_at = value["published_at"].as_str().unwrap_or("").to_owned();

    let assets = value["assets"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let chosen = assets
        .iter()
        .find(|a| a["name"].as_str() == Some("Gitaa-arm64.zip"))
        .or_else(|| {
            assets.iter().find(|a| {
                a["name"].as_str().is_some_and(|n| {
                    let lower = n.to_ascii_lowercase();
                    lower.ends_with(".zip") && lower.contains("arm64")
                })
            })
        })
        .or_else(|| {
            assets.iter().find(|a| {
                a["name"].as_str().is_some_and(|n| {
                    let lower = n.to_ascii_lowercase();
                    lower.ends_with(".zip")
                        && !lower.contains("source")
                        && !lower.contains("verification")
                })
            })
        });
    let (asset_name, asset_url, asset_size, asset_digest) = if let Some(asset) = chosen {
        let name = asset["name"].as_str().map(str::to_owned);
        let url =
            asset["browser_download_url"].as_str().and_then(|u| allowed_https_url(u, override_origin));
        let size = asset["size"].as_u64();
        let digest = parse_digest(asset["digest"].as_str());
        if url.is_some() { (name, url, size, digest) } else { (None, None, None, None) }
    } else {
        (None, None, None, None)
    };

    Ok(ReleaseInfo {
        tag,
        version,
        name,
        notes,
        html_url,
        published_at,
        asset_name,
        asset_url,
        asset_size,
        asset_digest,
    })
}

pub fn check_latest(runner: &Runner) -> Result<ReleaseInfo> {
    let url = endpoint_url()?;
    let override_origin = (url.as_str() != RELEASE_API_URL).then_some(&url);
    let ua = format!("Gitaa/{CURRENT_VERSION}");
    let job = Job::new(
        "/usr/bin/curl",
        [
            "-q",
            "--fail-with-body",
            "--silent",
            "--show-error",
            "--location",
            "--max-redirs",
            "5",
            "--connect-timeout",
            "10",
            "--max-time",
            "25",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            "X-GitHub-Api-Version: 2022-11-28",
            "-H",
            &format!("User-Agent: {ua}"),
            "--",
            url.as_str(),
        ],
    )
    .with_limit(2 * 1024 * 1024);
    let bytes = runner.bytes(job).map_err(|err| {
        if err.contains("404") {
            "未找到已发布的 GitHub Release。".to_owned()
        } else if err.contains("403") && err.to_ascii_lowercase().contains("rate limit") {
            "GitHub API 请求达到频率限制，请稍后再试。".to_owned()
        } else {
            format!("无法连接到 GitHub 检查更新：{err}")
        }
    })?;
    parse_release(&bytes, override_origin)
}

pub fn download_asset(runner: &Runner, info: &ReleaseInfo, dest: &Path) -> Result<(PathBuf, u64)> {
    let asset_url = info.asset_url.as_deref().ok_or("该版本未附带可下载的应用安装包")?;
    let endpoint = endpoint_url().ok();
    let override_origin = endpoint.as_ref().filter(|u| u.as_str() != RELEASE_API_URL);
    let validated = allowed_https_url(asset_url, override_origin).ok_or("更新包下载地址不受信任")?;
    let parent = dest.parent().ok_or("保存路径无效")?;
    fs::create_dir_all(parent).map_err(|e| format!("无法创建目标目录：{e}"))?;
    let temp = dest.with_extension(format!("{}.download.tmp", std::process::id()));
    let _ = fs::remove_file(&temp);
    let ua = format!("Gitaa/{CURRENT_VERSION}");
    let job = Job::new(
        "/usr/bin/curl",
        [
            "-q",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--max-redirs",
            "5",
            "--connect-timeout",
            "15",
            "--max-time",
            "300",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "-H",
            &format!("User-Agent: {ua}"),
            "-o",
        ],
    )
    .arg(&temp)
    .args(["--", &validated]);
    if let Err(err) = runner.execute(job) {
        let _ = fs::remove_file(&temp);
        return Err(format!("下载更新包失败：{err}"));
    }
    let size = fs::metadata(&temp).map(|m| m.len()).unwrap_or(0);
    if size == 0 {
        let _ = fs::remove_file(&temp);
        return Err("下载的更新包为空文件".into());
    }
    if let Some(expected) = &info.asset_digest {
        let out = runner.text(Job::new("/usr/bin/shasum", ["-a", "256", "--"]).arg(&temp));
        let actual = out
            .ok()
            .and_then(|line| line.split_whitespace().next().map(|s| s.to_ascii_lowercase()))
            .unwrap_or_default();
        if actual != *expected {
            let _ = fs::remove_file(&temp);
            return Err("更新包 SHA-256 校验失败，已取消保存。".into());
        }
    }
    if let Err(err) = fs::rename(&temp, dest) {
        let _ = fs::remove_file(&temp);
        return Err(format!("保存更新包失败：{err}"));
    }
    Ok((dest.to_owned(), size))
}
