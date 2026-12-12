// Writes the pi fixtures with pi's own SessionManager, so the files have the shape pi
// really writes (ids, parent links, entry fields) rather than our reading of its docs.
// Everything in them is made up. No model is called.
//
//   PI_PKG=<path to node_modules/@earendil-works/pi-coding-agent> node fixtures/pi/make.mjs
//
// Written with @earendil-works/pi-coding-agent 1.8.0.
import { copyFileSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";

const pkg = process.env.PI_PKG;
if (!pkg) throw new Error("set PI_PKG");
const { SessionManager } = await import(join(pkg, "dist/index.js"));
const out = new URL(".", import.meta.url).pathname;

let clock = Date.parse("2026-03-01T10:00:00.000Z");
const now = () => (clock += 1000);
const usage = (input, output, cacheRead = 0, cacheWrite = 0) => ({
  input,
  output,
  cacheRead,
  cacheWrite,
  totalTokens: input + output + cacheRead + cacheWrite,
  cost: { input: input / 1e6, output: (output * 5) / 1e6, cacheRead: cacheRead / 1e7, cacheWrite: 0, total: (input + output * 5 + cacheRead / 10) / 1e6 },
});
const assistant = (content, u, extra = {}) => ({
  role: "assistant",
  content,
  api: "anthropic-messages",
  provider: "anthropic",
  model: "claude-sonnet-4-5",
  responseId: `msg_${clock}`,
  usage: u,
  stopReason: content.some((b) => b.type === "toolCall") ? "toolUse" : "stop",
  timestamp: now(),
  ...extra,
});
const user = (text) => ({ role: "user", content: text, timestamp: now() });
const result = (id, name, text, isError = false) => ({
  role: "toolResult",
  toolCallId: id,
  toolName: name,
  content: [{ type: "text", text }],
  isError,
  timestamp: now(),
});

const dir = mkdtempSync(join(tmpdir(), "pi-fixture-"));
const sm = SessionManager.create("/work/demo", dir);
sm.appendMessage({ role: "system", content: "", sections: { preamble: "You are a coding assistant." }, toolsAdded: [{ name: "read", description: "read a file", parameters: {} }], timestamp: now() });
sm.appendSessionInfo("Fix the parser");

// Turn 1: read, edit, run tests.
const p1 = sm.appendMessage(user("The duration parser rejects 1h30m. Fix it."));
sm.appendMessage(assistant([{ type: "thinking", thinking: "Look at parse_dur first.", thinkingSignature: "sig" }, { type: "toolCall", id: "t1", name: "read", arguments: { path: "src/dur.rs" } }], usage(120, 30, 2000, 500)));
sm.appendMessage(result("t1", "read", "fn parse_dur(s: &str) -> Option<u64> {\n    s.strip_suffix('m')?.parse().ok()\n}"));
sm.appendMessage(assistant([{ type: "text", text: "It only accepts minutes." }, { type: "toolCall", id: "t2", name: "edit", arguments: { path: "src/dur.rs", oldText: "s.strip_suffix('m')?.parse().ok()", newText: "split_units(s)" } }], usage(80, 40, 2500)));
sm.appendMessage(result("t2", "edit", "Edited src/dur.rs"));
sm.appendMessage(assistant([{ type: "toolCall", id: "t3", name: "bash", arguments: { command: "cargo test dur" } }], usage(60, 10, 2600)));
const failed = sm.appendMessage(result("t3", "bash", "test dur::hours ... FAILED\n1 failed", true));
sm.appendLabelChange(p1, "start");
sm.appendMessage({ role: "bashExecution", command: "git status --short", output: " M src/dur.rs\n", exitCode: 0, cancelled: false, truncated: false, timestamp: now() });
sm.appendModelChange("openai", "gpt-5");
sm.appendThinkingLevelChange("high");

// The first try goes nowhere; the user goes back to the failing test and tries again.
sm.appendMessage(user("Try a regex instead."));
sm.appendMessage(assistant([{ type: "text", text: "Rewriting with a regex." }, { type: "toolCall", id: "t4", name: "write", arguments: { path: "src/dur.rs", content: "// regex version\n" } }], usage(90, 200, 0, 0), { provider: "openai", model: "gpt-5", api: "openai-responses" }));
sm.appendMessage(result("t4", "write", "Wrote src/dur.rs"));
sm.branchWithSummary(failed, "Tried a regex rewrite; it was dropped.", { readFiles: [], modifiedFiles: ["src/dur.rs"] }, false, usage(400, 50));

// Turn 2 on the kept branch: fixed, with a compaction and an aborted answer.
const p2 = sm.appendMessage(user("Handle hours as well as minutes."));
const kept = sm.appendMessage(assistant([{ type: "thinking", thinking: "", thinkingSignature: "opaque", redacted: true }, { type: "toolCall", id: "t5", name: "edit", arguments: { path: "src/dur.rs", oldText: "split_units(s)", newText: "hours_and_minutes(s)" } }], usage(70, 60, 3000), { provider: "openai", model: "gpt-5", api: "openai-responses" }));
sm.appendMessage(result("t5", "edit", "Edited src/dur.rs"));
sm.appendUsage("cache_warm", "anthropic", "claude-sonnet-4-5", usage(0, 0, 5000));
sm.appendCompaction("Fixed parse_dur to accept hours.", kept, 48000, { readFiles: ["src/dur.rs"], modifiedFiles: ["src/dur.rs"] }, false, usage(900, 120));
sm.appendContextEdit(p2, null);
sm.appendCustomEntry("demo-ext", { count: 2 });
sm.appendCustomMessageEntry("demo-ext", "Reminder: run the tests.", true);
sm.appendMessage(user("Run the tests again."));
sm.appendMessage(assistant([{ type: "toolCall", id: "t6", name: "bash", arguments: { command: "cargo test dur" } }], usage(50, 10, 3100)));
sm.appendMessage(result("t6", "bash", "test result: ok. 4 passed"));
sm.appendMessage(assistant([{ type: "text", text: "All four duration tests pass" }], usage(40, 8, 3200), { stopReason: "aborted" }));

const [file] = readdirSync(dir);
copyFileSync(join(dir, file), join(out, "tree.jsonl"));
rmSync(join(dir, file));
const treeId = JSON.parse(readFileSync(join(out, "tree.jsonl"), "utf8").split("\n")[0]).id;

// A fork of it: its header names the file it came from.
const fork = SessionManager.forkFrom(join(out, "tree.jsonl"), "/work/demo", dir);
fork.appendMessage(user("Now add seconds."));
fork.appendMessage(assistant([{ type: "text", text: "Sure." }], usage(30, 5)));
const [forked] = readdirSync(dir);
// The header names the parent by its path on the machine that wrote it; keep pi's naming
// (`<time>_<id>.jsonl`) but not this machine's home directory.
const lines = readFileSync(join(dir, forked), "utf8").split("\n");
const header = JSON.parse(lines[0]);
header.parentSession = `/home/u/.pi/agent/sessions/--work-demo--/2026-03-01T10-00-00-000Z_${treeId}.jsonl`;
lines[0] = JSON.stringify(header);
writeFileSync(join(out, "fork.jsonl"), lines.join("\n"));
rmSync(dir, { recursive: true });
