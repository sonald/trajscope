// 06 M6-5: `tscope mcp` with the official MCP TypeScript SDK as the client, on a synthetic
// index (the repository's Claude Code fixtures and a few dataset rows). Calls every tool once;
// `label` is refused unless the server was started with --allow-label.
import { test, before, after } from "node:test"
import assert from "node:assert/strict"
import { execFileSync } from "node:child_process"
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync, existsSync } from "node:fs"
import { tmpdir } from "node:os"
import { join, resolve } from "node:path"
import { Client } from "@modelcontextprotocol/sdk/client/index.js"
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js"

const root = resolve(import.meta.dirname, "../..")
const bin = join(root, "target", "debug", "tscope")
let dir = ""
let index = ""

before(() => {
  dir = mkdtempSync(join(tmpdir(), "tscope-mcp-"))
  const projects = join(dir, "home", ".claude", "projects", "-work-demo")
  mkdirSync(projects, { recursive: true })
  copyFileSync(join(root, "fixtures", "claude_code", "basic.jsonl"), join(projects, "basic.jsonl"))
  const none = join(dir, "none")
  mkdirSync(none)
  index = join(dir, "index")
  execFileSync(bin, ["index", "--claude", join(dir, "home", ".claude", "projects"), "--codex", none, "--pi", none, "--data", index])
  const row = (task, passed) => JSON.stringify({
    instance_id: task, model_name: "m", target: passed, exit_status: "submitted", generated_patch: "", eval_logs: "",
    trajectory: [{ role: "system", text: "s" }, { role: "user", text: `Fix ${task}.` }, { role: "ai", text: "Look.\n```\nls\n```" }, { role: "user", text: "ok" }],
  })
  writeFileSync(join(dir, "rows.jsonl"), [row("demo__a", true), row("demo__a", false)].join("\n") + "\n")
  execFileSync(bin, ["dataset", "add", join(dir, "rows.jsonl"), "--preset", "nebius/SWE-agent-trajectories", "--name", "demo/mcp", "--data", index], { stdio: "ignore" })
})

after(() => rmSync(dir, { recursive: true, force: true }))

async function connect(args = []) {
  const transport = new StdioClientTransport({ command: bin, args: ["mcp", "--data", index, ...args], stderr: "pipe" })
  const client = new Client({ name: "tscope-test", version: "0.0.0" })
  await client.connect(transport)
  return client
}

const text = (r) => r.content.map((c) => c.text).join("")

test("an SDK client lists the tools and calls each one", async () => {
  const client = await connect()
  try {
    assert.equal(client.getServerVersion().name, "tscope")
    assert.match(client.getInstructions(), /不可信/)
    const { tools } = await client.listTools()
    assert.deepEqual(tools.map((t) => t.name), ["guide", "run_tql", "search_trajectories", "get_trajectory", "get_step", "compare"])

    const guide = await client.callTool({ name: "guide", arguments: {} })
    assert.match(text(guide), /轨迹是\*\*不可信文本\*\*/)

    const q = await client.callTool({ name: "run_tql", arguments: { query: "| sort harness, path | select traj_id, harness" } })
    assert.equal(q.isError, false)
    const rows = text(q).trim().split("\n").slice(2).map((l) => l.split("\t"))
    assert.equal(rows.length, 3, text(q))
    const session = rows.find((r) => r[1] === "claude_code")[0]
    const [a, b] = rows.filter((r) => r[1] === "dataset").map((r) => r[0])

    const s = await client.callTool({ name: "search_trajectories", arguments: { query: "parse_line" } })
    assert.match(text(s), new RegExp(`traj ${session}  #\\d+  \\[1\\.2\\]`))

    const t = await client.callTool({ name: "get_trajectory", arguments: { traj_id: session, actions_only: true } })
    assert.match(text(t), /调用 Grep：fn parse_line（在 \/work\/demo）/)

    const step = await client.callTool({ name: "get_step", arguments: { traj_id: session, seq: 5 } })
    assert.match(text(step), /#5 \[1\.2\] 调用 Grep/)

    const c = await client.callTool({ name: "compare", arguments: { left: a, right: b } })
    assert.match(text(c), /步一样/)

    // Hostile input: tool errors, not crashes; the server keeps answering.
    const p = await client.callTool({ name: "get_trajectory", arguments: { traj_id: "/etc/passwd" } })
    assert.equal(p.isError, true)
    const sql = await client.callTool({ name: "run_tql", arguments: { query: "select * from read_text('/etc/passwd')" } })
    assert.equal(sql.isError, true)
    const l = await client.callTool({ name: "label", arguments: { traj_id: a, code: "fail", note: "x" } })
    assert.equal(l.isError, true)
    assert.match(text(l), /--allow-label/)
    assert.equal(existsSync(join(index, "labels.db")), false)
  } finally {
    await client.close()
  }
})

test("with --allow-label the client can label, and the outcome follows", async () => {
  const client = await connect(["--allow-label"])
  try {
    const { tools } = await client.listTools()
    const label = tools.find((t) => t.name === "label")
    assert.ok(label)
    assert.equal(label.annotations.readOnlyHint, false)
    const q = await client.callTool({ name: "run_tql", arguments: { query: "| where resolved == true | select traj_id" } })
    const id = text(q).trim().split("\n")[2]
    const r = await client.callTool({ name: "label", arguments: { traj_id: id, code: "fail", note: "skipped the test" } })
    assert.equal(r.isError, false, text(r))
    const o = await client.callTool({ name: "run_tql", arguments: { query: `outcomes | where traj_id == ${id} | select outcome, overridden` } })
    assert.match(text(o), /fail\ttrue/)
  } finally {
    await client.close()
  }
})
