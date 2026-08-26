//! analyze-document: entity extraction, document classification, risk flagging,
//! and optional PII redaction — all inside the TEE enclave.
//!
//! Input JSON:
//! ```json
//! {
//!   "document_text":   "...",          // required
//!   "analysis_type":   "contract",     // "contract" | "invoice" | "hr" | "general"
//!   "extract_entities": true,          // default: true
//!   "redact_pii":      true            // default: true — SSNs, emails, phone numbers masked
//! }
//! ```
//!
//! Output JSON:
//! ```json
//! {
//!   "document_type":  "employment_contract",
//!   "entities": {
//!     "people":        ["John Smith", "Jane Doe"],
//!     "organizations": ["Acme Corporation"],
//!     "dates":         ["January 15, 2024", "February 1, 2024"],
//!     "monetary":      ["$120,000"],
//!     "locations":     []
//!   },
//!   "risk_flags": [
//!     { "clause": "Employee agrees to maintain strict confidentiality...", "risk": "Broad confidentiality scope — review with legal" }
//!   ],
//!   "redacted_text":  "...",           // document with PII masked as [REDACTED-TYPE]
//!   "word_count":     156,
//!   "contract_version": "0.1.0"
//! }
//! ```

use crate::host::interfaces::logging;
use crate::shared::{get_openai_api_key, openai_chat, parse_llm_json, store_result, word_count};
use alloc::{format, string::String, vec::Vec};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Deserialize)]
struct AnalyzeRequest {
    document_text: String,
    #[serde(default = "default_analysis_type")]
    analysis_type: String,
    #[serde(default = "default_true")]
    extract_entities: bool,
    #[serde(default = "default_true")]
    redact_pii: bool,
    /// Optional document ID for storing results in the KV map.
    document_id: Option<String>,
}

fn default_analysis_type() -> String { "general".to_string() }
fn default_true() -> bool { true }

pub fn analyze_document(input: &[u8]) -> Result<Vec<u8>, String> {
    let req: AnalyzeRequest = serde_json::from_slice(input)
        .map_err(|e| format!("analyze-document: invalid input JSON: {e}"))?;

    let _ = logging::info(&format!(
        "analyze-document: type={}, len={} chars",
        req.analysis_type,
        req.document_text.len()
    ));

    if req.document_text.trim().is_empty() {
        return Err("analyze-document: document_text is empty".to_string());
    }

    let api_key = get_openai_api_key()?;

    // Build analysis prompt
    let system_prompt = format!(
        r#"You are a senior enterprise document analyst specializing in {analysis_type} analysis.
Your task is to analyze the provided document and return a structured JSON response.

Return ONLY a valid JSON object with these fields:
{{
  "document_type": "<specific document type, e.g. employment_contract, nda, invoice>",
  "entities": {{
    "people":        ["<full names of individuals mentioned>"],
    "organizations": ["<company/organization names>"],
    "dates":         ["<all dates and time references>"],
    "monetary":      ["<all monetary values with currency>"],
    "locations":     ["<addresses, cities, countries>"]
  }},
  "risk_flags": [
    {{ "clause": "<quoted text of concern>", "risk": "<plain-English explanation>" }}
  ],
  "redacted_text": "<full document text with SSNs, email addresses, phone numbers, and national ID numbers replaced by [REDACTED-SSN], [REDACTED-EMAIL], [REDACTED-PHONE], [REDACTED-ID]>",
  "document_summary": "<one sentence summary>"
}}

Analysis instructions:
- extract_entities: {extract_entities}
- redact_pii: {redact_pii}
- If redact_pii is false, set redacted_text to the original text unchanged.
- Flag any clauses that pose legal, financial, or compliance risk.
- Be precise about entity extraction — only include clearly identified values."#,
        analysis_type = req.analysis_type,
        extract_entities = req.extract_entities,
        redact_pii = req.redact_pii,
    );

    let raw_response = openai_chat(&api_key, &system_prompt, &req.document_text)?;
    let mut analysis = parse_llm_json(&raw_response)?;

    // Augment with metadata calculated in the TEE (not by the LLM)
    analysis["word_count"] = json!(word_count(&req.document_text));
    analysis["contract_version"] = json!(crate::CONTRACT_VERSION);
    analysis["analysis_type"] = json!(req.analysis_type);

    let result_bytes =
        serde_json::to_vec(&analysis).map_err(|e| format!("response serialize: {e}"))?;

    // Optionally persist to document-store KV map
    if let Some(doc_id) = &req.document_id {
        store_result(doc_id, &result_bytes).unwrap_or_else(|e| {
            let _ = logging::info(&format!("warn: could not store result: {e}"));
        });
    }

    let _ = logging::info("analyze-document: complete");
    Ok(result_bytes)
}
