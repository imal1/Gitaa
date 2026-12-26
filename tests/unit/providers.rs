use crate::ui::hosting::*;
use gitaa::config::Account;
use serde_json::json;

fn account(provider: &str) -> Account {
    let server = match provider {
        "GitHub" => "https://github.com",
        "GitHub Enterprise" => "https://git.example.invalid/git",
        "GitLab" => "https://gitlab.com",
        "Bitbucket Cloud" => "https://bitbucket.org",
        "Bitbucket Server" => "https://stash.example.invalid",
        "Azure DevOps" => "https://dev.azure.com/team",
        _ => unreachable!(),
    };
    Account {
        provider: provider.to_owned(),
        server: server.to_owned(),
        user: "user".into(),
        scope: "owner".into(),
        ..Default::default()
    }
}

#[test]
fn provider_request_paths_and_encoding() {
    for (provider, path, user_repo) in [
        ("GitHub", "/repos/owner/project/pulls", "/orgs/owner/repos"),
        ("GitHub Enterprise", "/repos/owner/project/pulls", "/orgs/owner/repos"),
        ("GitLab", "/projects/owner%2Fproject/merge_requests", "/projects"),
        ("Bitbucket Cloud", "/repositories/owner/project/pullrequests", "/repositories/owner/test"),
        ("Bitbucket Server", "/projects/owner/repos/project/pull-requests", "/projects/owner/repos"),
        (
            "Azure DevOps",
            "/owner/_apis/git/repositories/project/pullrequests?api-version=7.1",
            "/owner/_apis/git/repositories?api-version=7.1",
        ),
    ] {
        let a = account(provider);
        let (p, params) =
            pull_request(&a, "owner/project", "feature/中文", "main", "review", "details").unwrap();
        assert_eq!(p, path);
        assert_eq!(params["title"], "review");
        assert!(params.to_string().contains("feature/中文"));
        assert_eq!(create_repo(&a, "test", "description", true, Some(12)).unwrap().0, user_repo);
        assert!(create_repo(&a, "..", "description", true, Some(12)).is_err());
    }
    let a = account("GitLab");
    let (path, _) = pull_request(&a, "group/子组/tool", "topic", "main", "title", "body").unwrap();
    assert_eq!(path, "/projects/group%2F%E5%AD%90%E7%BB%84%2Ftool/merge_requests");
    assert_eq!(create_repo(&a, "client", "", true, Some(44)).unwrap().1["namespace_id"], 44);
}
#[test]
fn convert_ssh_and_https_remotes_without_authority_leaks() {
    let a = account("Azure DevOps");
    let git = remote_url("git@ssh.dev.azure.com:v3/team/Build%20Tools/app").unwrap();
    assert_eq!(git.as_str(), "https://dev.azure.com/team/Build%20Tools/_git/app");
    assert_eq!(repo_path(&a, &git).unwrap(), "Build Tools/app");
    let a = account("Bitbucket Server");
    let u = remote_url("ssh://git@stash.example.invalid:7999/DEV/client.git").unwrap();
    assert_eq!(website(Some(&a), &u), "https://stash.example.invalid/projects/DEV/repos/client");
    let u = remote_url("https://account:secret@stash.example.invalid/scm/DEV/client.git?token=hello")
        .unwrap();
    assert_eq!(u.as_str(), "https://stash.example.invalid/scm/DEV/client");
    assert_eq!(repo_path(&a, &u).unwrap(), "DEV/client");
    assert_eq!(
        remote_url("git@github.com:owner/project.git").unwrap().as_str(),
        "https://github.com/owner/project"
    );
    assert!(remote_url("file:///tmp/abc").is_err());
    assert!(remote_url("gitaa://clone?url=x").is_err());
}
#[test]
fn credentials_require_exact_origin_and_path_boundary() {
    let a = account("GitHub Enterprise");
    assert!(a.matches_url(&"https://git.example.invalid/git/team/app.git".parse().unwrap()));
    for bad in [
        "https://git.example.invalid/git2/app",
        "http://git.example.invalid/git",
        "https://git.example.invalid.evil.invalid/git/",
        "https://git.example.invalid:8443/git/",
    ] {
        assert!(!a.matches_url(&bad.parse().unwrap()));
        assert_eq!(browser_link(&a, &json!({"html_url":bad}), None).unwrap(), a.server);
    }
    let mut a = account("GitHub Enterprise");
    a.server = "https://a:b@git.example.invalid/git".into();
    assert!(base(&a).is_err());
}
#[test]
fn tokens_are_absent_from_settings_and_logs() {
    let a = account("Bitbucket Cloud");
    assert!(!serde_json::to_string(&a).unwrap().contains("token"));
    let raw = "fatal: 'https://a:sensitive@git.example.invalid/secret?token=sensitive'\n";
    let cleaned = gitaa::runner::redact(raw);
    assert!(!cleaned.contains("sensitive"), "{cleaned}");
}

#[test]
fn group_selectors_are_paginated_and_do_not_change_account_identity() {
    for (name, path, body, items, next) in [
        (
            "GitHub",
            "/user/orgs?per_page=100&page=2",
            json!([{"login":"docs"},{"login":"org"},{}]),
            vec!["docs", "org"],
            None,
        ),
        (
            "GitHub Enterprise",
            "/user/orgs?per_page=100&page=2",
            json!([{"login":"org"}]),
            vec!["org"],
            None,
        ),
        (
            "GitLab",
            "/groups?all_available=false&per_page=100&page=2",
            json!([{"full_path":"team/sub"},{"full_path":"team/../org"}]),
            vec!["team/sub"],
            None,
        ),
        (
            "Bitbucket Cloud",
            "/user/workspaces?pagelen=100&page=2",
            json!({"values":[{"workspace":{"slug":"test"}}],"next":"https://elsewhere.invalid/"}),
            vec!["test"],
            Some(101),
        ),
        (
            "Bitbucket Server",
            "/projects?limit=100&start=100",
            json!({"values":[{"key":"MY_PROJECT"}],"nextPageStart":145}),
            vec!["MY_PROJECT"],
            Some(145),
        ),
        (
            "Azure DevOps",
            "/_apis/projects?$top=100&$skip=100&api-version=7.1",
            json!({"value":[{"name":"工作 项目"}]}),
            vec!["工作 项目"],
            None,
        ),
    ] {
        let a = account(name);
        let id = a.id();
        assert_eq!(scope_path(&a, 2, 100).unwrap(), path);
        let parsed = scope_page(&a, &body, 100).unwrap();
        assert_eq!(parsed.0, items);
        assert_eq!(parsed.1, next);
        assert_eq!(a.id(), id);
        assert!(validate_scope(&a, "../other").is_err());
        assert_eq!(validate_scope(&a, "team/二组").is_ok(), name == "GitLab");
        assert_eq!(validate_scope(&a, "").is_ok(), !requires_scope(&a));
    }
    let rows = json!(vec![json!({"login":"octo"}); 100]);
    assert_eq!(scope_page(&account("GitHub"), &rows, 200).unwrap().1, Some(300));
}
