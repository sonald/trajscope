// 05 M4-4: the key scripts of tests/parity/scripts.json on the terminal app (createTestApp),
// against what the desktop app ended in (target/parity/gpui/, written by the GPUI side of
// scripts/parity.sh on the same synthetic index). Run by scripts/parity.sh.
import assert from "node:assert/strict"
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { join } from "node:path"
import { createTestApp } from "tui"
import { createApp } from "../src/app.ts"
import { Rpc } from "../src/rpc.ts"

const root = join(import.meta.dirname, "..", "..")
const bin = join(root, "target", "debug", "tscope")
const index = join(root, "target", "parity", "data", "index")
const scripts = JSON.parse(readFileSync(join(root, "tests", "parity", "scripts.json"), "utf8"))
const out = join(root, "target", "parity", "tui")
mkdirSync(out, { recursive: true })
// 05 M6-2: exports go where the desktop side's went.
const exports = join(root, "target", "parity", "exports")
mkdirSync(exports, { recursive: true })
process.env.TSCOPE_EXPORT_DIR = exports

/** What both front ends show, from the terminal app's last state. */
function state(vm: any, rows: any[]): any {
  const e = vm.export
  const s: any = { screen: vm.screen, export: e ? { what: e.what, size: e.size, formats: e.formats, changes: e.changes, stage: e.stage } : null }
  const p = vm.page
  switch (vm.screen) {
    case "reader":
      s.reader = {
        title: p.title, page: p.page, turn: p.turn, selected: p.selected ?? null,
        focus: p.focus_key ?? null, query: p.search.query, card: p.card ? [p.card.head, p.card.verdict] : null,
        marked: p.marked ?? null, whole: p.marks ?? [],
        note: p.note ? [p.note.what, p.note.draft] : null,
        replay: p.replay ? [p.replay.speed, p.replay.playing] : null,
        marks: rows.filter((r: any) => r.marks?.length).map((r: any) => [r.key, r.marks]),
        llm: p.llm,
        ask: p.ask ? { kind: p.ask.kind, stage: p.ask.stage, asked: p.ask.asked, draft: p.ask.draft, send: p.ask.send ? [p.ask.send.size, p.ask.send.to] : null } : null,
      }
      break
    case "home":
      if (vm.keyed) s.cursor = vm.cursor
      break
    case "sessions": {
      // 会话 (design/v4 B2): the selected session, where Tab put the keys, the filters as set.
      const l = p.list
      const row = l && !p.query ? l.rows[vm.cursor - l.from] : null
      const f = p.filters
      // The selected hit (design/v4 b2-search): its session, where it is, what it is.
      const hits = (p.found ?? []).flatMap((x: any) => x.hits.map((h: any) => [x.title, h.label, h.tag]))
      const hit = p.query && p.hit ? (hits[vm.cursor] ?? null) : null
      s.sessions = { selected: row ? row.title : null, hit, at: f.at, menu: f.menu, values: f.menus.map((m: any) => m.value) }
      break
    }
    case "datasets":
      s.cursor = vm.cursor
      // 数据集 (design/v4 b3-datasets): the cards, the chosen one, the first Delete's question.
      s.datasets = {
        cards: p.datasets.map((c: any) => [c.name, c.rate, c.kinds.map((k: any) => k.n), c.about]),
        page: p.page
          ? {
              name: p.page.card.name,
              steps: p.page.steps ? p.page.steps.note : null,
              endings: p.page.endings.map((e: any) => [e.name, String(e.n)]),
              format: p.page.format.map((f: any) => [f.what, f.column]),
              judges: p.page.judges.map((j: any) => [j.name, j.trial, j.run]),
              repos: p.page.repos.map((r: any) => [r.name, r.rate]),
            }
          : null,
        removing: p.removing ?? null,
        // Up to where the file is named (each side writes ~ for its own home).
        question: p.removing ? vm.notice.split("（")[0] : null,
      }
      break
    case "stats":
      s.cursor = vm.cursor
      // 统计 (design/v4 b2-stats): the span, the four numbers, the days, the projects, the costliest.
      s.stats = p.figures
        ? {
            title: p.title,
            figures: p.figures.map((f: any) => [f.big, f.sub]),
            days: p.days.map((d: any) => [d.label, d.work_text]),
            projects: p.projects.map((x: any) => x.name),
            top: p.top.map((r: any) => r.title),
          }
        : null
      break
    case "tasks":
      s.cursor = vm.cursor
      s.tab = p.tab
      s.rows = p ? p.rows.map((r: any) => [r.task, r.passed, r.failed, r.steps, r.ending]) : null
      s.preview = p?.preview ? [p.preview.head, p.preview.split, p.preview.same, p.preview.at] : null
      break
    case "group":
      s.cursor = vm.cursor
      s.task = p.task
      s.results = p
        ? [p.place, p.count, p.split, p.judge, p.samples.map((x: any) => [x.result, x.vs_text, x.judged, x.lines.map((l: any) => l.result)])]
        : null
      break
    case "settings": {
      s.cursor = vm.cursor
      s.row = vm.page.rows[vm.cursor]?.id
      const m = vm.page.model
      s.settings = { enabled: m.enabled, kind: m.kind, model: m.model, confirm_first: m.confirm_first, key: m.key }
      // 设置 › 快捷键 (v4 6b): what the table says it holds, and, open, where its keys are.
      const c = vm.page.center
      s.keys = {
        line: vm.page.keys_line,
        open: c ? { group: c.groups[c.group].id, row: c.rows[c.row]?.id ?? null, stage: c.stage, query: c.query, note: c.note ? c.note.text : null } : null,
      }
      break
    }
    case "review": {
      s.cursor = vm.cursor
      // The keys and the preview are the terminal's own (the window reads them itself).
      const { keys: _k, note, preview: _p, ...page } = p ?? {}
      s.review = page
      s.review_note = note ? note.draft : null
      break
    }
    case "judges": {
      // The hint keys are the terminal's own (the window reads the key table itself).
      const { keys: _, ...page } = p ?? {}
      s.judges = p ? page : null
      break
    }
    case "compare":
      s.cursor = vm.cursor
      s.compare = p ? [p.title, p.said, p.folded_span, p.rows.map((r: any) => r.mark), p.summary] : null
      break
  }
  return s
}

