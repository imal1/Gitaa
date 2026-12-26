use gitaa::{
    Result,
    config::Account,
    runner::{Job, Runner},
};
use serde_json::Value;
use url::Url;
pub const SERVICES: [&str; 6] =
    ["GitHub", "GitLab", "Bitbucket Cloud", "Azure DevOps", "GitHub Enterprise", "Bitbucket Server"];
pub fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>().replace('+', "%20")
}
pub fn base(a: &Account) -> Result<String> {
    let u = Url::parse(&a.server).map_err(|_| "请填写完整的 HTTPS 服务地址")?;
    if u.scheme() != "https"
        || !u.username().is_empty()
        || u.password().is_some()
        || u.query().is_some()
        || u.fragment().is_some()
    {
        return Err("服务地址需要为 HTTPS 且不包含凭据或查询参数".into());
    }
    let s = a.server.trim_end_matches('/');
    match a.provider.as_str() {
        "GitHub" if s == "https://github.com" => Ok("https://api.github.com".into()),
        "GitHub Enterprise" => Ok(format!("{s}/api/v3")),
        "GitLab" => Ok(format!("{s}/api/v4")),
        "Bitbucket Cloud" if s == "https://bitbucket.org" => Ok("https://api.bitbucket.org/2.0".into()),
        "Azure DevOps" => Ok(s.into()),
        "Bitbucket Server" => Ok(format!("{s}/rest/api/1.0")),
        _ => Err("服务地址与平台不匹配，私有部署请使用企业服务选项。".into()),
    }
}
pub(super) fn quoted(s: &str) -> Result<String> {
    if s.contains(['\r', '\n', '\0']) {
        return Err("输入包含无效控制字符".into());
    }
    Ok(s.replace('\\', "\\\\").replace('"', "\\\""))
}
pub fn api(r: &Runner, a: &Account, path: &str, body: Option<Value>) -> Result<Value> {
    if !path.starts_with('/') {
        return Err("服务路径无效".into());
    }
    let url = format!("{}{path}", base(a)?);
    let secret = super::oauth::access(r, a)?;
    let mut cfg = match a.provider.as_str() {
        _ if !a.oauth_client.is_empty() => {
            format!("header = \"Authorization: Bearer {}\"\n", quoted(&secret)?)
        }
        "GitLab" => format!("header = \"PRIVATE-TOKEN: {}\"\n", quoted(&secret)?),
        "Azure DevOps" | "Bitbucket Cloud" => {
            format!("user = \"{}:{}\"\n", quoted(&a.user)?, quoted(&secret)?)
        }
        _ => format!("header = \"Authorization: Bearer {}\"\n", quoted(&secret)?),
    };
    if let Some(body) = body {
        cfg.push_str("header = \"Content-Type: application/json\"\n");
        cfg.push_str(&format!("data-raw = \"{}\"\n", quoted(&body.to_string())?));
    }
    let job = Job::new(
        "/usr/bin/curl",
        [
            "-q",
            "--fail-with-body",
            "--silent",
            "--show-error",
            "--connect-timeout",
            "10",
            "--max-time",
            "60",
            "--proto",
            "=https",
            "-H",
            "Accept: application/json",
            "--config",
            "-",
            "--",
            &url,
        ],
    )
    .input(cfg.into_bytes());
    let result =
        r.bytes(job).map_err(|e| e.replace(&secret, "***").chars().take(2000).collect::<String>())?;
    serde_json::from_slice(&result).map_err(|_| "服务未返回 JSON，请检查地址与账户权限。".into())
}
pub fn list(r: &Runner, a: &Account, scope: &str) -> Result<Vec<(String, String)>> {
    validate_scope(a, scope)?;
    let scope = enc(scope);
    let mut list = vec![];
    let mut page = 1;
    let mut start = 0;
    loop {
        let path = match a.provider.as_str() {
            "GitLab" => {
                if scope.is_empty() {
                    format!("/projects?membership=true&per_page=100&page={page}")
                } else {
                    format!("/groups/{scope}/projects?include_subgroups=true&per_page=100&page={page}")
                }
            }
            "Bitbucket Cloud" => format!("/repositories/{scope}?pagelen=100&page={page}"),
            "Azure DevOps" => format!("/{scope}/_apis/git/repositories?api-version=7.1"),
            "Bitbucket Server" => format!("/projects/{scope}/repos?limit=100&start={start}"),
            _ => {
                if scope.is_empty() {
                    format!("/user/repos?per_page=100&page={page}")
                } else {
                    format!("/orgs/{scope}/repos?per_page=100&page={page}")
                }
            }
        };
        let value = api(r, a, &path, None)?;
        let rows = value
            .as_array()
            .or_else(|| value["values"].as_array())
            .or_else(|| value["value"].as_array())
            .ok_or("无法解析仓库列表")?;
        for row in rows {
            let name = ["full_name", "path_with_namespace", "name"]
                .into_iter()
                .find_map(|k| row[k].as_str())
                .unwrap_or("");
            let url = ["clone_url", "http_url_to_repo", "remoteUrl"]
                .into_iter()
                .find_map(|k| row[k].as_str())
                .or_else(|| {
                    row["links"]["clone"]
                        .as_array()?
                        .iter()
                        .find(|v| matches!(v["name"].as_str(), Some("http" | "https")))?
                        .get("href")?
                        .as_str()
                });
            if let Some(mut addr) = url.and_then(|s| Url::parse(s).ok()).filter(|u| a.matches_url(u)) {
                let _ = addr.set_username("");
                let _ = addr.set_password(None);
                addr.set_query(None);
                addr.set_fragment(None);
                list.push((name.to_owned(), addr.to_string()))
            }
        }
        if rows.is_empty() {
            break;
        }
        match a.provider.as_str() {
            "Bitbucket Server" => {
                if let Some(next) = value["nextPageStart"].as_u64().filter(|n| *n > start) {
                    start = next
                } else {
                    break;
                }
            }
            "Bitbucket Cloud" => {
                if value["next"].is_null() {
                    break;
                }
            }
            "Azure DevOps" => break,
            _ => {
                if rows.len() < 100 {
                    break;
                }
            }
        }
        if page >= 1000 {
            return Err("远程仓库过多，请按组织或组缩小范围".into());
        }
        page += 1;
    }
    list.sort();
    list.dedup();
    Ok(list)
}

