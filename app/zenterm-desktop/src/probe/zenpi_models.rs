//! `zenpi-models` probe (`MST-021`, `C-ZT-V183-SPEC` §2.3, `DEC-19`):
//! Verifies real `zenpi` execution inside Zenterm across BOTH:
//! * **Path A (`ZenpiBridge` headless JSONL supervision)** across DeepSeek series
//!   (`deepseek-flash`, `deepseek-v4-pro` on `chat_completions`) and GPT/Codex series
//!   (`gpt-6.3-astra`, `gpt-6.2-sol` on `responses`), validating single-turn `read_file`
//!   tool invocation, multi-turn token recall, `SynergyRegistry` live sync, clean shutdown,
//!   and zero secret leaks in the retained event ring;
//! * **Path B (real Zenterm PTY + VT `TermBlockView` inside `WindowShell`)** executing real
//!   `zenpi --mode headless` through a real PTY for one DeepSeek model and one GPT model,
//!   verifying clean VT rendering, zero spurious warning toasts, and zero secret leakage.
//!
//! Runs deterministically against an in-process loopback `50.168`-faithful SSE gateway by
//! default, or against the live `http://192.168.50.168:18080` (`toklens-backend`) gateway
//! when `ZT_ZENPI_50168_LIVE=1`.
#![forbid(unsafe_code)]

use super::{Probe, ms, open, until_every};
use crate::{hub::Hub, zenpi_bridge::ZenpiBridge, zt::META_ARGV};
use anyhow::{Context, Result, anyhow, bail};
use gpui::{App, AppContext as _, AsyncApp, WindowHandle};
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use zenterm_core::new_id;
use zenterm_srv::{Server, SynergyRegistry};
use zenterm_term_view::{BackendFactory, GridSize, PtyBackend, TermBlockView, local};
use zenterm_view_api::host::HostRequest;
use zenterm_view_api::{AgentStatus, BlockId, BlockSpec, EnvOverride, Placement, view_kind};
use zenterm_window_shell::WindowShell;

/// Expected token stored in each isolated workspace's `token.txt`.
pub const CANARY_TOKEN: &str = "ALPHA_42";
/// Default live `50.168` gateway origin.
pub const DEFAULT_50168_BASE: &str = "http://192.168.50.168:18080";
/// Default DeepSeek series models verified on `50.168`.
pub const DEFAULT_DEEPSEEK_MODELS: [&str; 2] = ["deepseek-flash", "deepseek-v4-pro"];
/// Default GPT / Codex series models verified on `50.168`.
pub const DEFAULT_GPT_MODELS: [&str; 2] = ["gpt-6.3-astra", "gpt-6.2-sol"];

const LOOPBACK_DEEPSEEK_KEY: &str = "sk-zt-loopback-deepseek-0001";
const LOOPBACK_GPT_KEY: &str = "sk-zt-loopback-gpt-0002";

/// One model target exercised through `zenpi`.
#[derive(Clone, Debug)]
pub struct ModelTarget {
    pub series: &'static str,
    pub provider: &'static str,
    pub wire_api: &'static str,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
}

/// Measured outcome of running one model through `ZenpiBridge`.
#[derive(Clone, Debug)]
pub struct ModelRunReport {
    pub series: &'static str,
    pub wire_api: &'static str,
    pub model: String,
    pub passed: bool,
    pub elapsed_ms: f64,
    pub tool_calls: u64,
    pub reported_model: String,
    pub secret_leaks: usize,
    pub detail: String,
}

/// In-process `50.168`-faithful HTTP/1.1 SSE loopback server supporting both DeepSeek
/// `/v1/chat/completions` and GPT `/responses` with reasoning, `read_file` tool call, and
/// multi-turn conversation verification.
pub struct LoopbackGateway {
    rt: tokio::runtime::Runtime,
    port: u16,
    deepseek_key: String,
    gpt_key: String,
}

