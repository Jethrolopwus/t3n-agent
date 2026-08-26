/**
 * Secure Document Processing Agent — HTTP Server Wrapper
 *
 * Provides a simple REST API over the T3N TEE contract.
 * Designed for easy post-challenge maintenance and handover.
 *
 * Endpoints:
 *   POST /analyze   — analyze a document (entity extraction, risk flagging)
 *   POST /summarize — summarize a document
 *   GET  /health    — health check + agent info
 *   GET  /status    — tenant identity and contract details
 *
 * Run:
 *   T3N_API_KEY=xxx OPENAI_API_KEY=yyy CONTRACT_ID=123 CONTRACT_VERSION=0.1.0 npx tsx server.ts
 *
 * Or after running quickstart.ts once, it writes contract details to .agent-config.json
 * which this server reads automatically.
 */

import express, { Request, Response, NextFunction } from "express";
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
import { readFileSync, existsSync, writeFileSync } from "fs";
import { resolve, dirname } from "path";
import { fileURLToPath } from "url";

// ─── Config ──────────────────────────────────────────────────────────────────

const PORT = parseInt(process.env.PORT ?? "3000", 10);
const T3N_API_KEY = process.env.T3N_API_KEY;
const CONFIG_PATH = resolve(dirname(fileURLToPath(import.meta.url)), ".agent-config.json");

if (!T3N_API_KEY) {
  console.error("❌  Missing T3N_API_KEY");
  process.exit(1);
}

// Load contract config from env or persisted file
function loadContractConfig(): { contractId: number; contractVersion: string } {
  if (process.env.CONTRACT_ID && process.env.CONTRACT_VERSION) {
    return {
      contractId: parseInt(process.env.CONTRACT_ID, 10),
      contractVersion: process.env.CONTRACT_VERSION,
    };
  }
  if (existsSync(CONFIG_PATH)) {
    return JSON.parse(readFileSync(CONFIG_PATH, "utf8"));
  }
  throw new Error(
    "Contract config not found. Run quickstart.ts first, or set CONTRACT_ID and CONTRACT_VERSION env vars."
  );
}

// ─── T3N Client Init ─────────────────────────────────────────────────────────

console.log("🔗  Initializing T3N client…");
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
const tenantDid = did.value;

const { contractId, contractVersion } = loadContractConfig();

console.log(`✅  T3N ready — tenant: ${tenantDid}`);
console.log(`📄  Contract id=${contractId}, version=${contractVersion}`);

// ─── Express App ─────────────────────────────────────────────────────────────

const app = express();
app.use(express.json({ limit: "2mb" }));

// ─── Middleware: request logging ──────────────────────────────────────────────

app.use((req: Request, _res: Response, next: NextFunction) => {
  console.log(`${new Date().toISOString()} ${req.method} ${req.path}`);
  next();
});

// ─── GET /health ──────────────────────────────────────────────────────────────

app.get("/health", (_req: Request, res: Response) => {
  res.json({
    status: "ok",
    agent: "Secure Document Processing Agent",
    version: "0.1.0",
    network: "testnet",
    timestamp: new Date().toISOString(),
  });
});

// ─── GET /status ──────────────────────────────────────────────────────────────

app.get("/status", (_req: Request, res: Response) => {
  res.json({
    tenant_did: tenantDid,
    contract_id: contractId,
    contract_version: contractVersion,
    capabilities: ["analyze-document", "summarize-document"],
    network: "testnet",
  });
});

// ─── POST /analyze ────────────────────────────────────────────────────────────

app.post("/analyze", async (req: Request, res: Response) => {
  const { document_text, analysis_type, extract_entities, redact_pii, document_id } = req.body;

  if (!document_text || typeof document_text !== "string") {
    return res.status(400).json({ error: "document_text is required and must be a string" });
  }

  try {
    const input = {
      document_text,
      analysis_type: analysis_type ?? "general",
      extract_entities: extract_entities !== false,
      redact_pii: redact_pii !== false,
      ...(document_id ? { document_id } : {}),
    };

    const resultBytes = await t3n.executeAndDecode({
      contract_id: contractId,
      contract_version: contractVersion,
      function_name: "analyze-document",
      input: Buffer.from(JSON.stringify(input)),
    });

    const result = JSON.parse(Buffer.from(resultBytes).toString());
    return res.json(result);
  } catch (err: any) {
    console.error("analyze error:", err);
    return res.status(500).json({ error: err.message ?? "analysis failed" });
  }
});

// ─── POST /summarize ──────────────────────────────────────────────────────────

app.post("/summarize", async (req: Request, res: Response) => {
  const { document_text, max_length, format, document_id } = req.body;

  if (!document_text || typeof document_text !== "string") {
    return res.status(400).json({ error: "document_text is required and must be a string" });
  }

  const validFormats = ["paragraph", "bullet_points", "key_value"];
  if (format && !validFormats.includes(format)) {
    return res.status(400).json({
      error: `format must be one of: ${validFormats.join(", ")}`,
    });
  }

  try {
    const input = {
      document_text,
      max_length: max_length ?? 150,
      format: format ?? "bullet_points",
      ...(document_id ? { document_id } : {}),
    };

    const resultBytes = await t3n.executeAndDecode({
      contract_id: contractId,
      contract_version: contractVersion,
      function_name: "summarize-document",
      input: Buffer.from(JSON.stringify(input)),
    });

    const result = JSON.parse(Buffer.from(resultBytes).toString());
    return res.json(result);
  } catch (err: any) {
    console.error("summarize error:", err);
    return res.status(500).json({ error: err.message ?? "summarization failed" });
  }
});

// ─── 404 handler ─────────────────────────────────────────────────────────────

app.use((_req: Request, res: Response) => {
  res.status(404).json({ error: "not found" });
});

// ─── Start ────────────────────────────────────────────────────────────────────

app.listen(PORT, () => {
  console.log(`\n🚀  Agent server running on http://localhost:${PORT}`);
  console.log(`   POST /analyze   — analyze a document`);
  console.log(`   POST /summarize — summarize a document`);
  console.log(`   GET  /health    — health check`);
  console.log(`   GET  /status    — agent info\n`);
});