pub fn remote_url(input: &str) -> Result<Url> {
    let invalid = "没有对应的远程网站，请检查此仓库的远程地址。";
    let raw = if input.contains("://") {
        input.to_owned()
    } else if let Some((host, path)) = input.split_once(':')
        && !host.contains(['/', '\\'])
        && !path.is_empty()
    {
        format!("ssh://{host}/{}", path.trim_start_matches('/'))
    } else {
        return Err(invalid.into());
    };
    let u = Url::parse(&raw).map_err(|_| invalid)?;
    if !matches!(u.scheme(), "https" | "http" | "git" | "ssh") {
        return Err(invalid.into());
    }
    let host = u.host_str().ok_or(invalid)?;
    let mut address = Url::parse("https://example.invalid").unwrap();
    address.set_host(Some(host)).map_err(|_| invalid)?;
    if matches!(u.scheme(), "http" | "https") {
        address.set_port(u.port()).map_err(|_| invalid)?;
    }
    let path = u.path().trim_end_matches('/').trim_end_matches(".git");
    if path.is_empty() {
        return Err(invalid.into());
    }
    if host == "ssh.dev.azure.com" && path.starts_with("/v3/") {
        let mut seg = path[4..].split('/');
        let (org, project, name) =
            (seg.next().ok_or(invalid)?, seg.next().ok_or(invalid)?, seg.next().ok_or(invalid)?);
        address.set_host(Some("dev.azure.com")).map_err(|_| invalid)?;
        address.set_path(&format!("/{org}/{project}/_git/{name}"));
    } else {
        address.set_path(path)
    }
    Ok(address)
}
pub fn repo_path(a: &Account, link: &Url) -> Result<String> {
    if !a.matches_url(link) {
        return Err("远程仓库与账户的服务地址不匹配".into());
    }
    let service = Url::parse(&a.server).map_err(|e| e.to_string())?;
    let parts =
        link.path().strip_prefix(service.path().trim_end_matches('/')).unwrap_or("").trim_matches('/');
    let mut decoded = percent_encoding::percent_decode_str(parts)
        .decode_utf8()
        .map_err(|_| "远程路径无效")?
        .into_owned();
    if a.provider == "Bitbucket Server" {
        decoded = decoded.trim_start_matches("scm/").to_string();
    }
    if a.provider == "Azure DevOps" {
        decoded = decoded.replace("/_git/", "/")
    }
    let segments: Vec<_> = decoded.split('/').collect();
    if segments.len() < 2
        || a.provider != "GitLab" && segments.len() != 2
        || segments.iter().any(|s| !safe_part(s))
    {
        return Err("无法识别远程仓库的组织或项目，请核对账户的服务地址。".into());
    }
    Ok(decoded)
}
pub fn safe_part(value: &str) -> bool {
    !value.is_empty() && value != "." && value != ".." && !value.contains(['/', '\\', '\0', '\r', '\n'])
}
pub fn create_repo(
    a: &Account,
    name: &str,
    description: &str,
    private: bool,
    group_id: Option<u64>,
) -> Result<(String, Value)> {
    use serde_json::json;
    if !safe_part(name) {
        return Err("请输入有效的仓库名称".into());
    }
    let scope = enc(&a.scope);
    let mut params = json!({"name":name,"description":description});
    let path = match a.provider.as_str() {
        "GitLab" => {
            if let Some(id) = group_id {
                params["namespace_id"] = id.into();
            } else if !scope.is_empty() {
                return Err("无法获取组 ID".into());
            }
            params["visibility"] = if private { "private" } else { "public" }.into();
            "/projects".to_owned()
        }
        "Bitbucket Cloud" => {
            params["scm"] = "git".into();
            params["is_private"] = private.into();
            format!("/repositories/{scope}/{}", enc(name))
        }
        "Azure DevOps" => {
            if !private {
                return Err("Azure DevOps 仓库继承项目权限".into());
            }
            params = json!({"name":name});
            format!("/{scope}/_apis/git/repositories?api-version=7.1")
        }
        "Bitbucket Server" => {
            params["scmId"] = "git".into();
            params["forkable"] = true.into();
            params["public"] = (!private).into();
            format!("/projects/{scope}/repos")
        }
        "GitHub" | "GitHub Enterprise" => {
            params["private"] = private.into();
            if scope.is_empty() { "/user/repos".into() } else { format!("/orgs/{scope}/repos") }
        }
        _ => return Err("不支持的托管平台".into()),
    };
    Ok((path, params))
}
pub fn pull_request(
    a: &Account,
    repo: &str,
    source: &str,
    dest: &str,
    title: &str,
    body: &str,
) -> Result<(String, Value)> {
    use serde_json::json;
    let (org, slug) = repo.rsplit_once('/').ok_or("仓库路径无效")?;
    let from = format!("refs/heads/{source}");
    let to = format!("refs/heads/{dest}");
    let (owner, name) = (enc(org), enc(slug));
    let mut params = json!({"title":title,"description":body});
    let path = match a.provider.as_str() {
        "GitLab" => {
            params["source_branch"] = source.into();
            params["target_branch"] = dest.into();
            format!("/projects/{}/merge_requests", enc(repo))
        }
        "Bitbucket Cloud" => {
            params["source"] = json!({"branch":{"name":source}});
            params["destination"] = json!({"branch":{"name":dest}});
            format!("/repositories/{owner}/{name}/pullrequests")
        }
        "Bitbucket Server" => {
            let loc = json!({"slug":slug,"project":{"key":org}});
            params["fromRef"] = json!({"id":from,"repository":loc});
            params["toRef"] = json!({"id":to,"repository":loc});
            format!("/projects/{owner}/repos/{name}/pull-requests")
        }
        "Azure DevOps" => {
            params["sourceRefName"] = from.into();
            params["targetRefName"] = to.into();
            format!("/{owner}/_apis/git/repositories/{name}/pullrequests?api-version=7.1")
        }
        "GitHub" | "GitHub Enterprise" => {
            params = json!({"head":source,"base":dest,"title":title,"body":body});
            format!("/repos/{owner}/{name}/pulls")
        }
        _ => return Err("不支持的托管平台".into()),
    };
    Ok((path, params))
}
pub fn browser_link(a: &Account, value: &Value, fallback: Option<&Url>) -> Result<String> {
    let candidate = value["html_url"]
        .as_str()
        .or(value["web_url"].as_str())
        .or(value["webUrl"].as_str())
        .or(value["links"]["html"]["href"].as_str())
        .or(value["links"]["self"][0]["href"].as_str())
        .or(value["_links"]["web"]["href"].as_str());
    if let Some(u) = candidate.and_then(|s| Url::parse(s).ok())
        && a.matches_url(&u)
        && u.username().is_empty()
        && u.password().is_none()
    {
        return Ok(u.into());
    }
    if let Some(base) = fallback
        && let Some(id) = value["pullRequestId"].as_u64()
    {
        return Ok(format!("{base}/pullrequest/{id}"));
    }
    Ok(fallback.map(|u| u.as_str()).unwrap_or(&a.server).to_owned())
}
pub fn website(a: Option<&Account>, url: &Url) -> String {
    if let Some(a) = a
        && a.provider == "Bitbucket Server"
        && let Ok(repo) = repo_path(a, url)
        && let Some((project, name)) = repo.split_once('/')
    {
        return format!("{}/projects/{}/repos/{}", a.server, enc(project), enc(name));
    }
    url.to_string()
}

