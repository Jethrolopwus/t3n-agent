//! Shared utilities used by both analyze.rs and summarize.rs.

use crate::host::interfaces::{http as http_iface, kv_store, logging};
use crate::host::tenant::tenant_context;
use alloc::{format, string::String, vec, vec::Vec};
use serde_json::{json, Value};

const OPENAI_BASE: &str = "https://api.openai.com/v1";
const OPENAI_MODEL: &str = "gpt-4o-mini"; // cost-effective, fast enough for TEE

/// Reads the OpenAI API key from the tenant's secrets KV map.
///
/// The map path is built at runtime from `tenant_context::tenant_did()`
/// — the host enforces the z:<tid>: prefix, so no other tenant can read it.
pub fn get_openai_api_key() -> Result<String, String> {
    let tid = tenant_context::tenant_did();
    let map_name = format!("z:{}:secrets", hex::encode(&tid));

    let _ = logging::info(&format!("reading openai_api_key from {map_name}"));

    let bytes = kv_store::get(&map_name, b"openai_api_key")
        .map_err(|e| format!("kv read error: {e}"))?
        .ok_or_else(|| {
            "openai_api_key not found in z:<tid>:secrets — \
             seed it via the tenant SDK before invoking this contract"
                .to_string()
        })?;

    String::from_utf8(bytes).map_err(|e| format!("api key encoding error: {e}"))
}

/// Stores a processed result in the tenant's document-store KV map.
/// Key is caller-supplied (e.g. a document hash or UUID).
pub fn store_result(key: &str, value: &[u8]) -> Result<(), String> {
    let tid = tenant_context::tenant_did();
    let map_name = format!("z:{}:document-store", hex::encode(&tid));
    kv_store::set(&map_name, key.as_bytes(), value)
        .map_err(|e| format!("kv write error: {e}"))
}

/// Sends a chat completion request to OpenAI and returns the assistant message text.
pub fn openai_chat(
    api_key: &str,
    system_prompt: &str,
    user_message: &str,
) -> Result<String, String> {
    let body = json!({
        "model": OPENAI_MODEL,
        "messages": [
            { "role": "system", "content": system_prompt },
            { "role": "user",   "content": user_message }
        ],
        "temperature": 0.2,   // lower = more deterministic for structured extraction
        "max_tokens": 1500
    });

    let payload = serde_json::to_vec(&body).map_err(|e| format!("json serialize: {e}"))?;

    let resp = http_iface::call(&http_iface::Request {
        method: http_iface::Verb::Post,
        url: format!("{OPENAI_BASE}/chat/completions"),
        headers: Some(vec![
            ("Content-Type".to_string(), "application/json".to_string()),
            ("Authorization".to_string(), format!("Bearer {api_key}")),
        ]),
        payload: Some(payload),
    })
    .map_err(|e| format!("openai http call failed: {e}"))?;

    if resp.code != 200 {
        let body_str = String::from_utf8_lossy(&resp.payload);
        return Err(format!("OpenAI API error HTTP {}: {body_str}", resp.code));
    }

    let response: Value =
        serde_json::from_slice(&resp.payload).map_err(|e| format!("response parse: {e}"))?;

    let content = response["choices"][0]["message"]["content"]
        .as_str()
        .ok_or_else(|| format!("unexpected OpenAI response shape: {response}"))?
        .to_string();

    let _ = logging::info("openai_chat: response received");
    Ok(content)
}

/// Parses a JSON string that may be wrapped in a markdown code block
/// (OpenAI sometimes wraps its JSON output in ```json ... ```).
pub fn parse_llm_json(raw: &str) -> Result<Value, String> {
    let cleaned = raw
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();
    serde_json::from_str(cleaned).map_err(|e| format!("llm json parse: {e} — raw: {raw}"))
}

/// Counts words in a text string.
pub fn word_count(text: &str) -> usize {
    text.split_whitespace().count()
}
