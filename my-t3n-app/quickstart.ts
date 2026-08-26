/**
 * Secure Document Processing Agent — T3N ADK Quickstart + Full Walkthrough
 *
 * This single file:
 *  1. Authenticates to T3N testnet
 *  2. Creates tenant KV maps (secrets + document-store)
 *  3. Seeds your OpenAI API key into the secrets map
 *  4. Registers the z-enterprise-doc-agent WASM contract
 *  5. Invokes the contract to analyze a sample document
 *
 * Run: T3N_API_KEY=xxx OPENAI_API_KEY=yyy npx tsx quickstart.ts
 */

import {
  T3nClient,
  TenantClient,
  setEnvironment,
  loadWasmComponent,
  eth_get_address,
  metamask_sign,
  createEthAuthInput,
  fetchTrustedManifest,
} from "@terminal3/t3n-sdk";
import { readFileSync } from "fs";
import { resolve, dirname } from "path";
import { fileURLToPath } from "url";

// ─── 0. Config ────────────────────────────────────────────────────────────────

const T3N_API_KEY = process.env.T3N_API_KEY;
const OPENAI_API_KEY = process.env.OPENAI_API_KEY;
const CONTRACT_WASM_PATH = resolve(
  dirname(fileURLToPath(import.meta.url)),
  "../z-enterprise-doc-agent/target/wasm32-wasip2/release/z_enterprise_doc_agent.wasm"
);

if (!T3N_API_KEY) {
  console.error("❌  Missing T3N_API_KEY — export it before running this script.");
  process.exit(1);
}
if (!OPENAI_API_KEY) {
  console.error("❌  Missing OPENAI_API_KEY — export it before running this script.");
  process.exit(1);
}

// ─── 1. Connect & Authenticate ───────────────────────────────────────────────

console.log("🔗  Connecting to T3N testnet…");

setEnvironment("testnet");

const wasmComponent = await loadWasmComponent();
const address = eth_get_address(T3N_API_KEY);

const t3n = new T3nClient({
  trustAnchor: await fetchTrustedManifest("testnet"),
  wasmComponent,
  handlers: {
    EthSign: metamask_sign(address, undefined, T3N_API_KEY),
  },
});

await t3n.handshake();
const did = await t3n.authenticate(createEthAuthInput(address));
const tenantDid = did.value; // did:t3n:... — never construct this by hand

console.log("✅  Connected as:", tenantDid);

// ─── 2. Tenant Setup ──────────────────────────────────────────────────────────

const tenant = new TenantClient({ client: t3n, tenantDid });

const me = await tenant.tenant.me();
console.log("👤  Tenant confirmed:", me);

// ─── 3. Create KV Maps ───────────────────────────────────────────────────────

console.log("📦  Setting up KV maps…");

// Secrets map — holds OpenAI key. Contract gets read access.
await tenant.maps.create({
  map_name: "secrets",
  readers: [],  // will add contract_id after registration
  writers: [],
}).catch((e: Error) => {
  if (e.message?.includes("already exists") || e.message?.includes("conflict")) {
    console.log("   secrets map already exists, skipping.");
  } else {
    throw e;
  }
});

// Document store — tenant reads/writes processed results
await tenant.maps.create({
  map_name: "document-store",
  readers: [],
  writers: [],
}).catch((e: Error) => {
  if (e.message?.includes("already exists") || e.message?.includes("conflict")) {
    console.log("   document-store map already exists, skipping.");
  } else {
    throw e;
  }
});

console.log("✅  KV maps ready.");

// ─── 4. Seed the OpenAI API key ───────────────────────────────────────────────

console.log("🔑  Seeding OpenAI API key into secrets map…");
await tenant.maps.set({
  map_name: "secrets",
  key: "openai_api_key",
  value: Buffer.from(OPENAI_API_KEY),
});
console.log("✅  OpenAI API key seeded.");

// ─── 5. Register the WASM Contract ───────────────────────────────────────────

console.log("📤  Registering z-enterprise-doc-agent WASM contract…");