pub fn scope_label(a: &Account) -> &'static str {
    match a.provider.as_str() {
        "GitLab" => "组路径",
        "Bitbucket Cloud" => "工作区",
        "Azure DevOps" => "项目名称",
        "Bitbucket Server" => "项目键",
        _ => "组织",
    }
}
pub fn requires_scope(a: &Account) -> bool {
    matches!(a.provider.as_str(), "Bitbucket Cloud" | "Azure DevOps" | "Bitbucket Server")
}
pub fn validate_scope(a: &Account, scope: &str) -> Result<()> {
    if scope.is_empty() {
        if requires_scope(a) {
            return Err(format!("请先选择{}", scope_label(a)));
        }
    } else if !scope.split('/').all(safe_part) || a.provider != "GitLab" && scope.contains('/') {
        return Err(format!("{}无效", scope_label(a)));
    }
    Ok(())
}

pub fn scope_path(a: &Account, page: u64, start: u64) -> Result<String> {
    Ok(match a.provider.as_str() {
        "GitHub" | "GitHub Enterprise" => format!("/user/orgs?per_page=100&page={page}"),
        "GitLab" => format!("/groups?all_available=false&per_page=100&page={page}"),
        "Bitbucket Cloud" => format!("/user/workspaces?pagelen=100&page={page}"),
        "Bitbucket Server" => format!("/projects?limit=100&start={start}"),
        "Azure DevOps" => format!("/_apis/projects?$top=100&$skip={start}&api-version=7.1"),
        _ => return Err("托管服务无效".into()),
    })
}
pub fn scope_page(a: &Account, response: &Value, start: u64) -> Result<(Vec<String>, Option<u64>)> {
    let rows = response
        .as_array()
        .or_else(|| response["values"].as_array())
        .or_else(|| response["value"].as_array())
        .ok_or("没有可识别的组织列表")?;
    let values = rows
        .iter()
        .filter_map(|v| {
            let item = match a.provider.as_str() {
                "GitHub" | "GitHub Enterprise" => &v["login"],
                "GitLab" => &v["full_path"],
                "Bitbucket Cloud" => &v["workspace"]["slug"],
                "Bitbucket Server" => &v["key"],
                "Azure DevOps" => &v["name"],
                _ => return None,
            };
            let name = item.as_str()?;
            (!name.is_empty() && validate_scope(a, name).is_ok()).then(|| name.to_owned())
        })
        .collect();
    let after = start + rows.len() as u64;
    let next = if rows.is_empty() {
        None
    } else {
        match a.provider.as_str() {
            "Bitbucket Server" => response["nextPageStart"].as_u64().filter(|&n| n > start),
            "Bitbucket Cloud" => response["next"].as_str().map(|_| after),
            _ => (rows.len() >= 100).then_some(after),
        }
    };
    Ok((values, next))
}
pub fn scopes(r: &Runner, a: &Account) -> Result<Vec<String>> {
    // Only follow numeric page cursors, never a host supplied by a response.
    let mut start = 0;
    let mut out = std::collections::BTreeSet::new();
    for page in 1..=1000 {
        let response = api(r, a, &scope_path(a, page, start)?, None)?;
        let (names, next) = scope_page(a, &response, start)?;
        out.extend(names);
        if let Some(offset) = next { start = offset } else { return Ok(out.into_iter().collect()) }
    }
    Err("组织过多，请在账户设置中指定组织或项目。".into())
}