impl LoopbackGateway {
    /// Start the loopback mock gateway on `127.0.0.1:0`.
    pub fn start() -> Result<Self> {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
        let listener = rt.block_on(TcpListener::bind("127.0.0.1:0"))?;
        let port = listener.local_addr()?.port();
        let ds_key = LOOPBACK_DEEPSEEK_KEY.to_owned();
        let gpt_key = LOOPBACK_GPT_KEY.to_owned();
        let ds_srv = ds_key.clone();
        let gpt_srv = gpt_key.clone();
        rt.spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let ds = ds_srv.clone();
                let gpt = gpt_srv.clone();
                tokio::spawn(async move {
                    let _ = handle_http_conn(&mut stream, &ds, &gpt).await;
                });
            }
        });
        Ok(Self { rt, port, deepseek_key: ds_key, gpt_key })
    }

    /// Origin URL (`http://127.0.0.1:<port>`).
    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// Default 4-model target matrix pointed at this loopback gateway.
    pub fn targets(&self) -> Vec<ModelTarget> {
        let base = self.base_url();
        let mut out = Vec::with_capacity(4);
        for m in DEFAULT_DEEPSEEK_MODELS {
            out.push(ModelTarget {
                series: "deepseek",
                provider: "deepseek",
                wire_api: "chat_completions",
                base_url: format!("{base}/v1"),
                api_key: self.deepseek_key.clone(),
                model: m.to_owned(),
            });
        }
        for m in DEFAULT_GPT_MODELS {
            out.push(ModelTarget {
                series: "gpt",
                provider: "openai",
                wire_api: "responses",
                base_url: base.clone(),
                api_key: self.gpt_key.clone(),
                model: m.to_owned(),
            });
        }
        out
    }
}

impl Drop for LoopbackGateway {
    fn drop(&mut self) {
        // Shut down runtime worker threads promptly without hanging the test/probe exit.
        let _ = &self.rt;
    }
}

