use super::*;

#[test]
fn default_format_handles_empty_scope_and_ignores_unrequested_body() {
    let cfg = Settings::default();
    assert_eq!(cfg.format(), DEFAULT_FORMAT);
    assert_eq!(
        cfg.message(r#"{"type":"fix","scope":"","summary":"修复 {scope} 字段","body":"不使用"}"#)
            .unwrap(),
        "fix: 修复 {scope} 字段"
    );
    assert_eq!(
        cfg.message("```json\n{\"type\":\"feat\",\"scope\":\"ui\",\"summary\":\"添加生成按钮\"}\n```")
            .unwrap(),
        "feat(ui): 添加生成按钮"
    );
    assert_eq!(cfg.message("fix(ui): 修复按钮\n\n多余的正文").unwrap(), "fix(ui): 修复按钮");
    for output in
        ["", "```\n```", "not json", "{}", r#"{"summary":"x"}"#, r#"{"type":"fix","summary":"a\nb"}"#]
    {
        assert!(cfg.message(output).is_err(), "{output:?}");
    }
}

#[test]
fn fixed_and_natural_templates_are_independent() {
    let mut cfg = Settings {
        model: "demo".into(),
        template: "[{type}] {summary}\n\n{body}".into(),
        prompt: "Write in English".into(),
        has_key: true,
        ..Default::default()
    };
    let output = r#"{"type":"fix","summary":"提交说明","body":"原因\n结果"}"#;
    cfg.validate().unwrap();
    assert_eq!(cfg.message(output).unwrap(), "[fix] 提交说明\n\n原因\n结果");
    assert_eq!(cfg.message("fix: 提交说明\n\n原因\n结果").unwrap(), "[fix] 提交说明\n\n原因\n结果");
    assert!(!cfg.instructions().contains("Write in English"));
    for bad in ["{other}", "type", "{type", "{type}}", "{{type}}", "}{type}"] {
        cfg.template = bad.into();
        assert!(cfg.validate().is_err(), "{bad}");
    }
    cfg.natural = true;
    cfg.validate().unwrap();
    assert!(cfg.instructions().contains("Write in English"));
    assert_eq!(cfg.message("  Update API\n\nDetails\n").unwrap(), "Update API\n\nDetails");
    cfg.prompt.clear();
    assert!(cfg.instructions().contains(DEFAULT_PROMPT));
}

#[test]
fn endpoint_defaults_and_local_exceptions_are_explicit() {
    let mut cfg = Settings { model: "demo".into(), ..Default::default() };
    for (p, endpoint) in [
        (Provider::Chat, "https://api.openai.com/v1/chat/completions"),
        (Provider::Responses, "https://api.openai.com/v1/responses"),
        (Provider::Anthropic, "https://api.anthropic.com/v1/messages"),
        (
            Provider::Gemini,
            "https://generativelanguage.googleapis.com/v1beta/models/demo:generateContent",
        ),
    ] {
        cfg.provider = p;
        assert_eq!(cfg.endpoint().unwrap().as_str(), endpoint);
        assert!(cfg.validate().is_err());
    }
    cfg.provider = Provider::Chat;
    for base in ["http://127.0.0.1:11434/v1/", "http://[::1]/v1", "http://localhost:9999/v1"] {
        cfg.base_url = base.into();
        cfg.validate().unwrap();
        assert!(cfg.endpoint().unwrap().as_str().ends_with("/v1/chat/completions"));
    }
    cfg.has_key = true;
    for bad in [
        "http://localhost.example.com",
        "http://192.168.1.5",
        "http://[::2]",
        "https://user:key@example.invalid",
        "https://example.invalid/?key=secret",
        "https://example.invalid/#fragment",
        "file:///tmp/file",
        "http://localhost@remote.invalid",
    ] {
        cfg.base_url = bad.into();
        assert!(cfg.validate().is_err(), "{bad}");
    }
}

#[test]
fn existing_settings_are_compatible_and_no_api_key_is_serialized() {
    let old: crate::config::Config = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
    assert_eq!(old.ai, Settings::default());
    let supplied: Settings = serde_json::from_str(r#"{"api_key":"test-value","model":"m"}"#).unwrap();
    assert!(!supplied.has_key);
    assert!(!serde_json::to_string(&supplied).unwrap().contains("test-value"));
}
