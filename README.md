# Secure Document Processing Agent

A Terminal 3 ADK enterprise agent that analyzes and summarizes sensitive enterprise documents — contracts, invoices, HR data — entirely inside a confidential-compute TEE enclave, so document plaintext and API keys never leave the secure enclave.

Built for the [T3N Developer Challenge](https://go.terminal3.io/adk-community).

---

## What it does

Enterprise teams handle sensitive documents constantly: employment contracts with SSNs and salaries, invoices with payment details, NDAs with confidential terms. This agent lets you process those documents through OpenAI's GPT-4o-mini without ever exposing the content to your own infrastructure.

The TEE contract:
- **Extracts entities** — people, organizations, dates, monetary values, locations
- **Flags risk clauses** — broad confidentiality clauses, unusual termination terms, non-standard payment conditions
- **Redacts PII** — SSNs, emails, phone numbers masked as `[REDACTED-TYPE]` before any result leaves the enclave
- **Summarizes documents** — paragraph, bullet-point, or key-value output format

The OpenAI API key lives only in the tenant's encrypted KV map inside T3N. It never appears in any source file or environment variable passed to the enclave.

---

## Project structure

```
t3n-agent/
├── my-t3n-app/                  TypeScript client
│   ├── package.json
│   ├── quickstart.ts            Auth + setup + register + invoke (run once)
│   └── server.ts                Express REST API wrapper (run for ongoing use)
│
└── z-enterprise-doc-agent/      Rust TEE contract
    ├── Cargo.toml
    ├── .cargo/config.toml       Sets wasm32-wasip2 as default build target
    ├── wit/
    │   └── world.wit            WIT interface: exports analyze-document, summarize-document
    └── src/
        ├── lib.rs               Entry point + dispatch
        ├── analyze.rs           Entity extraction, risk flagging, PII redaction
        ├── summarize.rs         Document summarization
        └── shared.rs            KV map access, OpenAI HTTP call, helpers
```

---

## Prerequisites

| Tool | Version | Install |
|------|---------|---------|
| Node.js | ≥ 18 | https://nodejs.org |
| Rust + cargo | stable | `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \| sh` |
| wasm32-wasip2 target | — | `rustup target add wasm32-wasip2` |
| cargo-component | latest | `cargo install cargo-component` |

You also need:
- A **T3N API key** — claim free at https://go.terminal3.io/adk-community
- An **OpenAI API key** — https://platform.openai.com/api-keys

---

## Quick start

### 1. Build the TEE contract

```bash
cd z-enterprise-doc-agent
cargo build --release
# Output: target/wasm32-wasip2/release/z_enterprise_doc_agent.wasm
```

### 2. Install TypeScript dependencies

```bash
cd my-t3n-app
npm install
```

### 3. Run the quickstart (registers contract + runs a sample)

```bash
cd my-t3n-app
export T3N_API_KEY="your-t3n-key-here"
export OPENAI_API_KEY="sk-..."
npx tsx quickstart.ts
```

This will:
1. Authenticate to T3N testnet and print your tenant DID
2. Create `secrets` and `document-store` KV maps
3. Seed your OpenAI key into the secrets map
4. Register the WASM contract (prints `contract_id`)
5. Run a sample employment contract through `analyze-document` and `summarize-document`

### 4. Start the HTTP server (for ongoing use)

After `quickstart.ts` runs successfully, it writes `.agent-config.json` with your contract ID and version. The server picks this up automatically:

```bash
cd my-t3n-app
export T3N_API_KEY="your-t3n-key-here"
npx tsx server.ts
# 🚀  Agent server running on http://localhost:3000
```

Or pass the contract details directly:

```bash
export CONTRACT_ID=123
export CONTRACT_VERSION=0.1.0
npx tsx server.ts
```

---

## API reference

### `POST /analyze`

Analyze a document for entities, risk flags, and redacted text.

**Request:**
```json
{
  "document_text": "EMPLOYMENT CONTRACT\n\nThis agreement...",
  "analysis_type": "contract",
  "extract_entities": true,
  "redact_pii": true,
  "document_id": "doc-001"
}
```

`analysis_type`: `"contract"` | `"invoice"` | `"hr"` | `"general"`

**Response:**
```json
{
  "document_type": "employment_contract",
  "entities": {
    "people":        ["John Smith", "Jane Doe"],
    "organizations": ["Acme Corporation"],
    "dates":         ["January 15, 2024"],
    "monetary":      ["$120,000"],
    "locations":     []
  },
  "risk_flags": [
    {
      "clause": "Employee agrees to maintain strict confidentiality...",
      "risk": "Broad confidentiality scope — review with legal"
    }
  ],
  "redacted_text": "...John Smith [REDACTED-EMAIL] [REDACTED-SSN]...",
  "document_summary": "Employment agreement between Acme Corp and John Smith as Senior Software Engineer.",
  "word_count": 156,
  "contract_version": "0.1.0"
}
```

### `POST /summarize`

Summarize a document.

**Request:**
```json
{
  "document_text": "...",
  "max_length": 150,
  "format": "bullet_points"
}
```

`format`: `"paragraph"` | `"bullet_points"` | `"key_value"`

**Response:**
```json
{
  "summary": "- Employment agreement effective Feb 1, 2024\n- Base salary $120,000/year\n- ...",
  "key_points": ["Senior Software Engineer role", "$120,000 base salary", "30-day notice period"],
  "action_items": ["Review confidentiality clause with legal team"],
  "document_type": "employment_contract",
  "word_count": 156,
  "contract_version": "0.1.0"
}
```

### `GET /health`

```json
{ "status": "ok", "agent": "Secure Document Processing Agent", "version": "0.1.0" }
```

### `GET /status`

```json
{
  "tenant_did": "did:t3n:9f2a...",
  "contract_id": 123,
  "contract_version": "0.1.0",
  "capabilities": ["analyze-document", "summarize-document"]
}
```

---

## Security model

```
Your server / caller
       │
       │  (document text, analysis params)
       ▼
  T3N Node (TEE)
  ┌──────────────────────────────────────────────────┐
  │  z-enterprise-doc-agent.wasm                     │
  │                                                  │
  │  1. Reads openai_api_key from z:<tid>:secrets    │
  │  2. Calls OpenAI API via host:interfaces/http    │
  │  3. Processes response, redacts PII              │
  │  4. Returns only the structured result           │
  └──────────────────────────────────────────────────┘
       │
       │  (structured JSON result, PII already redacted)
       ▼
  Your server / caller
```

Key properties:
- The OpenAI API key is **never in source code** — it lives encrypted in the TEE's KV store
- Document content is processed **inside the hardware enclave** — not on your server
- PII redaction happens **before** any data exits the enclave
- The TEE contract's capability set is declared in `world.wit` — it can only use `http`, `kv-store`, `logging`, and `tenant-context`

---

## Handover / maintenance

This agent is designed for easy handover:

**To hand over to T3N to maintain:**
- Transfer the `secrets` KV map write access to the T3N maintainer's tenant DID
- Share the `contract_id` and WASM binary
- The server needs only `T3N_API_KEY`, `CONTRACT_ID`, and `CONTRACT_VERSION` to run

**To continue running yourself:**
- The only state is the KV maps (`secrets` + `document-store`) on T3N testnet
- Re-seeding the OpenAI key if it rotates: re-run the `tenant.maps.set` call in `quickstart.ts`
- Upgrading the contract: rebuild WASM, register with a new version, update `CONTRACT_VERSION`

**To upgrade the contract without downtime:**
1. `cargo build --release` with changes
2. Register with a new version string (e.g. `0.2.0`) — old version keeps running
3. Update `CONTRACT_VERSION` env var or `.agent-config.json`

---

## Known issues / bugs found

| Issue | Severity | Notes |
|-------|----------|-------|
| `tenant.maps.update` may return 409 if map was just created — retry once | Low | Handled in quickstart.ts with catch |
| OpenAI sometimes wraps JSON in markdown code fences — `parse_llm_json` strips these | Low | Fixed in `shared.rs` |
| wasm32-wasip2 not available by default on Rust < 1.78 — `rustup update` if cargo build fails | Medium | Documented in prerequisites |

---

## Built with

- [Terminal 3 ADK](https://docs.terminal3.io/developers/adk/overview/what-is-adk) — TEE contract runtime
- [OpenAI GPT-4o-mini](https://platform.openai.com) — document intelligence
- Rust + [wit-bindgen 0.49](https://github.com/bytecodealliance/wit-bindgen) — WASM contract
- TypeScript + [tsx](https://github.com/esbuild-kit/tsx) — client SDK
- Express — HTTP server wrapper