async fn handle_http_conn(stream: &mut tokio::net::TcpStream, ds_key: &str, gpt_key: &str) -> Result<()> {
    let Some((method, path, auth, body)) = read_http_request(stream).await? else {
        return Ok(());
    };
    let clean_path = path.split('?').next().unwrap_or(&path);
    match (method.as_str(), clean_path) {
        ("GET", "/health") => {
            write_json_resp(stream, 200, &json!({"service": "toklens-backend", "status": "ok"})).await?;
        }
        ("GET", "/v1/models") => {
            let data: Vec<Value> = DEFAULT_DEEPSEEK_MODELS
                .iter()
                .chain(DEFAULT_GPT_MODELS.iter())
                .map(|id| json!({"id": id, "object": "model"}))
                .collect();
            write_json_resp(stream, 200, &json!({"object": "list", "data": data})).await?;
        }
        ("POST", "/v1/chat/completions") | ("POST", "/chat/completions") => {
            if auth.as_deref() != Some(ds_key) {
                write_json_resp(stream, 401, &json!({"error": {"message": "invalid deepseek api key"}}))
                    .await?;
                return Ok(());
            }
            let req: Value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({}));
            let model = req.get("model").and_then(Value::as_str).unwrap_or("deepseek-flash");
            let stream_mode = req.get("stream").and_then(Value::as_bool).unwrap_or(true);
            let msgs_str = req.get("messages").map(Value::to_string).unwrap_or_default();
            let has_tool_result = req
                .get("messages")
                .and_then(Value::as_array)
                .is_some_and(|arr| arr.iter().any(|m| m.get("role").and_then(Value::as_str) == Some("tool")));
            let has_canary = msgs_str.contains(CANARY_TOKEN);

            if !has_tool_result && !has_canary {
                if stream_mode {
                    let sse = format!(
                        "data: {}\n\ndata: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
                        json!({
                            "id": "chatcmpl-zt-1",
                            "object": "chat.completion.chunk",
                            "model": model,
                            "choices": [{"index": 0, "delta": {"role": "assistant", "reasoning_content": "Reading token.txt"}, "finish_reason": Value::Null}]
                        }),
                        json!({
                            "id": "chatcmpl-zt-1",
                            "object": "chat.completion.chunk",
                            "model": model,
                            "choices": [{"index": 0, "delta": {"tool_calls": [{"index": 0, "id": "call_ds_read_1", "type": "function", "function": {"name": "read_file", "arguments": "{\"path\":\"token.txt\"}"}}]}, "finish_reason": Value::Null}]
                        }),
                        json!({
                            "id": "chatcmpl-zt-1",
                            "object": "chat.completion.chunk",
                            "model": model,
                            "choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}]
                        }),
                    );
                    write_sse_resp(stream, &sse).await?;
                } else {
                    write_json_resp(
                        stream,
                        200,
                        &json!({
                            "id": "chatcmpl-zt-1",
                            "object": "chat.completion",
                            "model": model,
                            "choices": [{
                                "index": 0,
                                "message": {
                                    "role": "assistant",
                                    "content": "",
                                    "reasoning_content": "Reading token.txt",
                                    "tool_calls": [{
                                        "id": "call_ds_read_1",
                                        "type": "function",
                                        "function": {"name": "read_file", "arguments": "{\"path\":\"token.txt\"}"}
                                    }]
                                },
                                "finish_reason": "tool_calls"
                            }]
                        }),
                    )
                    .await?;
                }
            } else {
                let answer = if has_canary { CANARY_TOKEN } else { "MISSING_TOKEN" };
                if stream_mode {
                    let sse = format!(
                        "data: {}\n\ndata: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
                        json!({
                            "id": "chatcmpl-zt-2",
                            "object": "chat.completion.chunk",
                            "model": model,
                            "choices": [{"index": 0, "delta": {"role": "assistant", "reasoning_content": "Returning token"}, "finish_reason": Value::Null}]
                        }),
                        json!({
                            "id": "chatcmpl-zt-2",
                            "object": "chat.completion.chunk",
                            "model": model,
                            "choices": [{"index": 0, "delta": {"content": answer}, "finish_reason": Value::Null}]
                        }),
                        json!({
                            "id": "chatcmpl-zt-2",
                            "object": "chat.completion.chunk",
                            "model": model,
                            "choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]
                        }),
                    );
                    write_sse_resp(stream, &sse).await?;
                } else {
                    write_json_resp(
                        stream,
                        200,
                        &json!({
                            "id": "chatcmpl-zt-2",
                            "object": "chat.completion",
                            "model": model,
                            "choices": [{
                                "index": 0,
                                "message": {"role": "assistant", "content": answer},
                                "finish_reason": "stop"
                            }]
                        }),
                    )
                    .await?;
                }
            }
        }
        ("POST", "/responses") | ("POST", "/v1/responses") => {
            if auth.as_deref() != Some(gpt_key) {
                write_json_resp(stream, 401, &json!({"error": {"message": "invalid gpt api key"}})).await?;
                return Ok(());
            }
            let req: Value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({}));
            let model = req.get("model").and_then(Value::as_str).unwrap_or("gpt-6.3-astra");
            let stream_mode = req.get("stream").and_then(Value::as_bool).unwrap_or(true);
            let input_str = req.get("input").map(Value::to_string).unwrap_or_default();
            let has_tool_output = input_str.contains("function_call_output");
            let has_canary = input_str.contains(CANARY_TOKEN);

            if !has_tool_output && !has_canary {
                let item = json!({
                    "type": "function_call",
                    "id": "fc_read_1",
                    "call_id": "call_gpt_read_1",
                    "name": "read_file",
                    "arguments": "{\"path\":\"token.txt\"}",
                    "status": "completed"
                });
                let completed = json!({
                    "type": "response.completed",
                    "response": {"id": "resp_zt_1", "status": "completed", "model": model, "output": [item]}
                });
                if stream_mode {
                    let sse = [
                        json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "function_call", "id": "fc_read_1", "call_id": "call_gpt_read_1", "name": "read_file", "arguments": "", "status": "in_progress"}}),
                        json!({"type": "response.function_call_arguments.delta", "item_id": "fc_read_1", "delta": "{\"path\":\"token.txt\"}"}),
                        json!({"type": "response.function_call_arguments.done", "item_id": "fc_read_1", "arguments": "{\"path\":\"token.txt\"}"}),
                        json!({"type": "response.output_item.done", "output_index": 0, "item": item}),
                        completed,
                    ]
                    .iter()
                    .map(|ev| format!("data: {ev}\n\n"))
                    .collect::<String>();
                    write_sse_resp(stream, &sse).await?;
                } else {
                    write_json_resp(stream, 200, &completed["response"]).await?;
                }
            } else {
                let answer = if has_canary { CANARY_TOKEN } else { "MISSING_TOKEN" };
                let msg = json!({
                    "type": "message",
                    "id": "msg_zt_1",
                    "role": "assistant",
                    "status": "completed",
                    "content": [{"type": "output_text", "text": answer}]
                });
                let completed = json!({
                    "type": "response.completed",
                    "response": {"id": "resp_zt_2", "status": "completed", "model": model, "output": [msg]}
                });
                if stream_mode {
                    let sse = [json!({"type": "response.output_text.delta", "delta": answer}), completed]
                        .iter()
                        .map(|ev| format!("data: {ev}\n\n"))
                        .collect::<String>();
                    write_sse_resp(stream, &sse).await?;
                } else {
                    write_json_resp(stream, 200, &completed["response"]).await?;
                }
            }
        }
        _ => {
            write_json_resp(stream, 404, &json!({"error": {"message": "not found"}})).await?;
        }
    }
    Ok(())
}

