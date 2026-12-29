use super::{Provider, Settings, local};
use crate::{
    Result,
    runner::{Job, Runner},
};
use serde_json::{Value, json};

impl Settings {
    fn body(&self, diff: &str) -> Value {
        let system = self.instructions();
        match self.provider {
            Provider::Chat => json!({
                "model":self.model,
                "messages":[{"role":"system","content":system},{"role":"user","content":diff}]
            }),
            Provider::Responses => json!({
                "model":self.model,"instructions":system,"input":diff,"store":false
            }),
            Provider::Anthropic => json!({
                "model":self.model,"system":system,"max_tokens":2048,
                "messages":[{"role":"user","content":diff}]
            }),
            Provider::Gemini => json!({
                "systemInstruction":{"parts":[{"text":system}]},
                "contents":[{"role":"user","parts":[{"text":diff}]}]
            }),
        }
    }

    fn decode(&self, data: &Value) -> Result<String> {
        let output: String = match self.provider {
            Provider::Chat => {
                let choice = &data["choices"][0];
                if matches!(choice["finish_reason"].as_str(), Some("length" | "content_filter")) {
                    return Err("模型未能完整生成提交说明。".into());
                }
                choice["message"]["content"].as_str().unwrap_or_default().into()
            }
            Provider::Responses => {
                if matches!(data["status"].as_str(), Some("incomplete" | "failed" | "cancelled")) {
                    return Err("模型未能完整生成提交说明。".into());
                }
                data["output"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|item| item["type"] == "message")
                    .flat_map(|item| item["content"].as_array().into_iter().flatten())
                    .filter(|part| part["type"] == "output_text")
                    .filter_map(|part| part["text"].as_str())
                    .collect()
            }
            Provider::Anthropic => {
                if matches!(data["stop_reason"].as_str(), Some("max_tokens" | "refusal")) {
                    return Err("模型未能完整生成提交说明。".into());
                }
                data["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|part| part["type"] == "text")
                    .filter_map(|part| part["text"].as_str())
                    .collect()
            }
            Provider::Gemini => {
                let candidate = &data["candidates"][0];
                if candidate["finishReason"].as_str().is_some_and(|v| v != "STOP") {
                    return Err("模型未能完整生成提交说明。".into());
                }
                candidate["content"]["parts"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|part| part["thought"] != true)
                    .filter_map(|part| part["text"].as_str())
                    .collect()
            }
        };
        self.message(&output)
    }
}

fn http_error(code: u16) -> String {
    let detail = match code {
        400 | 413 | 422 => "请检查模型名与输入长度，暂存差异可能超过服务限制。",
        401 | 403 => "请检查 API Key 和模型访问权限。",
        404 => "请检查接口类型、服务地址和模型名。",
        429 => "请求过于频繁或额度不足。",
        500..=599 => "模型服务暂时不可用。",
        _ => "请检查模型服务配置。",
    };
    format!("模型请求失败（HTTP {code}）。{detail}")
}

pub fn generate(r: &Runner, key: &str, diff: &str) -> Result<String> {
    let settings = &r.config.ai;
    settings.validate()?;
    let url = settings.endpoint()?;
    if key.contains(char::is_control) || (key.is_empty() && !local(&url)) {
        return Err("请检查模型服务的 API Key。".into());
    }
    // Keep credentials and the staged patch out of argv and command history.
    // Curl must never follow redirects carrying provider-specific auth headers.
    let mut job = Job::new(
        "/usr/bin/curl",
        [
            "-q",
            "--silent",
            "--globoff",
            "--connect-timeout",
            "10",
            "--max-time",
            "90",
            "--proto",
            if local(&url) { "=http,https" } else { "=https" },
            "--header",
            "Content-Type: application/json",
            "--write-out",
            "\n%{http_code}",
        ],
    )
    .with_limit(2 * 1024 * 1024);
    if local(&url) {
        job = job.args(["--noproxy", "*"]);
    }
    if settings.provider == Provider::Anthropic {
        job = job.args(["--header", "anthropic-version: 2023-06-01"]);
    }
    let body = settings.body(diff).to_string();
    if key.is_empty() {
        job = job.args(["--data-binary", "@-"]).input(body.into_bytes());
    } else {
        let auth = match settings.provider {
            Provider::Chat | Provider::Responses => "Authorization: Bearer",
            Provider::Anthropic => "x-api-key:",
            Provider::Gemini => "x-goog-api-key:",
        };
        let cfg = authenticated_input(r, &format!("{auth} {key}"), &body)?;
        job = job.args(["--config", "-"]).input(cfg);
    }
    let result = r.execute(job.args(["--", url.as_str()])).map_err(|_| {
        if r.cancel.stopped() {
            "已取消"
        } else {
            "无法连接模型服务，请检查地址、网络和超时设置。"
        }
    })?;
    if result.truncated {
        return Err("模型回复过长，未写入提交说明。".into());
    }
    // Do not include server responses in errors. Some servers echo prompts or credentials.
    let response = std::str::from_utf8(&result.stdout).map_err(|_| "模型服务响应无效。")?;
    let (body, code) = response.rsplit_once('\n').ok_or("模型服务响应无效。")?;
    let code = code.parse::<u16>().ok().ok_or("模型服务没有返回 HTTP 状态码。")?;
    if !(200..300).contains(&code) {
        return Err(http_error(code));
    }
    let data = serde_json::from_str(body).map_err(|_| "模型服务未返回 JSON，请检查接口类型和地址。")?;
    settings.decode(&data)
}

fn authenticated_input(r: &Runner, header: &str, body: &str) -> Result<Vec<u8>> {
    // curl 8.2+ caps config lines at 10 MB. Repeated --json values concatenate
    // without a separator, even when the split is in a string or escape.
    // Older macOS versions without --json predate the line limit.
    const CHUNK: usize = 4 * 1024 * 1024;
    let split = body.len() > CHUNK
        && r.text(Job::new("/usr/bin/curl", ["-q", "--help", "all"]))?.contains("--json ");
    let mut cfg = format!("header = {}\n", json!(header)).into_bytes();
    for chunk in body.as_bytes().chunks(if split { CHUNK } else { body.len() }) {
        cfg.extend_from_slice(if split { b"json = \"" } else { b"data-raw = \"" });
        for (i, &byte) in chunk.iter().enumerate() {
            match byte {
                // A leading @ tells --json to read a file. Encode it as JSON data instead.
                b'@' if i == 0 => cfg.extend_from_slice(br"\\u0040"),
                b'\\' | b'"' => cfg.extend_from_slice(&[b'\\', byte]),
                _ => cfg.push(byte),
            }
        }
        cfg.extend_from_slice(b"\"\n");
    }
    Ok(cfg)
}