let contractId: number;
let contractVersion: string;

try {
  const wasmBytes = readFileSync(CONTRACT_WASM_PATH);

  const registration = await tenant.contracts.register({
    contract_tail: "doc-agent",     // tenant-local name: z:<tid>:doc-agent
    version: "0.1.0",
    wasm: wasmBytes,
  });

  contractId = registration.contract_id;
  contractVersion = registration.version;

  console.log(`✅  Contract registered: id=${contractId}, version=${contractVersion}`);
} catch (e: any) {
  if (e.message?.includes("already registered") || e.message?.includes("conflict")) {
    // If already registered, list contracts to get the id
    console.log("   Contract already registered — fetching existing registration…");
    const contracts = await tenant.contracts.list();
    const existing = contracts.find((c: any) => c.tail === "doc-agent");
    if (!existing) throw new Error("Could not find existing doc-agent contract.");
    contractId = existing.contract_id;
    contractVersion = existing.version;
    console.log(`✅  Using existing contract: id=${contractId}, version=${contractVersion}`);
  } else {
    throw e;
  }
}

// Grant contract read access to the secrets map
console.log("🔐  Granting contract read access to secrets map…");
await tenant.maps.update({
  map_name: "secrets",
  readers: [contractId],
}).catch((e: Error) => console.log("   (secrets ACL update skipped:", e.message, ")"));

await tenant.maps.update({
  map_name: "document-store",
  readers: [contractId],
  writers: [contractId],
}).catch((e: Error) => console.log("   (document-store ACL update skipped:", e.message, ")"));

console.log("✅  ACLs configured.");

// ─── 6. Invoke the Contract (Sample Run) ─────────────────────────────────────

console.log("\n🧠  Invoking contract: analyze-document…");

const sampleDocument = `
EMPLOYMENT CONTRACT

This Employment Agreement ("Agreement") is entered into as of January 15, 2024,
between Acme Corporation ("Employer") and John Smith ("Employee").

1. POSITION: Employee is hired as Senior Software Engineer.
2. COMPENSATION: Employee will receive a base salary of $120,000 per year.
3. START DATE: Employment begins February 1, 2024.
4. CONFIDENTIALITY: Employee agrees to maintain strict confidentiality of all
   proprietary information, including source code, customer data, and trade secrets.
5. TERMINATION: Either party may terminate this agreement with 30 days written notice.

Signed:
Employer: Jane Doe, CEO — jane.doe@acme.com
Employee: John Smith — john.smith@email.com — SSN: 123-45-6789
`;

const analyzeInput = {
  document_text: sampleDocument,
  analysis_type: "contract",       // "contract" | "invoice" | "general"
  extract_entities: true,
  redact_pii: true,
};

const analyzeResult = await t3n.executeAndDecode({
  contract_id: contractId,
  contract_version: contractVersion,
  function_name: "analyze-document",
  input: Buffer.from(JSON.stringify(analyzeInput)),
});

console.log("\n📄  Analysis Result:");
console.log(JSON.stringify(JSON.parse(Buffer.from(analyzeResult).toString()), null, 2));

// ─── 7. Invoke: Summarize Document ───────────────────────────────────────────

console.log("\n📝  Invoking contract: summarize-document…");

const summarizeInput = {
  document_text: sampleDocument,
  max_length: 150,
  format: "bullet_points",          // "paragraph" | "bullet_points" | "key_value"
};

const summaryResult = await t3n.executeAndDecode({
  contract_id: contractId,
  contract_version: contractVersion,
  function_name: "summarize-document",
  input: Buffer.from(JSON.stringify(summarizeInput)),
});

console.log("\n📋  Summary Result:");
console.log(JSON.stringify(JSON.parse(Buffer.from(summaryResult).toString()), null, 2));

console.log("\n🎉  All done! Your Secure Document Processing Agent is live.");
console.log(`    Contract ID : ${contractId}`);
console.log(`    Tenant DID  : ${tenantDid}`);
console.log(`    Environment : testnet`);
