//! z-enterprise-doc-agent v0.1.0 — Secure Document Processing Agent
//!
//! Processes enterprise documents (contracts, invoices, HR data) entirely
//! inside a confidential-compute TEE enclave using OpenAI's API.
//!
//! # Exported functions
//!   - `analyze-document`   — entity extraction, risk detection, PII redaction
//!   - `summarize-document` — structured document summarization
//!
//! # Security model
//! The OpenAI API key is never in the contract source code. It is read at
//! runtime from the tenant's `secrets` KV map (`openai_api_key`), seeded by
//! the TypeScript tenant SDK before the contract first runs. All processing
//! happens inside the TEE — document plaintext never reaches the caller.
//!
//! # Setup (run once, via TypeScript SDK)
//! ```
//! await tenant.maps.set({ map_name: "secrets", key: "openai_api_key", value: <key bytes> });
//! ```

#![warn(clippy::style)]
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

extern crate alloc;

pub const CONTRACT_VERSION: &str = "0.1.0";

wit_bindgen::generate!({
    world: "enterprise-doc-agent",
    path: "wit",
    additional_derives: [
        serde::Deserialize,
        serde::Serialize,
    ],
    generate_all,
});

mod analyze;
mod summarize;
mod shared;

struct Component;

#[cfg(target_arch = "wasm32")]
impl exports::z::enterprise_doc_agent::contracts::Guest for Component {
    fn analyze_document(
        req: exports::z::enterprise_doc_agent::contracts::GenericInput,
    ) -> Result<alloc::vec::Vec<u8>, alloc::string::String> {
        let input = req.input.ok_or("analyze-document: missing input")?;
        analyze::analyze_document(&input)
    }

    fn summarize_document(
        req: exports::z::enterprise_doc_agent::contracts::GenericInput,
    ) -> Result<alloc::vec::Vec<u8>, alloc::string::String> {
        let input = req.input.ok_or("summarize-document: missing input")?;
        summarize::summarize_document(&input)
    }
}

#[cfg(target_arch = "wasm32")]
export!(Component);

// ─── Tests (run natively, not in WASM) ────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::CONTRACT_VERSION;

    #[test]
    fn contract_version_is_semver() {
        let parts: Vec<&str> = CONTRACT_VERSION.split('.').collect();
        assert_eq!(parts.len(), 3, "version must be MAJOR.MINOR.PATCH");
        for part in &parts {
            part.parse::<u32>().expect("each version component must be numeric");
        }
    }
}
