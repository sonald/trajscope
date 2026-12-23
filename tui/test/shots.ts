// Terminal screenshots for the design boards (design/v4): the app on a synthetic session, each
// cell as the test terminal holds it, written as HTML for a browser to photograph. Run with
// `node test/shots.ts OUT_DIR NAME FILE.jsonl BG "keys..." [COLUMNSxROWS]` after
// `cargo build -p tscope-cli`. BG is the terminal's background (#rrggbb), or "none" for a
// terminal that does not say (the app then uses the terminal's own colours). Synthetic data only.
import { execFileSync } from "node:child_process"
import { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, statSync, utimesSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { basename, join } from "node:path"
import { createTestApp } from "tui"
import { createApp } from "../src/app.ts"
import { Rpc } from "../src/rpc.ts"

const [out, name, file, bg, keys = "", size = "213x49"] = process.argv.slice(2)
const [columns, rows] = size.split("x").map(Number)
const root = join(import.meta.dirname, "..", "..")
const bin = join(root, "target", "debug", "tscope")
const dir = mkdtempSync(join(tmpdir(), "tscope-shots-"))
// FILE "-": no session of its own, the SHOT_DATA index as it is (the 主页 over a synthetic week).
const index = join(dir, "index")
if (process.env.SHOT_DATA) cpSync(process.env.SHOT_DATA, index, { recursive: true, preserveTimestamps: true })
if (file !== "-") {
  const projects = join(dir, "home", ".claude", "projects", "-work-shop-api")
  mkdirSync(projects, { recursive: true })
  copyFileSync(file, join(projects, basename(file)))
  // The session's subagents (strip/subagents/…) go along with it.
  const subs = file.replace(/\.jsonl$/, "")
  if (existsSync(subs)) cpSync(subs, join(projects, basename(subs)), { recursive: true })
  // The copy keeps the file's own time, so a finished session opens as one; SHOT_LIVE=1 makes it
  // one being written (the app then follows its latest turn).
  if (!process.env.SHOT_LIVE) {
    const { atime, mtime } = statSync(file)
    utimesSync(join(projects, basename(file)), atime, mtime)
  }
  // SHOT_DATA=DIR: start from a copy of a data directory (datasets, tasks) made with synthetic data.
  const none = join(dir, "none")
  execFileSync(bin, ["index", "--claude", join(dir, "home", ".claude", "projects"), "--codex", none, "--pi", none, "--data", index])
}

// SHOT_CONFIG=DIR: a config folder (an llm.toml pointing at a stand-in service on this machine).
const config = process.env.SHOT_CONFIG ? ["--config", process.env.SHOT_CONFIG] : []
// SHOT_HOME=DIR: where the 来源 in 设置 are looked for; never your own home.
const core = new Rpc(bin, ["--data", index, "--utc-offset", "+08:00", ...config, "--home", process.env.SHOT_HOME ?? join(dir, "home")])
let t: ReturnType<typeof createTestApp>
const draw = () => {
  t?.frame.redraw()
  t?.settle()
}
const made = createApp(core, draw, "truecolor")
t = createTestApp({ ...made.app, columns, rows, ...(bg === "none" ? {} : { background: bg }) })
// SHOT_HELD=1: the index is held part-way (TSCOPE_INDEX_HOLD) and never finishes: wait a while
// instead of until the core has nothing running.
const idle = process.env.SHOT_HELD ? async () => { for (let i = 0; i < 8; i++) { await new Promise((r) => setTimeout(r, 150)); draw() } } : made.idle
await idle()
draw()
for (const k of keys.split(" ").filter(Boolean)) {
  // T:words types them, _ for a space; Q:text keeps its _ and takes @ for a space (a query).
  // N:key presses it without waiting for the core (a download that is meant to hang), W:ms waits.
  // P:path pastes it (a dropped file).
  if (k.startsWith("W:")) {
    await new Promise((r) => setTimeout(r, Number(k.slice(2))))
    draw()
    continue
  }
  if (k.startsWith("T:")) t.type(k.slice(2).replace(/_/g, " "))
  else if (k.startsWith("Q:")) t.type(k.slice(2).replace(/@/g, " "))
  else if (k.startsWith("N:")) t.press(k.slice(2))
  // P:path arrives pasted, as a file dropped on the terminal does.
  else if (k.startsWith("P:")) t.input(`\x1b[200~${k.slice(2)}\x1b[201~`)
  else t.press(k)
  if (!k.startsWith("N:")) await idle()
  draw()
}
// Once more: the strip is asked for at the width the first frame had (SHOT_NOIDLE: not waiting
// on work that is meant to hang).
if (!process.env.SHOT_NOIDLE) await idle()
draw()

// The terminal's own colours where the app leaves them: a dark terminal when it does not say.
const own = bg === "none"
const screenBg = own ? "#16181c" : bg
const light = !own && parseInt(bg.slice(1), 16) > 0x808080
const screenFg = own ? "#d4d4d4" : light ? "#1d1c1a" : "#e9e7e2"
const ANSI = ["#000000", "#cd3131", "#0dbc79", "#e5e510", "#2472c8", "#bc3fbc", "#11a8cd", "#e5e5e5", "#666666", "#f14c4c", "#23d18b", "#f5f543", "#3b8eea", "#d670d6", "#29b8db", "#e5e5e5"]
const color = (c: string | number, fallback: string) => (c === "default" ? fallback : typeof c === "number" ? (ANSI[c] ?? fallback) : c)
const esc = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
const CW = 9
const CH = 20
let html = `<!doctype html><meta charset="utf-8"><style>
body{margin:0;background:${screenBg}}
.s{position:relative;width:${columns * CW}px;height:${rows * CH}px;font:15px/20px "Noto Sans Mono CJK SC","Noto Sans Mono",monospace;background:${screenBg}}
.c{position:absolute;height:${CH}px;white-space:pre;overflow:hidden}
</style><div class="s">`
for (let y = 0; y < rows; y++) {
  for (let x = 0; x < columns; x++) {
    const c = t.cell(x, y)
    if (c.text === "") continue
    const wide = x + 1 < columns && t.cell(x + 1, y).text === ""
    let fg = color(c.fg, screenFg)
    let back = color(c.bg, "")
    if (c.inverse) [fg, back] = [back || screenBg, fg]
    if (c.dim) fg = `color-mix(in srgb, ${fg} 55%, ${screenBg})`
    if (c.text === " " && !back) continue
    const style = [`left:${x * CW}px`, `top:${y * CH}px`, `width:${(wide ? 2 : 1) * CW}px`, `color:${fg}`]
    if (back) style.push(`background:${back}`)
    if (c.bold) style.push("font-weight:700")
    html += `<span class="c" style="${style.join(";")}">${esc(c.text)}</span>`
  }
}
html += "</div>"
mkdirSync(out, { recursive: true })
writeFileSync(join(out, `${name}.html`), html)
writeFileSync(join(out, `${name}.txt`), t.screen().join("\n") + "\n")
made.stop()
core.close()
