//! summarize-document: generates a structured summary of an enterprise document.
//!
//! Input JSON:
//! ```json
//! {
//!   "document_text": "...",          // required
//!   "max_length":    150,            // target word count for summary (default: 150)
//!   "format":        "bullet_points" // "paragraph" | "bullet_points" | "key_value"
//! }
//! ```
//!
//! Output JSON:
//! ```json
//! {
//!   "summary":      "...",
//!   "key_points":   ["...", "..."],
//!   "action_items": ["Review confidentiality clause with legal"],
//!   "word_count":   156,
//!   "contract_version": "0.1.0"
//! }
//! ```

use crate::host::interfaces::logging;
use crate::shared::{get_openai_api_key, openai_chat, parse_llm_json, store_result, word_count};
use alloc::{format, string::String, vec::Vec};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
struct SummarizeRequest {
    document_text: String,
    #[serde(default = "default_max_length")]
    max_length: u32,
    #[serde(default = "default_format")]
    format: String,
    /// Optional document ID for storing results in the KV map.
    document_id: Option<String>,
}

fn default_max_length() -> u32 { 150 }
fn default_format() -> String { "bullet_points".to_string() }

pub fn summarize_document(input: &[u8]) -> Result<Vec<u8>, String> {
    let req: SummarizeRequest = serde_json::from_slice(input)
        .map_err(|e| format!("summarize-document: invalid input JSON: {e}"))?;

    let _ = logging::info(&format!(
        "summarize-document: format={}, max_length={}, doc_len={} chars",
        req.format,
        req.max_length,
        req.document_text.len()
    ));

    if req.document_text.trim().is_empty() {
        return Err("summarize-document: document_text is empty".to_string());
    }

    if !["paragraph", "bullet_points", "key_value"].contains(&req.format.as_str()) {
        return Err(format!(
            "summarize-document: invalid format '{}'. Use: paragraph | bullet_points | key_value",
            req.format
        ));
    }

    let api_key = get_openai_api_key()?;

    let format_instruction = match req.format.as_str() {
        "paragraph" =>
            "Write the summary as a flowing paragraph.",
        "bullet_points" =>
            "Write the summary as concise bullet points, each starting with '- '.",
        "key_value" =>
            "Write the summary as key-value pairs, one per line, in the format 'Key: Value'.",
        _ => unreachable!(),
    };

    let system_prompt = format!(
        r#"You are an enterprise document summarization assistant.
Summarize the provided document concisely and accurately.

Return ONLY a valid JSON object with these fields:
{{
  "summary":      "<summary of the document in approximately {max_length} words — {format_instruction}>",
  "key_points":   ["<most important point>", "<second point>", "<third point>"],
  "action_items": ["<specific action required, if any>"],
  "document_type": "<brief document type label>"
}}

Rules:
- summary must follow the {format} format instruction.
- key_points: extract 3–5 of the most important facts or clauses.
- action_items: list any follow-up actions required (empty array [] if none).
- Do not invent facts not present in the document."#,
        max_length = req.max_length,
        format_instruction = format_instruction,
        format = req.format,
    );

    let raw_response = openai_chat(&api_key, &system_prompt, &req.document_text)?;
    let mut summary = parse_llm_json(&raw_response)?;

    // Augment with server-side metadata
    summary["word_count"] = json!(word_count(&req.document_text));
    summary["contract_version"] = json!(crate::CONTRACT_VERSION);
    summary["format"] = json!(req.format);

    let result_bytes =
        serde_json::to_vec(&summary).map_err(|e| format!("response serialize: {e}"))?;

    // Optionally persist to document-store KV map
    if let Some(doc_id) = &req.document_id {
        let key = format!("{doc_id}:summary");
        store_result(&key, &result_bytes).unwrap_or_else(|e| {
            let _ = logging::info(&format!("warn: could not store summary: {e}"));
        });
    }

    let _ = logging::info("summarize-document: complete");
    Ok(result_bytes)
}
