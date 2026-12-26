#[allow(unused_imports)]
use super::*;

#[test]
fn registered_providers_use_the_right_origin() {
    for (provider, server, path, token) in [
        ("GitHub", "https://github.com", "/login/oauth/authorize", "/login/oauth/access_token"),
        (
            "GitHub Enterprise",
            "https://code.example.invalid",
            "/login/oauth/authorize",
            "/login/oauth/access_token",
        ),
        (
            "GitLab",
            "https://code.example.invalid/gitlab",
            "/gitlab/oauth/authorize",
            "/gitlab/oauth/token",
        ),
        (
            "Bitbucket Cloud",
            "https://bitbucket.org",
            "/site/oauth2/authorize",
            "/site/oauth2/access_token",
        ),
        (
            "Bitbucket Server",
            "https://code.example.invalid",
            "/rest/oauth2/latest/authorize",
            "/rest/oauth2/latest/token",
        ),
        (
            "Azure DevOps",
            "https://dev.azure.com/test",
            "/organizations/oauth2/v2.0/authorize",
            "/organizations/oauth2/v2.0/token",
        ),
    ] {
        let a = Account {
            provider: provider.into(),
            server: server.into(),
            oauth_client: "demo".into(),
            oauth_scope: scopes(provider).into(),
            ..Default::default()
        };
        let verifier = nonce().unwrap();
        assert_eq!(verifier.len(), 43);
        let link = authorize_url(&a, "only-this-state", &verifier).unwrap();
        assert_eq!(link.path(), path);
        let base = Url::parse(server).unwrap();
        assert_eq!(
            link.host_str(),
            if provider == "Azure DevOps" {
                Some("login.microsoftonline.com")
            } else {
                base.host_str()
            }
        );
        assert_eq!(link.query_pairs().find(|(k, _)| k == "redirect_uri").unwrap().1, CALLBACK);
        assert!(!link.as_str().contains(&verifier));
        let job =
            token_request(&a, "client-only-secret", Grant::Authorization("end-user-code", &verifier))
                .unwrap();
        assert!(job.display().ends_with(token));
        for value in ["client-only-secret", "end-user-code", &verifier] {
            assert!(!format!("{job:?}").contains(value));
            assert!(!serde_json::to_string(&a).unwrap().contains(value));
        }
        let config = std::str::from_utf8(&job.input).unwrap();
        assert!(config.contains("code=end-user-code"));
        assert_eq!(config.contains("code_verifier="), provider != "Bitbucket Cloud");
    }
}

#[test]
fn loopback_callback_matches_request_and_state() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let runner = Runner::new(std::env::temp_dir(), Default::default());
    let cancel = runner.cancel.clone();
    let task = std::thread::spawn(move || wait_callback(&listener, "one-use-state", &runner));
    for (state, response) in [("invalid", "400"), ("one-use-state", "200")] {
        let mut c = TcpStream::connect(addr).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        write!(c, "GET /gitaa/oauth?code=a%2Bb&state={state} HTTP/1.1\r\nHost: {SOCKET}\r\n\r\n")
            .unwrap();
        let mut body = String::new();
        c.read_to_string(&mut body).unwrap();
        assert!(body.starts_with(&format!("HTTP/1.1 {response}")));
        assert!(!body.contains(state));
    }
    assert_eq!(task.join().unwrap().unwrap(), "a+b");
    cancel.stop();
    assert!(query_code("/gitaa/oauth?state=a&code=b&state=c", "a").is_none());
    assert!(query_code("/gitaa/oauth?error=denied&state=a", "a").unwrap().is_err());
}

#[test]
fn callback_reads_fragmented_browser_requests() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut c = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let (stream, _) = listener.accept().unwrap();
    // A nonblocking listener can pass its flags to the accepted socket on Darwin.
    stream.set_nonblocking(true).unwrap();
    write!(c, "GET /gitaa/oauth?code=sample&state=ok HTTP/1.1\r\nHos").unwrap();
    let task = std::thread::spawn(move || connection(stream, "ok"));
    std::thread::sleep(Duration::from_millis(45));
    write!(c, "t: {SOCKET}\r\n\r\n").unwrap();
    let mut body = String::new();
    c.read_to_string(&mut body).unwrap();
    assert!(body.starts_with("HTTP/1.1 200 OK"));
    assert_eq!(task.join().unwrap().unwrap().unwrap(), "sample");
}

#[test]
fn rotated_tokens_replace_the_old_refresh_grant() {
    let update =
        Token::parse(br#"{"access_token":"a","refresh_token":"r2","expires_in":"3600"}"#, "s", "r1")
            .unwrap();
    assert_eq!(update.refresh, "r2");
    assert!(update.expires_at > now() + 3500);
    let updated: Token = serde_json::from_str(&update.pack().unwrap()).unwrap();
    let kept =
        Token::parse(br#"{"access_token":"b"}"#, &updated.client_secret, &updated.refresh).unwrap();
    assert_eq!(kept.refresh, "r2");
    assert!(Token::parse(br#"{"error":"invalid_grant"}"#, "secret", "r2").is_err());
}