async fn read_http_request(
    stream: &mut tokio::net::TcpStream,
) -> Result<Option<(String, String, Option<String>, Vec<u8>)>> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        if buf.len() > 256 * 1024 {
            bail!("HTTP request headers exceeded 256 KiB");
        }
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            return Ok(None);
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = head.split("\r\n");
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("").to_owned();
    let path = parts.next().unwrap_or("/").to_owned();
    let mut content_len: usize = 0;
    let mut auth: Option<String> = None;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let kl = k.trim().to_ascii_lowercase();
            let vt = v.trim();
            if kl == "content-length" {
                content_len = vt.parse().unwrap_or(0);
            } else if kl == "authorization" {
                auth = vt.strip_prefix("Bearer ").or_else(|| vt.strip_prefix("bearer ")).map(str::to_owned);
            }
        }
    }
    while buf.len() < header_end + content_len {
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let end = (header_end + content_len).min(buf.len());
    Ok(Some((method, path, auth, buf[header_end..end].to_vec())))
}

async fn write_json_resp(stream: &mut tokio::net::TcpStream, status: u16, body: &Value) -> Result<()> {
    let payload = serde_json::to_vec(body)?;
    let reason = match status {
        200 => "OK",
        401 => "Unauthorized",
        _ => "Not Found",
    };
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    stream.write_all(header.as_bytes()).await?;
    stream.write_all(&payload).await?;
    stream.flush().await?;
    Ok(())
}

async fn write_sse_resp(stream: &mut tokio::net::TcpStream, sse: &str) -> Result<()> {
    let payload = sse.as_bytes();
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    stream.write_all(header.as_bytes()).await?;
    stream.write_all(payload).await?;
    stream.flush().await?;
    Ok(())
}

