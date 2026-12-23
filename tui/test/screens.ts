// Screens for the terminal boards (05 M4-0): the app on a synthetic index, as text. Run with
// `node test/screens.ts OUT_DIR` after `cargo build -p tscope-cli`. Synthetic data only.
import { execFileSync } from "node:child_process"
import { copyFileSync, mkdirSync, mkdtempSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { createTestApp } from "tui"
import { createApp } from "../src/app.ts"
import { Rpc } from "../src/rpc.ts"

const out = process.argv[2]
const root = join(import.meta.dirname, "..", "..")
const bin = join(root, "target", "debug", "tscope")
const dir = mkdtempSync(join(tmpdir(), "tscope-screens-"))
const projects = join(dir, "home", ".claude", "projects", "-work-ledger-api")
mkdirSync(projects, { recursive: true })
for (const f of ["basic.jsonl", "rounds.jsonl", "messy.jsonl"]) copyFileSync(join(root, "fixtures", "claude_code", f), join(projects, f))
const index = join(dir, "index")
const none = join(dir, "none")
execFileSync(bin, ["index", "--claude", join(dir, "home", ".claude", "projects"), "--codex", none, "--pi", none, "--data", index])
// The same made-up dataset as the screenshots: 12 tasks, 4 samples each.
const tasks = ["pagination-offset-overflow", "date-parse-drops-timezone", "config-reload-keeps-old-value", "csv-export-misses-last-row", "retry-double-charges", "cache-key-case"]
const rows: string[] = []
tasks.forEach((t, ti) => {
  for (let k = 0; k < 4; k++) {
    const ok = k < (ti % 4)
    const traj = [{ role: "system", text: "s" }, { role: "user", text: `Fix: ${t.replaceAll("-", " ")}.` }]
    for (let i = 0; i < 3 + ((ti + k) % 4); i++) traj.push({ role: "ai", text: "Next.\n```\ngrep -rn " + t.split("-")[0] + " src\n```" }, { role: "user", text: "ok" })
    traj.push({ role: "ai", text: "Done.\n```\nsubmit\n```" })
    rows.push(JSON.stringify({ instance_id: t, model_name: "m", target: ok, exit_status: ok ? "submitted" : ["submitted (exit_cost)", "max_steps", "submitted"][k % 3], generated_patch: "", eval_logs: "", trajectory: traj }))
  }
})
writeFileSync(join(dir, "rows.jsonl"), rows.join("\n") + "\n")
execFileSync(bin, ["dataset", "add", join(dir, "rows.jsonl"), "--name", "example-lab/swe-fix-rollouts", "--data", index])

// Never your own folders: the 来源 are under the made-up home.
const core = new Rpc(bin, ["--data", index, "--utc-offset", "+08:00", "--home", join(dir, "home")])
let t: ReturnType<typeof createTestApp>
const draw = () => {
  t?.frame.redraw()
  t?.settle()
}
const made = createApp(core, draw)
t = createTestApp({ ...made.app, columns: 110, rows: 32 })
const press = async (...keys: string[]) => {
  for (const k of keys) {
    t.press(k)
    await made.idle()
  }
  draw()
}
// Each row as runs of one style: [text, style] with style "" plain, "m" faint, "b" bold, "r" red,
// "a" accent, "s" reverse (the cursor).
const save = (name: string) => {
  writeFileSync(join(out, `${name}.txt`), t.screen().join("\n") + "\n")
  const rows: [string, string][][] = []
  for (let y = 0; y < 32; y++) {
    const runs: [string, string][] = []
    for (let x = 0; x < 110; x++) {
      const c = t.cell(x, y)
      if (c.text === "") continue
      const st = c.inverse ? "s" : c.fg === 1 ? "r" : c.fg === 4 ? "a" : c.bold ? "b" : c.dim || (c.fg !== "default" && c.fg !== 7) ? "m" : ""
      const last = runs.at(-1)
      if (last && last[1] === st) last[0] += c.text
      else runs.push([c.text, st])
    }
    rows.push(runs)
  }
  writeFileSync(join(out, `${name}.json`), JSON.stringify(rows))
}
mkdirSync(out, { recursive: true })
await made.idle()
draw()
// The search page with results.
await press("/")
t.type("cargo test")
await made.idle()
draw()
save("sessions")
// The reader: a session's conversation, a step open.
await press("escape", "escape")
await press("j", "enter", "2", "j", "enter", "j", "enter", "j", "enter")
save("reader")
await press("escape", "backspace")
// The task table.
await press("d", "enter")
save("tasks")
core.close()