let failed = 0
for (const script of scripts) {
  // Labels are written to the index folder: each run starts without any. Nor 接着看: an earlier
  // script's session would be off the home list.
  for (const f of ["labels.db", "labels.db-wal", "labels.db-shm", "labels.parquet", "llm-cache.ndjson", "reading.json"]) rmSync(join(index, f), { force: true })
  // The model settings as the desktop side had them (written there): on for a script with
  // "llm", where nothing listens; a made-up key in the environment, so no keychain is opened.
  const config = join(root, "target", "parity", "data", "config")
  mkdirSync(config, { recursive: true })
  rmSync(join(config, "llm.toml"), { force: true })
  if (script.llm) {
    writeFileSync(
      join(config, "llm.toml"),
      'enabled = true\nkey_set = true\n\n[provider]\nkind = "anthropic"\nbase_url = "http://127.0.0.1:9"\nmodel = "claude-opus-5-5"\ncontext_tokens = 1000000\nmax_output = 16000\nprice_in = 4.0\nprice_out = 20.0\n',
    )
  }
  // The keys a script changed, as the settings would save them (the desktop side wrote the same).
  rmSync(join(config, "keys.json"), { force: true })
  if (script.keymap) writeFileSync(join(config, "keys.json"), JSON.stringify({ version: 1, keys: script.keymap }))
  const core = new Rpc(bin, ["--data", index, "--utc-offset", "+00:00", "--config", config, "--home", join(root, "target", "parity", "data", "home")], script.llm ? { ...process.env, TSCOPE_LLM_KEY: "parity-made-up" } : process.env)
  let t: ReturnType<typeof createTestApp>
  const made = createApp(core, () => {
    t?.frame.redraw()
    t?.settle()
  })
  t = createTestApp({ ...made.app, columns: 120, rows: 40 })
  await made.idle()
  await core.call("filter", { everything: true })
  for (const step of script.steps) {
    for (const k of step.keys ?? []) {
      t.press(k)
      await made.idle()
    }
    if (step.type) {
      t.type(step.type)
      await made.idle()
    }
  }
  const got = state(made.ui.vm, made.ui.rows ?? [])
  writeFileSync(join(out, `${script.name}.json`), JSON.stringify(got, null, 2))
  const want = JSON.parse(readFileSync(join(root, "target", "parity", "gpui", `${script.name}.json`), "utf8"))
  try {
    assert.deepEqual(got, want)
    console.log(`ok   ${script.name}`)
  } catch {
    failed++
    console.log(`差异 ${script.name}\n  终端：${JSON.stringify(got)}\n  桌面：${JSON.stringify(want)}`)
  }
  core.close()
}
process.exit(failed ? 1 : 0)