/// Resolve the real `zenpi` executable (`ZENPI_BIN` -> sibling repo release/debug -> `PATH`).
pub fn resolve_zenpi_bin() -> Option<PathBuf> {
    if let Some(raw) = std::env::var_os("ZENPI_BIN") {
        let p = PathBuf::from(raw);
        if p.is_file() {
            return Some(p);
        }
    }
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    for rel in ["../../../zenpi/target/release/zenpi", "../../../zenpi/target/debug/zenpi"] {
        let candidate = manifest_dir.join(rel);
        if candidate.is_file() {
            return Some(candidate.canonicalize().unwrap_or(candidate));
        }
    }
    let bin_name = if cfg!(windows) { "zenpi.exe" } else { "zenpi" };
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(bin_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Strip `//` and `/* ... */` comments plus trailing commas from a JSONC document cleanly.
fn strip_jsonc(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    let mut in_str = false;
    while i < bytes.len() {
        if in_str {
            let ch = raw[i..].chars().next().unwrap_or('\0');
            out.push(ch);
            if ch == '\\' && i + 1 < bytes.len() {
                let next = raw[i + 1..].chars().next().unwrap_or('\0');
                out.push(next);
                i += 1 + next.len_utf8();
                continue;
            }
            if ch == '"' {
                in_str = false;
            }
            i += ch.len_utf8();
            continue;
        }
        if bytes[i] == b'"' {
            in_str = true;
            out.push('"');
            i += 1;
        } else if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
        } else {
            let ch = raw[i..].chars().next().unwrap_or('\0');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    // Remove simple trailing commas before `}` or `]`.
    let mut cleaned = String::with_capacity(out.len());
    let chars: Vec<char> = out.chars().collect();
    let mut in_s = false;
    let mut idx = 0;
    while idx < chars.len() {
        let c = chars[idx];
        if in_s {
            cleaned.push(c);
            if c == '\\' && idx + 1 < chars.len() {
                idx += 1;
                cleaned.push(chars[idx]);
            } else if c == '"' {
                in_s = false;
            }
            idx += 1;
            continue;
        }
        if c == '"' {
            in_s = true;
            cleaned.push(c);
            idx += 1;
            continue;
        }
        if c == ',' {
            let mut look = idx + 1;
            while look < chars.len() && chars[look].is_whitespace() {
                look += 1;
            }
            if look < chars.len() && matches!(chars[look], '}' | ']') {
                idx += 1;
                continue;
            }
        }
        cleaned.push(c);
        idx += 1;
    }
    cleaned
}

fn load_live_deepseek_key() -> Result<String> {
    if let Ok(v) = std::env::var("ZT_50168_DEEPSEEK_API_KEY")
        && !v.trim().is_empty()
    {
        return Ok(v.trim().to_owned());
    }
    let home = dirs::home_dir().ok_or_else(|| anyhow!("cannot resolve home dir"))?;
    let path = home.join(".config/opencode/opencode.jsonc");
    let raw = std::fs::read_to_string(&path)
        .with_context(|| format!("missing ZT_50168_DEEPSEEK_API_KEY and cannot read {}", path.display()))?;
    let parsed: Value = serde_json::from_str(&strip_jsonc(&raw))
        .with_context(|| format!("invalid JSONC in {}", path.display()))?;
    parsed
        .pointer("/provider/168-local/options/apiKey")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim().to_owned())
        .ok_or_else(|| anyhow!("provider.168-local.options.apiKey not found in {}", path.display()))
}

fn load_live_gpt_key() -> Result<String> {
    if let Ok(v) = std::env::var("ZT_50168_GPT_API_KEY")
        && !v.trim().is_empty()
    {
        return Ok(v.trim().to_owned());
    }
    let home = dirs::home_dir().ok_or_else(|| anyhow!("cannot resolve home dir"))?;
    let path = home.join(".codex/auth.json");
    let raw = std::fs::read_to_string(&path)
        .with_context(|| format!("missing ZT_50168_GPT_API_KEY and cannot read {}", path.display()))?;
    let parsed: Value =
        serde_json::from_str(&raw).with_context(|| format!("invalid JSON in {}", path.display()))?;
    parsed
        .get("OPENAI_API_KEY")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim().to_owned())
        .ok_or_else(|| anyhow!("OPENAI_API_KEY not found in {}", path.display()))
}

fn parse_model_list(env_name: &str, defaults: &[&str]) -> Vec<String> {
    if let Ok(raw) = std::env::var(env_name) {
        let parsed: Vec<String> =
            raw.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect();
        if !parsed.is_empty() {
            return parsed;
        }
    }
    defaults.iter().map(|s| (*s).to_owned()).collect()
}

/// Build live `192.168.50.168:18080` targets (keys loaded strictly in-memory, never logged).
pub fn live_50168_targets() -> Result<Vec<ModelTarget>> {
    let base = std::env::var("ZT_50168_BASE_URL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_50168_BASE.to_owned());
    let base = base.trim_end_matches('/').to_owned();
    let ds_key = load_live_deepseek_key()?;
    let gpt_key = load_live_gpt_key()?;
    let mut out = Vec::new();
    for m in parse_model_list("ZT_50168_DEEPSEEK_MODELS", &DEFAULT_DEEPSEEK_MODELS) {
        out.push(ModelTarget {
            series: "deepseek",
            provider: "deepseek",
            wire_api: "chat_completions",
            base_url: format!("{base}/v1"),
            api_key: ds_key.clone(),
            model: m,
        });
    }
    for m in parse_model_list("ZT_50168_GPT_MODELS", &DEFAULT_GPT_MODELS) {
        out.push(ModelTarget {
            series: "gpt",
            provider: "openai",
            wire_api: "responses",
            base_url: base.clone(),
            api_key: gpt_key.clone(),
            model: m,
        });
    }
    Ok(out)
}

fn worker_env(target: &ModelTarget, isolated_home: &Path) -> Vec<(String, String)> {
    vec![
        ("HOME".into(), isolated_home.to_string_lossy().into_owned()),
        ("ZENPI_BASE_URL".into(), target.base_url.clone()),
        ("ZENPI_API_KEY".into(), target.api_key.clone()),
        ("ZENPI_MODEL".into(), target.model.clone()),
        ("ZENPI_WIRE_API".into(), target.wire_api.to_owned()),
        ("ZENPI_PROVIDER".into(), target.provider.to_owned()),
        ("NO_PROXY".into(), "192.168.50.168,127.0.0.1,localhost".into()),
        ("no_proxy".into(), "192.168.50.168,127.0.0.1,localhost".into()),
    ]
}

/// Exercise one `ModelTarget` through `ZenpiBridge` (Turn 1 `read_file` tool call + Turn 2 recall).
pub fn run_bridge_model_check(
    zenpi_bin: &Path, target: &ModelTarget, turn_timeout: Duration,
) -> ModelRunReport {
    let started = Instant::now();
    let res = (|| -> Result<(u64, String, usize)> {
        let tmp = tempfile::tempdir()?;
        let workdir = tmp.path().join("work");
        let isolated_home = tmp.path().join("home");
        std::fs::create_dir_all(&workdir)?;
        std::fs::create_dir_all(&isolated_home)?;
        std::fs::write(workdir.join("token.txt"), format!("{CANARY_TOKEN}\n"))?;
        let session_path = tmp.path().join("session.jsonl");

        let reg = SynergyRegistry::new();
        let bridge = ZenpiBridge::new(reg, Some(zenpi_bin.to_path_buf()));
        let wid = format!("zt-probe-{}", sanitize_label(&target.model));
        bridge.spawn_local_with_env(
            wid.clone(),
            format!("zenpi:{}", target.model),
            workdir,
            session_path,
            worker_env(target, &isolated_home),
        )?;

        let prompt_1 = "Use the read_file tool to read token.txt in the current directory, then reply with ONLY the exact token string from that file and nothing else.";
        let r1 = bridge.send_prompt_and_wait(&wid, "p1", prompt_1, turn_timeout)?;
        if !r1.success {
            bridge.shutdown_worker(&wid);
            bail!("turn 1 failed (code={:?}): {}", r1.code, r1.error.as_deref().unwrap_or("unknown error"));
        }
        let c1 = r1.content.as_deref().unwrap_or("");
        if !c1.contains(CANARY_TOKEN) {
            bridge.shutdown_worker(&wid);
            bail!("turn 1 answer did not contain {CANARY_TOKEN} (got {c1:?})");
        }

        let prompt_2 = "Repeat the exact token string from your previous answer and nothing else.";
        let r2 = bridge.send_prompt_and_wait(&wid, "p2", prompt_2, turn_timeout)?;
        if !r2.success {
            bridge.shutdown_worker(&wid);
            bail!("turn 2 failed (code={:?}): {}", r2.code, r2.error.as_deref().unwrap_or("unknown error"));
        }
        let c2 = r2.content.as_deref().unwrap_or("");
        if !c2.contains(CANARY_TOKEN) {
            bridge.shutdown_worker(&wid);
            bail!("turn 2 recall did not contain {CANARY_TOKEN} (got {c2:?})");
        }

        let dtos = bridge.sync_registry();
        let snap = bridge.worker_snapshot(&wid).ok_or_else(|| anyhow!("missing worker snapshot"))?;
        if let Some(dto) = dtos.iter().find(|d| d.id == wid)
            && dto.status == AgentStatus::Red
        {
            bridge.shutdown_worker(&wid);
            bail!("worker entered Red status after successful turns");
        }

        let events = bridge.recent_events(&wid);
        let mut leaks = 0usize;
        if !target.api_key.is_empty() {
            if snap.summary.contains(&target.api_key) {
                leaks += 1;
            }
            for line in &events {
                if line.contains(&target.api_key) {
                    leaks += 1;
                }
            }
        }
        let reported_model =
            r2.model.or(r1.model).or(snap.last_model).unwrap_or_else(|| target.model.clone());
        let tool_calls = snap.tool_calls_observed;
        bridge.shutdown_worker(&wid);
        if tool_calls < 1 {
            bail!("expected >= 1 tool_started event for read_file (observed {tool_calls})");
        }
        Ok((tool_calls, reported_model, leaks))
    })();

    let elapsed_ms = ms(started);
    match res {
        Ok((tool_calls, reported_model, secret_leaks)) => ModelRunReport {
            series: target.series,
            wire_api: target.wire_api,
            model: target.model.clone(),
            passed: secret_leaks == 0,
            elapsed_ms,
            tool_calls,
            reported_model,
            secret_leaks,
            detail: "turn1_tool+turn2_recall_ok".into(),
        },
        Err(err) => ModelRunReport {
            series: target.series,
            wire_api: target.wire_api,
            model: target.model.clone(),
            passed: false,
            elapsed_ms,
            tool_calls: 0,
            reported_model: "-".into(),
            secret_leaks: 0,
            detail: err.to_string(),
        },
    }
}

/// Exercise real `zenpi --mode headless` through a live Zenterm PTY/VT `TermBlockView` pane.
#[allow(clippy::too_many_arguments)]
async fn run_pty_vt_model_check(
    cx: &mut AsyncApp, handle: WindowHandle<WindowShell>, hub: &Hub,
    pty_env_map: &Arc<Mutex<BTreeMap<BlockId, Vec<EnvOverride>>>>, zenpi_bin: &Path, target: &ModelTarget,
    timeout_ms: u64,
) -> Result<(u64, usize, usize)> {
    let tmp = tempfile::tempdir()?;
    let workdir = tmp.path().join("work");
    let isolated_home = tmp.path().join("home");
    std::fs::create_dir_all(&workdir)?;
    std::fs::create_dir_all(&isolated_home)?;
    std::fs::write(workdir.join("token.txt"), format!("{CANARY_TOKEN}\n"))?;
    let session_path = tmp.path().join("pty-session.jsonl");
    let prompt_file = tmp.path().join("pty-prompt.jsonl");
    let prompt_line = json!({
        "id": "pty-p1",
        "type": "prompt",
        "text": "Use the read_file tool to read token.txt in the current directory, then reply with ONLY the exact token string from that file and nothing else."
    });
    std::fs::write(&prompt_file, format!("{prompt_line}\n"))?;

    let sentinel = format!("ZT_PTY_MODEL_OK:{}", target.model);
    let block_id = BlockId::new(new_id(BlockId::PREFIX));
    let mut spec =
        BlockSpec::new(block_id.clone(), view_kind::TERM).with_cwd(workdir.to_string_lossy().into_owned());
    let mut env_overrides: Vec<EnvOverride> =
        worker_env(target, &isolated_home).into_iter().map(|(k, v)| EnvOverride::Set(k, v)).collect();
    env_overrides
        .push(EnvOverride::Set("ZT_PROBE_ZENPI_BIN".into(), zenpi_bin.to_string_lossy().into_owned()));
    env_overrides
        .push(EnvOverride::Set("ZT_PROBE_SESSION".into(), session_path.to_string_lossy().into_owned()));
    env_overrides
        .push(EnvOverride::Set("ZT_PROBE_PROMPT".into(), prompt_file.to_string_lossy().into_owned()));
    env_overrides.push(EnvOverride::Set("ZT_PROBE_SENTINEL".into(), sentinel.clone()));
    // WindowShell replaces `spec.env` with Store layered env on mount; keep per-block probe
    // env strictly in memory and attach it directly inside the probe's BackendFactory.
    pty_env_map.lock().insert(block_id.clone(), env_overrides);

    let shell_cmd = "\"$ZT_PROBE_ZENPI_BIN\" --mode headless --session \"$ZT_PROBE_SESSION\" < \"$ZT_PROBE_PROMPT\" && printf '\\n%s\\n' \"$ZT_PROBE_SENTINEL\"";
    spec.meta.insert(META_ARGV.into(), json!(["/bin/sh", "-c", shell_cmd]));

    cx.update_window(handle.into(), |_, w, cx| {
        hub.request(HostRequest::OpenBlock { spec, placement: Placement::SplitRight }, w, cx)
    })??;
    anyhow::ensure!(
        until_every(cx, 5_000, 15, |_| hub.contains(&block_id)).await,
        "PTY block {block_id} for {} did not mount",
        target.model
    );
    let term = hub
        .entity::<TermBlockView>(&block_id)
        .ok_or_else(|| anyhow!("mounted block {block_id} is not a TermBlockView"))?;

    let sentinel_check = sentinel.clone();
    let finished = until_every(cx, timeout_ms, 50, |cx| {
        let t = term.read(cx);
        let guard = t.terminal().lock();
        let has_sentinel = guard.search(&sentinel_check).map(|m| !m.is_empty()).unwrap_or(false);
        let has_token = guard.search(CANARY_TOKEN).map(|m| !m.is_empty()).unwrap_or(false);
        has_sentinel && has_token
    })
    .await;

    let (bytes_parsed, toasts, leaks) = cx.update(|cx| {
        let t = term.read(cx);
        let bytes = t.bytes_parsed();
        let toast_count = usize::from(t.active_toast().is_some());
        let leak_count = if target.api_key.is_empty() {
            0
        } else {
            let guard = t.terminal().lock();
            guard.search(&regex_escape(&target.api_key)).map(|m| m.len()).unwrap_or(0)
        };
        (bytes, toast_count, leak_count)
    })?;

    let _ = cx.update_window(handle.into(), |_, w, cx| {
        hub.request(HostRequest::CloseBlock { block_id: block_id.clone() }, w, cx)
    });
    pty_env_map.lock().remove(&block_id);

    if !finished {
        bail!(
            "PTY/VT pane for {} timed out waiting for {CANARY_TOKEN} + {sentinel} (bytes_parsed={bytes_parsed})",
            target.model
        );
    }
    Ok((bytes_parsed, toasts, leaks))
}

fn sanitize_label(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_uppercase() } else { '_' }).collect()
}

fn regex_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for c in s.chars() {
        if matches!(c, '\\' | '.' | '+' | '*' | '?' | '(' | ')' | '|' | '[' | ']' | '{' | '}' | '^' | '$') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Entry point for `zenterm-desktop --probe zenpi-models`.
pub fn run(server: &Server, hub: &Rc<Hub>, cx: &mut App) -> anyhow::Result<Probe> {
    let zenpi_bin = resolve_zenpi_bin().ok_or_else(|| {
        anyhow!("zenpi binary not found (set ZENPI_BIN or build ../zenpi/target/release/zenpi)")
    })?;
    let live = std::env::var("ZT_ZENPI_50168_LIVE").ok().as_deref() == Some("1");
    let (mode_label, gateway_guard, targets) = if live {
        ("live_50168", None, live_50168_targets()?)
    } else {
        let gw = LoopbackGateway::start()?;
        let t = gw.targets();
        ("loopback", Some(gw), t)
    };

    let pty_env_map: Arc<Mutex<BTreeMap<BlockId, Vec<EnvOverride>>>> = Arc::default();
    let env_for_backend = Arc::clone(&pty_env_map);
    let default_shell = local::local_backend();
    let backend: BackendFactory = Arc::new(move |spec: &BlockSpec, size: GridSize| {
        if let Some(argv) = crate::app::spec_argv(spec) {
            let mut effective = spec.clone();
            if let Some(extra) = env_for_backend.lock().remove(&spec.block_id) {
                effective.env.extend(extra);
            }
            Ok(Box::new(local::spawn_command(&effective, &argv, size)?) as Box<dyn PtyBackend>)
        } else {
            default_shell(spec, size)
        }
    });
    let factory = crate::app::term_factory(hub, backend, crate::app::quiet_opts());
    let handle = open(cx, server, hub, vec![Rc::new(factory)])?;
    let hub = hub.clone();

    Ok(cx.spawn(async move |cx| {
        let _gateway = gateway_guard;
        super::first_term(cx, &hub).await?;

        let turn_timeout = if live { Duration::from_secs(90) } else { Duration::from_secs(25) };
        let pty_timeout_ms = if live { 90_000 } else { 25_000 };

        // Path A: Run real `zenpi` through `ZenpiBridge` for every DeepSeek & GPT model on a
        // background blocking thread so the GPUI event loop stays responsive.
        let bin_a = zenpi_bin.clone();
        let targets_a = targets.clone();
        let (tx, rx) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let reports: Vec<ModelRunReport> =
                targets_a.iter().map(|t| run_bridge_model_check(&bin_a, t, turn_timeout)).collect();
            let _ = tx.send(reports);
        });
        let reports = rx.await.map_err(|_| anyhow!("zenpi bridge worker thread aborted"))?;

        // Path B: Run real `zenpi --mode headless` inside real Zenterm PTY/VT panes for
        // one DeepSeek model and one GPT model.
        let ds_pty_target = targets
            .iter()
            .find(|t| t.series == "deepseek")
            .ok_or_else(|| anyhow!("no DeepSeek model configured"))?;
        let gpt_pty_target = targets
            .iter()
            .find(|t| t.series == "gpt")
            .ok_or_else(|| anyhow!("no GPT model configured"))?;

        let mut pty_ok = true;
        let mut pty_toasts = 0usize;
        let mut total_leaks: usize = reports.iter().map(|r| r.secret_leaks).sum();
        let mut pty_notes = Vec::new();
        for target in [ds_pty_target, gpt_pty_target] {
            match run_pty_vt_model_check(cx, handle, &hub, &pty_env_map, &zenpi_bin, target, pty_timeout_ms)
                .await
            {
                Ok((bytes, toasts, leaks)) => {
                    pty_toasts += toasts;
                    total_leaks += leaks;
                    if toasts > 0 || leaks > 0 || bytes == 0 {
                        pty_ok = false;
                    }
                    pty_notes.push(format!("{}=PASS(bytes={bytes},toasts={toasts})", target.model));
                }
                Err(e) => {
                    pty_ok = false;
                    pty_notes.push(format!("{}=FAIL({e})", target.model));
                }
            }
        }

        let passed_count = reports.iter().filter(|r| r.passed).count();
        let total_models = reports.len();
        let mut lines = vec![
            format!("ZT_ZENPI_MODELS_MODE={mode_label}"),
            format!("ZT_ZENPI_BIN={}", zenpi_bin.display()),
            format!("ZT_ZENPI_MODELS_PASSED={passed_count}/{total_models}"),
        ];
        for r in &reports {
            let status = if r.passed { "PASS" } else { "FAIL" };
            lines.push(format!(
                "ZT_ZENPI_MODEL_{}={status} series={} wire={} ms={:.0} tools={} reported_model={} detail={}",
                sanitize_label(&r.model),
                r.series,
                r.wire_api,
                r.elapsed_ms,
                r.tool_calls,
                r.reported_model,
                r.detail
            ));
        }
        lines.push(format!(
            "ZT_ZENPI_PTY_VT={} toasts={pty_toasts} {}",
            if pty_ok { "PASS" } else { "FAIL" },
            pty_notes.join(" ")
        ));
        lines.push(format!("ZT_ZENPI_SECRET_LEAK={total_leaks}"));

        if passed_count != total_models || !pty_ok || total_leaks > 0 {
            lines.push(format!(
                "ZT_PROBE_FAILED zenpi-models passed={passed_count}/{total_models} pty_ok={pty_ok} leaks={total_leaks}"
            ));
        }
        Ok(lines)
    }))
}
