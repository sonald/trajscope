// 05 M4-3: the terminal app against a real `tscope serve --stdio` on a synthetic index,
// driven by key scripts with no terminal (createTestApp). Synthetic sessions only.
import assert from "node:assert/strict"
import { execFileSync } from "node:child_process"
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, utimesSync, writeFileSync } from "node:fs"
import { createServer } from "node:http"
import type { AddressInfo } from "node:net"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { after, before, test } from "node:test"
import { type ColorDepth, createKeyReader, createRenderer, createTestApp } from "tui"
import { createApp, keyName } from "../src/app.ts"
import { Rpc } from "../src/rpc.ts"

const root = join(import.meta.dirname, "..", "..")
const bin = join(root, "target", "debug", "tscope")
let dir = ""
let index = ""

before(() => {
  dir = mkdtempSync(join(tmpdir(), "tscope-tui-"))
  const projects = join(dir, "home", ".claude", "projects", "-work-demo")
  mkdirSync(projects, { recursive: true })
  // Written a day ago: finished sessions, which open on their 概览.
  const dayAgo = new Date(Date.now() - 86_400_000)
  for (const f of ["basic.jsonl", "messy.jsonl"]) {
    copyFileSync(join(root, "fixtures", "claude_code", f), join(projects, f))
    utimesSync(join(projects, f), dayAgo, dayAgo)
  }
  index = join(dir, "index")
  const none = join(dir, "none")
  execFileSync(bin, ["index", "--claude", join(dir, "home", ".claude", "projects"), "--codex", none, "--pi", none, "--data", index])
  // A small made-up dataset in the SWE-agent shape: two tasks, two samples each.
  const row = (task: string, ok: boolean, cmds: string[]) =>
    JSON.stringify({
      instance_id: task, model_name: "m", target: ok, exit_status: "submitted", generated_patch: "", eval_logs: "",
      trajectory: [
        { role: "system", text: "s" },
        { role: "user", text: `Fix ${task}.` },
        ...cmds.flatMap((c) => [{ role: "ai", text: "Next.\n```\n" + c + "\n```" }, { role: "user", text: "ok" }]),
      ],
    })
  const rows = [
    row("demo__flag", true, ["grep -rn verbose src", "edit 40:40", "submit"]),
    row("demo__flag", false, ["grep -rn verbose src", "python reproduce.py", "submit"]),
    row("demo__sort", false, ["ls", "submit"]),
    row("demo__sort", false, ["ls", "submit"]),
  ]
  writeFileSync(join(dir, "rows.jsonl"), rows.join("\n") + "\n")
  execFileSync(bin, ["dataset", "add", join(dir, "rows.jsonl"), "--name", "demo/flags", "--data", index])
})

let open: { core: Rpc; t: ReturnType<typeof createTestApp>; idle: () => Promise<void> }[] = []
after(() => open.forEach((o) => o.core.close()))

// Settings come from a folder of the test's own (none there: no model), never the user's.
async function start(
  opts: { config?: string; env?: NodeJS.ProcessEnv; data?: string; colors?: ColorDepth; background?: string; columns?: number; home?: string } = {},
) {
  const config = opts.config ?? join(dir, "config")
  // Each test starts with no 接着看: the place an earlier test left would take its session off the list.
  rmSync(join(opts.data ?? index, "reading.json"), { force: true })
  // Never your own folders: the 来源 the settings list are under a home of the test's.
  const core = new Rpc(bin, ["--data", opts.data ?? index, "--utc-offset", "+00:00", "--config", config, "--home", opts.home ?? join(dir, "home")], opts.env)
  // The fixtures have a fixed date: 会话's 这一周 would drop them as time goes by.
  await core.call("filter", { everything: true })
  let t: ReturnType<typeof createTestApp>
  const draw = () => {
    t?.frame.redraw()
    t?.settle()
  }
  const made = createApp(core, draw, opts.colors ?? "truecolor")
  t = createTestApp({ ...made.app, columns: opts.columns ?? 120, rows: 40, background: opts.background })
  const o = { core: { close: () => (made.stop(), core.close()) } as Rpc, t, idle: made.idle }
  open.push(o)
  await made.idle()
  draw()
  return {
    ui: made.ui,
    t,
    screen: () => t.screen().join("\n"),
    press: async (...keys: string[]) => {
      for (const k of keys) {
        t.press(k)
        await made.idle()
      }
      draw()
    },
    type: async (s: string) => {
      t.type(s)
      await made.idle()
      draw()
    },
    idle: async () => {
      await made.idle()
      draw()
    },
  }
}

test("home, search, the reader at the hit, and back", async () => {
  const a = await start()
  assert.match(a.screen(), /最近的会话/)
  assert.match(a.screen(), /修复解析器的空行问题/)
  await a.press("/")
  assert.equal(a.ui.vm.screen, "sessions")
  await a.type("parse_line")
  assert.match(a.screen(), /第 1 回合 · 第 2 步/)
  assert.match(a.screen(), /1 处，在 1 个会话里 · 最相关的在前/)
  // Each hit says what it is: a search of the code.
  assert.match(a.screen(), /搜索 +.*parse_line/)
  assert.equal(a.ui.vm.page.hit.tag, "搜索")
  await a.press("enter")
  assert.equal(a.ui.vm.screen, "reader")
  assert.equal(a.ui.vm.page.page, "convo")
  assert.equal(a.ui.vm.page.page, "convo")
  assert.match(a.screen(), / 对话 /)
  assert.match(a.screen(), /\/ parse_line/)
  await a.press("escape", "escape", "backspace")
  assert.equal(a.ui.vm.screen, "sessions")
  await a.press("escape", "escape")
  assert.equal(a.ui.vm.screen, "home")
})

test("会话 search: hits under their sessions, the selected one's output beside, failed lines in red", async () => {
  const a = await start({ columns: 200 })
  await a.press("s")
  await a.type("cargo test")
  const p = a.ui.vm.page
  const s = p.found.find((f: any) => f.title === "修复解析器的空行问题")
  assert.ok(s, JSON.stringify(p.found.map((f: any) => f.title)))
  assert.equal(s.ticks.length, s.hits.length + s.more)
  const runs = s.hits.filter((h: any) => h.tag === "测试")
  assert.equal(runs.length, 2)
  assert.ok(runs[0].failed && /2 项失败/.test(runs[0].outcome), JSON.stringify(runs[0]))
  assert.equal(runs[1].outcome, "通过")
  assert.match(a.screen(), /测试 +cargo test +✗ 2 项失败/)
  // ↓ to the failed run: beside the list, how it went and its output.
  const at = p.found.flatMap((f: any) => f.hits).indexOf(runs[0])
  for (let i = 0; i < at; i++) await a.press("down")
  const h = a.ui.vm.page.hit
  assert.equal(h.tag, "测试")
  assert.ok(h.view.failed)
  assert.match(h.view.outcome, /退出码 101/)
  assert.match(a.screen(), /Enter 在对话里打开这一处/)
  assert.match(a.screen(), /test result: FAILED/)
  assert.equal(a.ui.strip?.path, h.path)
  assert.ok(a.ui.strip.dim && a.ui.strip.on != null)
})

test("会话: by day, one line each; Tab to the filters, a menu with j/k and Enter; the preview and its strip", async () => {
  // Wide enough for the preview beside the list.
  const a = await start({ columns: 200 })
  await a.press("s")
  assert.equal(a.ui.vm.screen, "sessions")
  // Letters are the search here: the top line says so and shows no page keys.
  assert.match(a.screen(), /打字就是搜索/)
  // Tab, → to 时间, Enter opens its menu on the one set (全部: start() clears the filters).
  await a.press("tab", "right", "enter")
  const f = a.ui.vm.page.filters
  assert.equal(f.at, 1)
  assert.equal(f.menu, 3)
  assert.match(a.screen(), /最近 30 天/)
  // k moves in it (not typed); Enter picks 这一周 and closes it: the fixtures are older.
  await a.press("k", "k", "k", "enter")
  assert.equal(a.ui.vm.page.query, "")
  assert.equal(a.ui.vm.page.filters.menu, null)
  assert.equal(a.ui.vm.page.filters.menus[1].value, "这一周")
  assert.ok(a.ui.vm.page.filters.dropped >= 2)
  assert.match(a.screen(), /筛掉了/)
  // Ctrl+R (a key terminals send) clears them; Esc leaves the filters.
  await a.press("ctrl+r")
  assert.equal(a.ui.vm.page.filters.menus[1].value, "全部")
  await a.press("escape")
  assert.equal(a.ui.vm.page.filters.at, null)
  const list = a.ui.vm.page.list
  assert.ok(list.total >= 2, "sessions listed")
  assert.ok(list.groups.length >= 1)
  assert.match(a.screen(), new RegExp(list.groups[0].label))
  // The first one is selected and previewed, its strip asked for at the preview's width.
  const pv = a.ui.vm.page.preview
  assert.ok(pv, "preview")
  assert.match(a.screen(), /每个回合/)
  assert.equal(a.ui.strip?.path, pv.path)
  await a.press("down")
  assert.notEqual(a.ui.vm.page.preview.path, pv.path)
  assert.equal(a.ui.strip?.path, a.ui.vm.page.preview.path)
  // F1: every key here; Esc closes it, Esc again goes home.
  await a.press("f1")
  assert.match(a.screen(), /快捷键/)
  await a.press("escape")
  assert.equal(a.ui.vm.help_card, null)
  await a.press("escape")
  assert.equal(a.ui.vm.screen, "home")
})

test("主页: 接着看 is where you left; Enter takes you back there, j into the list, Esc out of it", async () => {
  const a = await start()
  assert.equal(a.ui.vm.page.resume, null)
  await a.press("j", "j", "enter")
  assert.equal(a.ui.vm.screen, "reader")
  const title = a.ui.vm.page.title
  await a.press("2", "j", "j", "escape", "backspace")
  assert.equal(a.ui.vm.screen, "home")
  const resume = a.ui.vm.page.resume
  assert.equal(resume.title, title)
  assert.match(resume.place, /^停在第 \d+ 回合/)
  assert.match(a.screen(), /接着看/)
  assert.match(a.screen(), /Enter 继续/)
  // The session you are reading is not in the list again.
  assert.ok(a.ui.vm.page.recent.every((r: { title: string }) => r.title !== title))
  // Its strip is asked for and drawn with where you stopped.
  assert.ok(a.ui.strip, "strip")
  assert.match(a.screen(), /停在这里/)
  await a.press("j")
  assert.equal(a.ui.vm.keyed, true)
  await a.press("escape")
  assert.equal(a.ui.vm.keyed, false)
  await a.press("enter")
  assert.equal(a.ui.vm.screen, "reader")
  assert.equal(a.ui.vm.page.title, title)
})

test("拖入任意文件: a dropped file arrives pasted; it opens by what is in it; pasted while typing, it is typed", async () => {
  const a = await start()
  const drop = join(dir, "dropped")
  mkdirSync(drop, { recursive: true })
  writeFileSync(join(drop, "my log.jsonl"), '{"level":"info","msg":"a"}\n{"level":"warn","msg":"b"}\n')
  writeFileSync(join(drop, "pic.png"), Buffer.from([0x89, 0x50, 0x4e, 0x47, 0, 1]))
  const paste = async (text: string) => {
    a.t.input(`\x1b[200~${text}\x1b[201~`)
    await a.idle()
  }
  // JSON nothing recognises, its path quoted as a terminal does: the reader, marked 未识别.
  await paste(`'${join(drop, "my log.jsonl")}'`)
  assert.equal(a.ui.vm.screen, "reader")
  assert.equal(a.ui.vm.page.harness, "未识别")
  assert.equal(a.ui.vm.page.page, "convo")
  assert.match(a.screen(), /未识别/)
  // What it was taken for, in a strip at the foot, until the next key.
  assert.equal(a.ui.vm.drop_note.kind, "认不出来")
  assert.match(a.screen(), /认不出来 +my log\.jsonl · 每行都是 JSON/)
  await a.press("escape", "backspace")
  assert.equal(a.ui.vm.screen, "home")
  // Not something to open: said why; still home.
  await paste(join(drop, "pic.png"))
  assert.equal(a.ui.vm.screen, "home")
  assert.match(a.ui.vm.notice, /打不开/)
  // A session: the reader.
  await paste(join(root, "fixtures", "claude_code", "basic.jsonl"))
  assert.equal(a.ui.vm.screen, "reader")
  await a.press("escape", "backspace")
  // On the search page the box has the keys: a paste is typed into it.
  await a.press("/")
  await paste("parse_line")
  assert.equal(a.ui.vm.screen, "sessions")
  assert.match(a.screen(), /第 1 回合 · 第 2 步/)
})

test("the reader: overview, conversation, a step's detail", async () => {
  const a = await start()
  await a.press("j", "j", "enter")
  assert.equal(a.ui.vm.screen, "reader")
  assert.equal(a.ui.vm.page.page, "overview")
  assert.match(a.screen(), /每个回合做了什么/)
  // No model set up: nothing of 问这条会话 shows, and a and s do nothing.
  assert.equal(a.ui.vm.page.llm, false)
  assert.doesNotMatch(a.screen(), /问这条会话|模型写的|回合摘要/)
  await a.press("a", "s")
  assert.equal(a.ui.vm.page.ask, null)
  await a.press("2")
  assert.equal(a.ui.vm.page.page, "convo")
  assert.ok(a.ui.rows.length > 0)
  // Into the first turn's steps, open one: its detail is drawn on the right.
  for (let i = 0; i < 8 && (!a.ui.vm.page.pane || a.ui.vm.page.pane.preview); i++) await a.press("j", "enter")
  assert.ok(a.ui.vm.page.pane && !a.ui.vm.page.pane.preview, a.screen())
  await a.press("escape", "1")
  assert.equal(a.ui.vm.page.page, "overview")
  await a.press("backspace")
  assert.equal(a.ui.vm.screen, "home")
})

test("改动 and 原文: the files and their changes, then every line of the file as a row", async () => {
  const a = await start()
  await a.press("j", "j", "enter", "3")
  assert.equal(a.ui.vm.page.page, "changes")
  const c = a.ui.vm.page.content
  if (c.files?.length) {
    assert.match(a.screen(), /改了 \d+ 个文件/)
    await a.press("tab")
    assert.equal(a.ui.vm.page.content.col, 1)
  } else assert.match(a.screen(), /没有编辑文件/)
  await a.press("4")
  assert.equal(a.ui.vm.page.page, "raw")
  const r = a.ui.vm.page.content
  assert.ok(r.total > 0)
  assert.match(a.screen(), new RegExp(`${r.total} 行`))
  // The list holds the picked line, rows two lines apart.
  assert.ok(a.ui.raw.rows.some((x: any) => x.line === r.line))
  assert.ok(a.ui.raw.column.length > 3)
  const line = r.line
  await a.press("j")
  assert.equal(a.ui.vm.page.content.line, Math.min(r.total, line + 1))
  assert.match(a.screen(), new RegExp(`第 ${a.ui.vm.page.content.line} 行`))
  await a.press("tab")
  assert.equal(a.ui.vm.page.content.source_mode, true)
})

test("datasets: the task table, a task's samples, one sample and its card", async () => {
  const a = await start()
  await a.press("d")
  assert.match(a.screen(), /demo\/flags/)
  await a.press("enter")
  assert.equal(a.ui.vm.screen, "tasks")
  assert.match(a.screen(), /有对有错 1/)
  // design/v4 5b: each task as shown (passed of its samples, ✗ the failed), the chosen one beside.
  assert.match(a.screen(), /2 条采样 · 每条的/)
  assert.match(a.screen(), /1 \/ 2 ✗1/)
  assert.equal(a.ui.vm.page.preview.task, a.ui.vm.page.rows[0].task)
  assert.match(a.screen(), /第 1 题 · 2 条采样，通过 1 条/)
  assert.match(a.screen(), /Enter 看这道题的 2 条采样/)
  await a.press("tab")
  assert.equal(a.ui.vm.page.tab, "有对有错")
  assert.deepEqual(a.ui.vm.page.rows.map((r: any) => r.task), ["demo__flag"])
  await a.press("enter")
  assert.equal(a.ui.vm.screen, "group")
  assert.match(a.screen(), /前 1 步两条都一样，从第 2 步开始走岔/)
  // design/v4 5c: the cells, the steps after they part, the chosen one's steps; c beside the other result.
  assert.match(a.screen(), /走岔之后：第 2–3 步各自做了什么/)
  assert.match(a.screen(), /Enter 打开这条 +c 和采样 2 对比/)
  await a.press("c")
  assert.equal(a.ui.vm.screen, "compare")
  assert.equal(a.ui.vm.page.title, "采样 1 和采样 2")
  assert.match(a.screen(), /采样 1 和采样 2 +前 1 步一样；之后采样 1 走了/)
  assert.match(a.screen(), /x 换一条来比/)
  await a.press("escape")
  assert.equal(a.ui.vm.screen, "group")
  assert.equal(a.ui.vm.cursor, 0)
  await a.press("enter")
  assert.equal(a.ui.vm.screen, "reader")
  // The sample band above the strip (B1 states): which sample, its verdict, how to switch.
  assert.match(a.screen(), /第 1 \/ 2 条采样 +✓ 评测通过/)
  assert.match(a.screen(), /\[ \] 换这道题的另一条采样/)
  assert.doesNotMatch(a.screen(), /正在写入/)
  await a.press("]")
  assert.match(a.screen(), /第 2 \/ 2 条采样 +✗ 评测未通过/)
  await a.press("backspace")
  assert.equal(a.ui.vm.screen, "group")
  await a.press("backspace")
  assert.equal(a.ui.vm.screen, "tasks")
})

test("数据集 (v4 5a): the cards and the chosen one; m opens 改映射; Delete asks, then takes it out of the index only", async () => {
  // An index of its own: this test removes a dataset.
  const data = join(dir, "ds-index")
  for (const name of ["demo/flags", "demo/two"]) execFileSync(bin, ["dataset", "add", join(dir, "rows.jsonl"), "--name", name, "--data", data])
  const before = readFileSync(join(dir, "rows.jsonl"), "utf8")
  const a = await start({ data, columns: 213 })
  await a.press("d")
  assert.equal(a.ui.vm.screen, "datasets")
  const p = a.ui.vm.page
  assert.deepEqual(p.datasets.map((c: any) => c.name), ["demo/flags", "demo/two"])
  assert.equal(p.count, "2 个，都在本机")
  assert.equal(p.page.card.name, "demo/flags")
  assert.equal(p.page.card.rate, "25%")
  assert.deepEqual(p.page.card.kinds.map((k: any) => k.n), [1, 0, 1, 0, 0])
  for (const s of [/走了几步/, /怎么结束的/, /认出来的格式/, /25% 采样通过|25%/, /Delete 移除/, /m 改映射/]) assert.match(a.screen(), s)
  await a.press("j")
  assert.equal(a.ui.vm.page.page.card.name, "demo/two")
  // m: 改映射 on its own file; Esc back to what it would import, Esc again closes it.
  await a.press("m")
  assert.equal(a.ui.vm.hub_open?.local, true)
  assert.equal(a.ui.vm.hub_open.stage, "mapping")
  await a.press("escape")
  assert.equal(a.ui.vm.hub_open.stage, "listed")
  assert.match(a.screen(), /Enter 按改过的映射重新导入/)
  await a.press("escape")
  assert.equal(a.ui.vm.hub_open, null)
  // m again: 奖励 emptied (e, rub it out), Esc, Enter imports its file again with that; the
  // dataset keeps the mapping it was read with (m shows it again), the file stays as it was.
  await a.press("m")
  assert.match(a.screen(), /改映射 · demo\/two/)
  assert.match(a.screen(), /第 1 行这样读出来/)
  const reward = a.ui.vm.hub_open.rows.findIndex((r: any) => r.label === "奖励")
  assert.ok(reward > 0)
  await a.press(...Array(reward).fill("j"), "e", ...Array(20).fill("backspace"), "enter", "escape", "enter")
  for (let i = 0; i < 400 && a.ui.vm.hub_open; i++) {
    await new Promise((r) => setTimeout(r, 25))
    await a.idle()
  }
  assert.equal(a.ui.vm.hub_open, null)
  assert.equal(a.ui.vm.screen, "tasks")
  assert.equal(a.ui.vm.notice, "demo/two 导入好了")
  await a.press("d")
  const again = a.ui.vm.page.datasets.map((c: any) => [c.name, c.rate, c.kinds.map((k: any) => k.n)])
  assert.deepEqual(again, [["demo/flags", "25%", [1, 0, 1, 0, 0]], ["demo/two", "25%", [1, 0, 1, 0, 0]]])
  assert.equal(readFileSync(join(dir, "rows.jsonl"), "utf8"), before)
  await a.press("j")
  assert.equal(a.ui.vm.page.page.card.preset, "我的/demo/two")
  assert.deepEqual(a.ui.vm.page.page.format.map((f: any) => f.what), ["题目", "一步", "结果", "结束方式"])
  await a.press("m")
  assert.match(a.ui.vm.hub_open.found, /奖励 0\/4/)
  await a.press("escape", "escape")
  // Delete asks; another key takes the question back.
  await a.press("delete")
  assert.match(a.ui.vm.notice, /^再按一次 Delete 移除 demo\/two（只删索引里的，/)
  assert.equal(a.ui.vm.page.removing, "demo/two")
  await a.press("k")
  assert.equal(a.ui.vm.page.removing, null)
  await a.press("j", "delete", "delete")
  assert.deepEqual(a.ui.vm.page.datasets.map((c: any) => c.name), ["demo/flags"])
  assert.match(a.ui.vm.notice, /移除了 demo\/two（原来的文件没动）/)
  assert.equal(readFileSync(join(dir, "rows.jsonl"), "utf8"), before)
  assert.equal(readdirSync(join(data, "datasets")).length, 1)
})

test("stats: a query typed and run", async () => {
  const a = await start()
  await a.press("t")
  assert.equal(a.ui.vm.screen, "stats")
  assert.match(a.screen(), /查询/)
  await a.press("/")
  assert.equal(a.ui.vm.editing, true)
  for (let i = 0; i < 30; i++) await a.press("backspace")
  await a.type("| where n_steps > 0")
  await a.press("enter")
  assert.equal(a.ui.vm.editing, false)
  const p = a.ui.vm.page
  assert.deepEqual(p.figures.map((f: any) => f.label), ["花费", "在干活", "个会话", "次检查没通过"])
  assert.equal(p.figures[2].big, "2")
  assert.equal(p.days.length, 7)
  assert.equal(p.days.at(-1).label, "今天")
  assert.match(a.screen(), /花得最多的会话/)
  assert.match(a.screen(), /每天干活的时间/)
  assert.match(a.screen(), /时间花在哪/)
  // m: the month, thirty days.
  await a.press("m")
  assert.equal(a.ui.vm.page.span, "month")
  assert.equal(a.ui.vm.page.days.length, 30)
})

test("labels: a codebook key marks the focused row, the list shows it", async () => {
  const a = await start()
  await a.press("j", "j", "enter", "2")
  assert.equal(a.ui.vm.page.page, "convo")
  await a.press("b")
  assert.equal(a.ui.vm.page.marked, "标了 失败")
  assert.match(a.screen(), /标了 失败/)
  // On the turn's message: a chip under its header (brackets: the test terminal keeps its colours).
  assert.match(a.screen(), /\[失败\]/)
  // The same key again takes it off.
  await a.press("b")
  assert.equal(a.ui.vm.page.marked, "去掉 失败")
  assert.doesNotMatch(a.screen(), /\[失败\]/)
})

test("copy and keys: the 复制 menu puts its pick on the clipboard, ? shows the keys in groups", async () => {
  const a = await start()
  await a.press("j", "j", "enter", "2", "n", "c")
  const menu: string[] = a.ui.vm.page.copy_menu
  assert.deepEqual(menu.slice(0, 4), ["命令", "输出（3 行）", "命令和输出", "这一步的 JSON"])
  assert.match(menu[4], /^原文位置 basic\.jsonl:\d+$/)
  assert.match(a.screen(), /1  命令/)
  assert.match(a.screen(), /按数字复制 · Esc 关掉/)
  await a.press("1")
  assert.equal(a.ui.vm.page.copy_menu, null)
  // Through the terminal (OSC 52): the command as it ran.
  assert.deepEqual(a.t.copied(), ["cargo test"])
  assert.match(a.screen(), /已复制：命令/)
  // The next key takes the word away; the clipboard is not written again.
  await a.press("j")
  assert.doesNotMatch(a.screen(), /已复制/)
  assert.deepEqual(a.t.copied(), ["cargo test"])
  await a.press("?")
  const card = a.ui.vm.page.help_card
  assert.deepEqual(card.groups.map((g: any) => g.name), ["移动", "看", "记", "回放"])
  assert.match(a.screen(), /快捷键 +.*\? 或 Esc 关掉/)
  assert.match(a.screen(), /j k +上下一行/)
  assert.match(a.screen(), /Ctrl\+E +导出这条/)
  await a.press("escape")
  assert.equal(a.ui.vm.page.help_card, null)
})

test("notes and the review queue: a note on a step, a label from the queue drops it off", async () => {
  // Labels are written: a copy of the index, so the other tests see none.
  const data = mkdtempSync(join(tmpdir(), "tscope-tui-review-"))
  execFileSync("cp", ["-r", index, join(data, "index")])
  const a = await start({ data: join(data, "index"), columns: 200 })
  await a.press("j", "j", "enter", "2", "m")
  assert.ok(a.ui.vm.page.note, "the box is open")
  // Letters are typed into it, not reader keys.
  await a.type("jb 没重试")
  // The note bar at the foot: what it is on, the line, its keys.
  assert.match(a.screen(), /笔记 · .* +jb 没重试▏ +Enter 记下 +清空就删掉 +Esc 不改了/)
  await a.press("enter")
  assert.equal(a.ui.vm.page.note, null)
  assert.match(a.screen(), /\[笔记\]/)
  // The queue: the session just noted is labelled, so it is not there.
  await a.press("backspace", "r")
  assert.equal(a.ui.vm.screen, "review")
  assert.match(a.screen(), /审查 +按查询排一个队/)
  const before = a.ui.vm.page.rows.length
  assert.match(a.ui.vm.page.progress, /^1 条看过了 · /)
  await a.press("enter", "G", "backspace")
  assert.equal(a.ui.vm.screen, "review")
  assert.equal(a.ui.vm.page.rows.length, before - 1)
  assert.match(a.ui.vm.page.progress, /^2 条看过了 · /)
  // 刚才 and how to undo it; the capitals of your label keys at the foot.
  assert.match(a.screen(), /刚才 +✓ 整条标了 通过，从队里拿掉了：.* 撤销 Ctrl\+Z/)
  assert.match(a.screen(), /G B I 你的标注键（大写 = 整条），在这里直接标 +M 整条的笔记/)
  // A capital labels the one under the cursor here; Ctrl+Z puts it back.
  const first = a.ui.vm.page.rows[a.ui.vm.cursor].title
  await a.press("B")
  assert.equal(a.ui.vm.page.rows.length, before - 2)
  assert.equal(a.ui.vm.page.took.title, first)
  await a.press("ctrl+z")
  assert.equal(a.ui.vm.page.rows.length, before - 1)
  assert.equal(a.ui.vm.page.rows[a.ui.vm.cursor].title, first)
  // M: a note on it, typed (j is a letter there, not a skip); Enter takes it off.
  await a.press("M")
  await a.type("看过 j")
  assert.match(a.screen(), /整条的笔记 .*\n.*▏看过 j▏/)
  await a.press("enter")
  assert.equal(a.ui.vm.page.rows.length, before - 2)
  assert.equal(a.ui.vm.page.took.text, "写了一条笔记，从队里拿掉了")
  // The selected one's preview beside the queue, its strip asked for.
  assert.ok(a.ui.vm.page.preview, "preview")
  assert.equal(a.ui.strip?.path, a.ui.vm.page.preview.path)
  // / edits the query: letters go to it (r is not a page key there).
  await a.press("/")
  await a.type("r")
  assert.equal(a.ui.vm.screen, "review")
  assert.match(a.ui.vm.page.query, /r$/)
  await a.press("escape", "escape")
  assert.equal(a.ui.vm.screen, "home")
})

test("asking: nothing goes before the confirm box, then the answer with its grounds", async () => {
  // A made-up model service on this machine: it answers every request with two claims.
  const bodies: string[] = []
  const server = createServer((req, res) => {
    let body = ""
    req.on("data", (c) => (body += c))
    req.on("end", () => {
      bodies.push(body)
      const text = JSON.stringify({ claims: [{ text: "解析器在空行处出错", seqs: [2] }, { text: "没有跑测试", seqs: [] }] })
      res.setHeader("content-type", "application/json")
      res.end(JSON.stringify({ model: "claude-opus-5-5", stop_reason: "end_turn", content: [{ type: "text", text }], usage: { input_tokens: 100, output_tokens: 20 } }))
    })
  })
  await new Promise<void>((r) => server.listen(0, "127.0.0.1", r))
  const port = (server.address() as AddressInfo).port
  const config = join(dir, "config-ask")
  mkdirSync(config, { recursive: true })
  writeFileSync(
    join(config, "llm.toml"),
    `enabled = true\n\n[provider]\nkind = "anthropic"\nbase_url = "http://127.0.0.1:${port}"\nmodel = "claude-opus-5-5"\ncontext_tokens = 1000000\nmax_output = 16000\nprice_in = 4.0\nprice_out = 20.0\n`,
  )
  try {
    const a = await start({ config, env: { ...process.env, TSCOPE_LLM_KEY: "fake-key" } })
    await a.press("j", "j", "enter")
    assert.equal(a.ui.vm.page.llm, true)
    assert.match(a.screen(), /a 问这条会话/)
    assert.match(a.screen(), /让模型写摘要 s/)
    await a.press("a")
    assert.equal(a.ui.vm.page.ask.stage, "typing")
    await a.type("哪里出错了")
    assert.match(a.screen(), /问 +哪里出错了▏/)
    await a.press("enter")
    // The confirm box: what, to whom, how much. Nothing sent yet.
    assert.equal(a.ui.vm.page.ask.stage, "confirm")
    assert.match(a.screen(), /发送给模型之前/)
    assert.match(a.screen(), /claude-opus-5-5/)
    assert.match(a.screen(), /\[ \] 这个项目以后不用再问/)
    assert.equal(bodies.length, 0)
    await a.press("space")
    assert.match(a.screen(), /\[x\] 这个项目以后不用再问/)
    assert.match(a.screen(), /返回 Esc +发送 Enter/)
    await a.press("enter")
    assert.equal(a.ui.vm.page.ask.stage, "answer", a.screen())
    assert.equal(bodies.length, 1)
    assert.match(bodies[0], /哪里出错了/)
    assert.match(a.screen(), /模型写的 · claude-opus-5-5/)
    assert.match(a.screen(), /解析器在空行处出错/)
    assert.match(a.screen(), /没有依据/)
    assert.match(a.screen(), /1\. 解析器在空行处出错/)
    assert.match(a.screen(), /按数字跳到引用的那一步/)
    // 1 goes to the first claim's grounds in the conversation.
    await a.press("1")
    assert.equal(a.ui.vm.page.page, "convo")
    await a.press("escape", "1")
    assert.equal(a.ui.vm.page.ask, null)
    // This project needs no box any more: the turn summaries go straight away, and on 概览
    // they go under their turns rather than into the panel.
    await a.press("s")
    assert.equal(a.ui.vm.page.ask, null, a.screen())
    assert.equal(bodies.length, 2)
    // A claim with grounds goes under its turn; one without stays on the right.
    assert.match(a.screen(), /模型写的 · 解析器在空行处出错。/)
    assert.match(a.screen(), /模型写的摘要/)
    // The key is in none of what was kept.
    const kept = readFileSync(join(config, "llm.toml"), "utf8") + readFileSync(join(index, "llm-cache.ndjson"), "utf8")
    assert.match(kept, /confirmed/)
    assert.doesNotMatch(kept, /fake-key/)
    assert.doesNotMatch(JSON.stringify(a.ui.vm), /fake-key/)
  } finally {
    server.close()
  }
})

test("one sentence to a query: on 统计, filled into the box, not run until Enter", async () => {
  // A made-up model service on this machine: it answers with a query in a fence.
  const bodies: string[] = []
  const server = createServer((req, res) => {
    let body = ""
    req.on("data", (c) => (body += c))
    req.on("end", () => {
      bodies.push(body)
      res.setHeader("content-type", "application/json")
      const text = "```\n| where cost > 1\n```"
      res.end(JSON.stringify({ model: "claude-opus-5-5", stop_reason: "end_turn", content: [{ type: "text", text }], usage: { input_tokens: 800, output_tokens: 20 } }))
    })
  })
  await new Promise<void>((r) => server.listen(0, "127.0.0.1", r))
  const port = (server.address() as AddressInfo).port
  const config = join(dir, "config-tql")
  mkdirSync(config, { recursive: true })
  writeFileSync(
    join(config, "llm.toml"),
    `enabled = true\n\n[provider]\nkind = "anthropic"\nbase_url = "http://127.0.0.1:${port}"\nmodel = "claude-opus-5-5"\ncontext_tokens = 1000000\nmax_output = 16000\nprice_in = 4.0\nprice_out = 20.0\n`,
  )
  try {
    // Without a model, nothing is offered.
    const off = await start()
    await off.press("t")
    assert.doesNotMatch(off.screen(), /用一句话问/)
    await off.press("a")
    assert.equal(off.ui.vm.tql_ask, null)

    const a = await start({ config, env: { ...process.env, TSCOPE_LLM_KEY: "fake-key" } })
    await a.press("t")
    assert.equal(a.ui.vm.screen, "stats")
    assert.match(a.screen(), /a 用一句话问/)
    await a.press("a")
    assert.equal(a.ui.vm.tql_ask.stage, "typing")
    await a.type("花费超过 一美元的会话")
    assert.match(a.screen(), /说要统计哪些会话/)
    assert.match(a.screen(), /花费超过 一美元的会话/)
    await a.press("enter")
    assert.equal(a.ui.vm.tql_ask.stage, "confirm")
    assert.match(a.screen(), /发给模型之前/)
    assert.match(a.screen(), /claude-opus-5-5/)
    assert.match(a.screen(), /次请求/)
    assert.equal(bodies.length, 0)
    await a.press("enter")
    // The answer shows first; Enter puts it in the page's box.
    assert.equal(a.ui.vm.tql_ask.stage, "answered", a.screen())
    assert.match(a.screen(), /\| where cost > 1/)
    assert.match(a.screen(), /放进查询框/)
    await a.press("enter")
    assert.equal(a.ui.vm.tql_ask, null, a.screen())
    assert.equal(bodies.length, 1)
    assert.match(bodies[0], /花费超过 一美元的会话/)
    assert.doesNotMatch(bodies[0], /fake-key/)
    // In the box, being edited, not run: Enter runs it.
    assert.equal(a.ui.vm.page.query, "| where cost > 1")
    assert.equal(a.ui.vm.editing, true)
    assert.match(a.screen(), /按 Enter 运行/)
    await a.press("enter")
    assert.equal(a.ui.vm.editing, false)
    assert.equal(a.ui.vm.page.figures[2].big, "0")
  } finally {
    server.close()
  }
})

test("打开 HuggingFace 数据集: o on 数据集, the first rows, 改映射, saved, downloaded and opened", async () => {
  // A made-up Hub on this machine: the revision, the file list, the file with Range requests.
  const rows = [0, 1, 2, 3, 4, 5]
    .map((i) => JSON.stringify({ q_id: `q${Math.floor(i / 3)}`, meta: { score: i % 3 }, conv: [{ role: "user", content: `Question ${Math.floor(i / 3)}` }, { role: "assistant", content: "an answer" }] }))
    .join("\n") + "\n"
  const file = Buffer.from(rows)
  const server = createServer((req, res) => {
    const url = req.url ?? ""
    if (url === "/api/datasets/demo/qa/revision/main") return res.end(JSON.stringify({ sha: "c0ffee" }))
    if (url.startsWith("/api/datasets/demo/qa/tree/")) return res.end(JSON.stringify([{ type: "file", path: "data/train.jsonl", size: file.length }]))
    if (url.startsWith("/datasets/demo/qa/resolve/")) {
      const m = /bytes=(\d+)-(\d*)/.exec(String(req.headers.range ?? ""))
      if (!m) return res.end(file)
      const a = Number(m[1])
      const b = m[2] ? Math.min(Number(m[2]) + 1, file.length) : file.length
      res.statusCode = 206
      return res.end(file.subarray(a, b))
    }
    res.statusCode = 404
    res.end()
  })
  await new Promise<void>((r) => server.listen(0, "127.0.0.1", r))
  const port = (server.address() as AddressInfo).port
  const config = join(dir, "config-hub")
  mkdirSync(config, { recursive: true })
  try {
    const a = await start({ config, data: join(dir, "index-hub"), env: { ...process.env, HF_ENDPOINT: `http://127.0.0.1:${port}` } })
    await a.press("d")
    assert.match(a.screen(), /还没有导入过数据集。/)
    assert.match(a.screen(), /打开 HuggingFace 数据集：组织\/…/)
    await a.press("o")
    assert.match(a.screen(), /打开 HuggingFace 数据集/)
    await a.type("demo/qa")
    await a.press("enter")
    assert.equal(a.ui.vm.hub_open.stage, "listed", a.screen())
    // Looked at: what it is read as, the file, the first rows, before anything is downloaded.
    assert.match(a.ui.vm.hub_open.status, /你改的映射 我的\/demo\/qa，还没存/)
    assert.match(a.ui.vm.hub_open.found, /题目 0\/5 · 奖励 0\/5 · 步骤 5\/5/)
    for (const s of [/认不出这是哪种数据集/, /1 个 jsonl · 共/, /本机还没有/, /前 3 行读出来是这样/, /Enter 下载并打开/, /m 改映射/, /Esc 取消/]) assert.match(a.screen(), s)
    // 改映射: Enter takes the next column for 题目; e writes 奖励's; row 1 follows on the right.
    await a.press("m")
    assert.match(a.screen(), /改映射 · demo\/qa/)
    assert.match(a.screen(), /第 1 行这样读出来/)
    for (let i = 0; i < 6 && a.ui.vm.hub_open.rows[0].value !== "q_id"; i++) await a.press("enter")
    assert.equal(a.ui.vm.hub_open.rows[0].value, "q_id")
    assert.equal(a.ui.vm.hub_open.mapping.first.task, "q0")
    const reward = a.ui.vm.hub_open.rows.findIndex((r: any) => r.label === "奖励")
    await a.press(...Array(reward).fill("j"), "e")
    assert.equal(a.ui.vm.hub_open.typing, true)
    await a.press(...Array(20).fill("backspace"))
    await a.type("meta.score")
    await a.press("enter")
    assert.match(a.ui.vm.hub_open.found, /题目 5\/5 · 奖励 5\/5 · 步骤 5\/5/)
    assert.match(a.screen(), /▸ 奖励\s+meta\.score/)
    assert.match(a.screen(), /大于 0 算通过/)
    await a.press("ctrl+s")
    assert.match(a.screen(), /存好了/)
    assert.equal(readdirSync(join(config, "mappings")).length, 1)
    await a.press("escape")
    assert.match(a.screen(), /用你的映射 我的\/demo\/qa/)
    await a.press("enter")
    for (let i = 0; i < 400 && a.ui.vm.hub_open; i++) {
      await new Promise((r) => setTimeout(r, 25))
      await a.idle()
    }
    assert.equal(a.ui.vm.hub_open, null, a.screen())
    assert.equal(a.ui.vm.screen, "tasks")
    assert.match(a.screen(), /demo\/qa 导入好了/)
    assert.match(a.screen(), /q0/)
  } finally {
    server.close()
  }
})

// The colours a 256-colour terminal shows for an index (as tui's renderer has them).
function rgbOf256(i: number): number {
  const basic = [0x000000, 0x800000, 0x008000, 0x808000, 0x000080, 0x800080, 0x008080, 0xc0c0c0, 0x808080, 0xff0000, 0x00ff00, 0xffff00, 0x0000ff, 0xff00ff, 0x00ffff, 0xffffff]
  if (i < 16) return basic[i]
  if (i >= 232) return 0x010101 * (8 + (i - 232) * 10)
  const cube = [0, 95, 135, 175, 215, 255]
  const v = i - 16
  return (cube[Math.floor(v / 36)] << 16) | (cube[Math.floor(v / 6) % 6] << 8) | cube[v % 6]
}
/** Block marks: bars and strips, drawn as graphics, not read as text. */
const MARKS = "▆▚█━▌▁▂▃▄▅▇"
/** Lines that only divide: the rule between panes, a box's edges. */
const RULES = "│─┌┐└┘"

function contrast(a: number, b: number): number {
  const lum = (c: number) =>
    [16, 8, 0]
      .map((s) => ((c >> s) & 0xff) / 255)
      .map((x) => (x <= 0.04045 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4))
      .reduce((acc, x, k) => acc + x * [0.2126, 0.7152, 0.0722][k], 0)
  const [x, y] = [lum(a), lum(b)]
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05)
}

/** Each character's text and background colour as a 256-colour terminal gets them: the frame
 *  written by tui's renderer at 256 colours, its SGR codes followed. */
function at256(t: ReturnType<typeof createTestApp>): { fg: number; bg: number; ch: string }[] {
  const out = new TextDecoder().decode(createRenderer(t.frame.styles, { colors: "256" }).render(t.frame.cells))
  const seen: { fg: number; bg: number; ch: string }[] = []
  let fg = -1
  let bg = -1
  for (const m of out.matchAll(/\x1b\[([0-9;]*)m|\x1b\[[0-9;?]*[A-Za-z]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|([^\x1b])/g)) {
    if (m[1] !== undefined) {
      const p = m[1].split(";").map(Number)
      for (let i = 0; i < p.length; i++) {
        if (p[i] === 0) [fg, bg] = [-1, -1]
        else if (p[i] === 38 && p[i + 1] === 5) (fg = p[i + 2]), (i += 2)
        else if (p[i] === 48 && p[i + 1] === 5) (bg = p[i + 2]), (i += 2)
        else if (p[i] === 39) fg = -1
        else if (p[i] === 49) bg = -1
      }
    } else if (m[2] !== undefined && m[2].trim()) seen.push({ fg, bg, ch: m[2] })
  }
  return seen
}

test("主题: at 256 colours and true colour the chosen theme's background is painted and every character reads; at 16 the terminal's own colours", async () => {
  for (const name of ["浅色", "dark", "high-contrast"]) {
    const env = { ...process.env, TSCOPE_THEME: name }
    const a = await start({ env, colors: "256" })
    await a.press("d")
    const theme = a.ui.vm.theme
    assert.ok(theme?.colors, name)
    // Everywhere the theme's background, but the cursor's row, which is the selection's, and the
    // bars of tasks by kind (design/v4 B3: cells painted 有对有错 / 全对 / 全错).
    const bgs = new Set<string>()
    for (let y = 0; y < 40; y++) for (let x = 0; x < 120; x += 7) bgs.add(String(a.t.cell(x, y).bg).toLowerCase())
    const [bg, sel] = [theme.colors.bg.toLowerCase(), theme.colors.sel.toLowerCase()]
    const bars = new Set(["line2", "ink", "bad"].map((k) => String(theme.colors[k]).toLowerCase()))
    assert.ok(bgs.has(bg) && bgs.has(sel), `${name}: ${[...bgs]}`)
    assert.ok([...bgs].every((b) => b === bg || b === sel || bars.has(b)), `${name}: ${[...bgs]}`)
    const cells = at256(a.t)
    assert.ok(cells.length > 50, `${name}: ${cells.length}`)
    for (const c of cells) {
      assert.ok(c.fg >= 0 && c.bg >= 0, `${name}: ${JSON.stringify(c)} drawn in the terminal's own colour`)
      // The rule between the panes and a box's edge are decoration, drawn faint (as on 会话 and 统计).
      if (RULES.includes(c.ch)) continue
      const r = contrast(rgbOf256(c.fg), rgbOf256(c.bg))
      assert.ok(r >= 4.5, `${name}: "${c.ch}" ${c.fg} on ${c.bg} contrast ${r.toFixed(2)}`)
    }
    const tc = await start({ env, colors: "truecolor" })
    await tc.press("d")
    assert.equal(String(tc.t.cell(0, 39).bg).toLowerCase(), bg)
  }
  // 16 colours: the theme is not used, the terminal's own colours are.
  const a = await start({ env: { ...process.env, TSCOPE_THEME: "dark" }, colors: "16" })
  assert.equal(a.t.cell(0, 39).bg, "default")
  assert.equal(a.t.cell(a.t.find("TrajScope")!.x, 0).fg, "default")
  // None chosen, and the terminal doesn't say its background: the terminal's own colours.
  const env = { ...process.env }
  delete env.TSCOPE_THEME
  const n = await start({ env, colors: "truecolor" })
  assert.equal(n.ui.vm.theme.follow, true)
  assert.equal(n.t.cell(0, 39).bg, "default")
  const title = (a: Awaited<ReturnType<typeof start>>) => String(a.t.cell(a.t.find("TrajScope")!.x, 0).fg).toLowerCase()
  assert.equal(title(n), "default")
  // It says: the built-in light or dark set by it, on its own background (nothing painted).
  const light = n.ui.vm.theme.light
  const dark = n.ui.vm.theme.dark
  for (const [bg, set] of [["#ffffff", light], ["#1e1e1e", dark]] as const) {
    for (const colors of ["truecolor", "256"] as const) {
      const f = await start({ env, colors, background: bg })
      assert.equal(title(f), set.ink.toLowerCase(), `${bg} ${colors}`)
      assert.equal(f.t.cell(0, 39).bg, "default", "the terminal's background is left as it is")
      for (const c of at256(f.t).filter(() => colors === "256")) {
        if (c.fg < 0) continue
        // Text 4.5:1; a mark (主页's small strips) is a graphic, 3:1 (WCAG 1.4.11).
        const need = MARKS.includes(c.ch) ? 3 : 4.5
        assert.ok(contrast(rgbOf256(c.fg), c.bg < 0 ? parseInt(bg.slice(1), 16) : rgbOf256(c.bg)) >= need, `${bg}: ${JSON.stringify(c)}`)
      }
    }
  }
  // A middling background neither set reads on: the terminal's own colours.
  const grey = await start({ env, colors: "truecolor", background: "#808080" })
  assert.equal(title(grey), "default")
  // 16 colours: the terminal's own whatever it says.
  const s16 = await start({ env, colors: "16", background: "#1e1e1e" })
  assert.equal(title(s16), "default")
})

test("回放 (on the session strip): space plays at the recorded pace, the core moves it on between asks, space pauses, Esc stops", async () => {
  const a = await start()
  await a.press("j", "enter", "1")
  assert.match(a.screen(), /空格 回放/)
  await a.press(" ")
  assert.match(a.screen(), /▶ 回放 1× · \d\d:\d\d:\d\d · /)
  assert.match(a.screen(), /空格 暂停或接着   \+ - 快慢/)
  assert.equal(a.ui.vm.page.replay.playing, true)
  assert.equal(a.ui.vm.page.page, "convo")
  // Faster, and the core moves it on while the app asks again (every 250 ms).
  await a.press("=", "=", "=", "=", "=", "=", "=")
  assert.equal(a.ui.vm.page.replay.speed, 1800)
  const first = a.ui.vm.page.replay.line
  await new Promise((r) => setTimeout(r, 1200))
  await a.idle()
  assert.notEqual(a.ui.vm.page.replay.line, first, "it moved on")
  // Space pauses it (or it got to the end already).
  if (a.ui.vm.page.replay.playing) await a.press(" ")
  assert.equal(a.ui.vm.page.replay.playing, false)
  assert.match(a.screen(), /(⏸ 回放停着|回放完了) 1800×/)
  await a.press("escape")
  assert.equal(a.ui.vm.page.replay, null)
  assert.match(a.screen(), /空格 回放/)
})

test("settings: on, the next model, the send box, 1–5, 字号; the key is not typed here", async () => {
  const config = join(dir, "config-settings")
  const a = await start({ config })
  await a.press(",")
  assert.equal(a.ui.vm.screen, "settings")
  // One page (one column in a terminal this narrow): 模型, 快捷键, 来源 (the test's own home),
  // 发送; 外观 further down shows when the cursor gets there.
  for (const t of ["模型", "快捷键", "来源", "发送"]) assert.match(a.screen(), new RegExp(t))
  assert.doesNotMatch(a.screen(), /外观/)
  assert.match(a.screen(), /模型功能\s+\[ \] 关/)
  assert.match(a.screen(), /API key\s+还没有（在桌面版的设置里填，或 tscope llm key）/)
  // (What earlier tests here sent to their stub is in this month too.)
  assert.match(a.screen(), /这个月花在模型上\s+\$\d+\.\d\d/)
  await a.press("enter")
  assert.match(a.screen(), /模型功能\s+\[x\] 打开/)
  await a.press("j", "j", "j", "j", "enter")
  assert.equal(a.ui.vm.page.model.model, "claude-sonnet-5-5")
  assert.match(readFileSync(join(config, "llm.toml"), "utf8"), /claude-sonnet-5-5/)
  await a.press("3", "enter")
  assert.equal(a.ui.vm.page.model.confirm_first, false)
  // 字号: in a box, where page keys are only letters.
  await a.press("4")
  assert.match(a.screen(), /外观[^\n]*\n\n *▌ 颜色\s+\[ \] 浅色  \[ \] 深色  \[x\] 跟系统/)
  await a.press("j", "enter")
  assert.equal(a.ui.vm.page.edit.field, "font")
  await a.press("backspace", "backspace")
  await a.type("18")
  assert.match(a.screen(), /字号\s+18▏/)
  await a.press("enter")
  assert.equal(a.ui.vm.page.edit, null)
  assert.match(readFileSync(join(config, "appearance.toml"), "utf8"), /font_size = 18/)
  // 快捷键: what the table holds; Enter opens it, Esc comes back to this row.
  await a.press("5")
  assert.match(a.screen(), /\d+ 个动作 · 都是默认的 · 标注键 4 个/)
  await a.press("enter")
  assert.match(a.screen(), /设置 › 快捷键/)
  await a.press("escape")
  assert.equal(a.ui.vm.page.center, null)
  assert.equal(a.ui.vm.page.rows[a.ui.vm.cursor].id, "keys")
  await a.press("escape")
  assert.equal(a.ui.vm.screen, "home")
})

test("设置 › 快捷键 (v4 6b): a search, a clash and its swap offered, a new key saved and used in the reader; keys.json from the other app read on the next key", async () => {
  const config = join(dir, "config-keys")
  const a = await start({ config, columns: 213 })
  await a.press(",", "5", "enter")
  assert.match(a.screen(), /设置 › 快捷键/)
  const c = () => a.ui.vm.page.center
  // A search by name: letters are typed into it, not keys.
  await a.press("/")
  assert.equal(c().stage, "search")
  await a.type("下一回合")
  await a.press("enter")
  assert.equal(c().rows[c().row].id, "reader.next_turn")
  // c is 复制's: said on the spot, nothing changes until Enter (swap) or Esc.
  await a.press("enter", "c")
  assert.equal(c().stage, "conflict")
  assert.match(a.screen(), /c 已经是「复制」的键/)
  await a.press("escape")
  assert.equal(c().stage, "browse")
  assert.ok(!existsSync(join(config, "keys.json")))
  // x is free: taken and saved.
  await a.press("enter", "x")
  assert.match(a.screen(), /改过 · 默认 \]/)
  assert.deepEqual(JSON.parse(readFileSync(join(config, "keys.json"), "utf8")).keys, { "reader.next_turn": ["x"] })
  // Esc clears the search, Esc again is 设置; in a reader x is the next turn, ] nothing.
  await a.press("escape", "escape")
  assert.equal(a.ui.vm.page.rows[a.ui.vm.cursor].id, "keys")
  assert.match(a.screen(), /改过 1 个/)
  await a.press("h", "j", "enter", "2", "[")
  const t0 = a.ui.vm.page.turn
  await a.press("x")
  assert.equal(a.ui.vm.page.turn, t0 + 1)
  await a.press("]")
  assert.equal(a.ui.vm.page.turn, t0 + 1)
  // The desktop app writes keys.json: the next key here is read with it.
  writeFileSync(join(config, "keys.json"), JSON.stringify({ version: 1, keys: { "reader.next_turn": ["z"] } }))
  await a.press("[", "z")
  assert.equal(a.ui.vm.page.turn, t0 + 1)
  await a.press("[", "x")
  assert.equal(a.ui.vm.page.turn, t0)
})

test("judge columns: the page, and a trial refused without enough labels (nothing sent)", async () => {
  const empty = await start()
  await empty.press("p")
  assert.equal(empty.ui.vm.screen, "judges")
  // 一列都还没有 (v4 6e): what a column is, what it needs; the column is written without the
  // model (12-24 3B), the trial waits for it.
  assert.match(empty.screen(), /一列是一个是非问题/)
  assert.match(empty.screen(), /模型功能：没打开/)
  assert.match(empty.screen(), /n 加一列判定 +试跑要先打开模型（设置 › 模型）/)
  await empty.press("n")
  assert.notEqual(empty.ui.vm.page.new, null)
  assert.equal(empty.ui.vm.page.failed ?? null, null)
  const data = mkdtempSync(join(tmpdir(), "tscope-tui-judge-"))
  execFileSync("cp", ["-r", index, join(data, "index")])
  const bodies: string[] = []
  const server = createServer((req, res) => {
    req.on("data", (c) => bodies.push(String(c)))
    req.on("end", () => res.end("{}"))
  })
  await new Promise<void>((r) => server.listen(0, "127.0.0.1", r))
  const port = (server.address() as AddressInfo).port
  const config = join(dir, "config-judge")
  mkdirSync(config, { recursive: true })
  writeFileSync(
    join(config, "llm.toml"),
    `enabled = true\n\n[provider]\nkind = "anthropic"\nbase_url = "http://127.0.0.1:${port}"\nmodel = "claude-opus-5-5"\ncontext_tokens = 1000000\nmax_output = 16000\nprice_in = 4.0\nprice_out = 20.0\n`,
  )
  const env = { ...process.env, TSCOPE_LLM_KEY: "fake-key", TSCOPE_DATA_DIR: join(data, "index"), TSCOPE_CONFIG_DIR: config }
  execFileSync(bin, ["judge", "new", "改测试", "这条轨迹改过测试文件吗？", "--yes-code", "fail", "--no-code", "pass"], { env })
  try {
    const core = new Rpc(bin, ["--data", join(data, "index"), "--utc-offset", "+00:00", "--config", config, "--home", join(data, "home")], env)
    const made = createApp(core, () => {})
    const t = createTestApp({ ...made.app, columns: 120, rows: 40 })
    open.push({ core: { close: () => (made.stop(), core.close()) } as Rpc, t, idle: made.idle })
    await made.idle()
    const press = async (k: string) => {
      t.press(k)
      await made.idle()
      t.frame.redraw()
      t.settle()
    }
    await press("p")
    const screen = () => t.screen().join("\n")
    assert.match(screen(), /判定列  1 列/)
    assert.match(made.ui.vm.page.judges[0].sub, /本机会话 · 还没试跑，还没有你标过的/)
    assert.match(screen(), /这条轨迹改过测试文件吗/)
    assert.match(screen(), /✓ 问题  ────  2 在你标过的 0 条上试跑/)
    assert.match(screen(), /各要至少 5 条才能试跑/, screen())
    assert.doesNotMatch(screen(), /先看要发什么/)
    await press("enter")
    assert.match(made.ui.vm.page.failed, /各要至少 5 条才能试跑/)
    assert.equal(bodies.length, 0)
    await press("tab")
    assert.equal(made.ui.vm.page.tab, "trial")
    assert.match(screen(), /还没有你标过的（“是”= fail，“否”= pass）/)
    // 加一列: the question typed (letters are not page keys), then the labels.
    await press("n")
    for (const ch of "hj 改过吗") {
      t.type(ch)
      await made.idle()
    }
    t.frame.redraw()
    t.settle()
    assert.match(screen(), /加一列判定/)
    assert.match(screen(), /hj 改过吗/)
    await press("enter")
    assert.match(screen(), /加一列判定 · 2 \/ 3 哪个标注算“是”/)
    assert.match(screen(), /b  失败 +标过 0 条/)
    await press("j")
    await press("enter")
    assert.match(screen(), /3 \/ 3 哪个标注算“否”/)
    assert.match(screen(), /“是”= 失败/)
    await press("enter")
    assert.equal(made.ui.vm.page.stage, "idle", screen())
    assert.equal(made.ui.vm.page.name, "hj 改过吗")
    assert.match(screen(), /判定列  2 列/)
    assert.equal(made.ui.vm.page.judges.length, 2)
    await press("escape")
    assert.equal(made.ui.vm.screen, "home")
  } finally {
    server.close()
  }
})

test("第一次打开 (v4 6e): an empty index starts on it, the index built behind; a missing source, a folder typed with Tab, home", async () => {
  const home = mkdtempSync(join(tmpdir(), "tscope-tui-first-"))
  const projects = join(home, ".claude", "projects", "-work-demo")
  mkdirSync(projects, { recursive: true })
  copyFileSync(join(root, "fixtures", "claude_code", "basic.jsonl"), join(projects, "basic.jsonl"))
  // Moved away: a folder of sessions under ~/backup (and one of something else beside it).
  mkdirSync(join(home, "backup", "old-runs", "-work-demo"), { recursive: true })
  copyFileSync(join(root, "fixtures", "claude_code", "messy.jsonl"), join(home, "backup", "old-runs", "-work-demo", "messy.jsonl"))
  mkdirSync(join(home, "backup", "notes"), { recursive: true })
  const config = join(home, "config")
  const a = await start({ data: join(home, "index"), home, config })
  assert.equal(a.ui.vm.screen, "first")
  assert.equal(a.ui.vm.page.finished, true, a.screen())
  assert.match(a.screen(), /找到了这些会话/)
  assert.match(a.screen(), /Claude Code +1\b/)
  assert.match(a.screen(), /没找到这个目录 +放在别处？添加目录 a +不用 Codex 就不管它/)
  assert.match(a.screen(), /已经可以看了/)
  assert.equal(a.ui.vm.page.recent.length, 1)
  // a: a path box; letters are typed, Tab completes as far as the folders agree.
  await a.press("a")
  await a.type("~/back")
  await a.press("tab")
  assert.equal(a.ui.vm.page.path, "~/backup/")
  await a.type("o")
  await a.press("tab")
  assert.equal(a.ui.vm.page.path, "~/backup/old-runs/")
  assert.match(a.screen(), /添加目录 +▏~\/backup\/old-runs\/▏/)
  await a.press("enter")
  assert.equal(a.ui.vm.page.path, null)
  assert.match(a.screen(), /我加的目录/)
  assert.match(readFileSync(join(config, "sources.toml"), "utf8"), /backup\/old-runs/)
  assert.equal(a.ui.vm.page.recent.length, 2, a.screen())
  await a.press("enter")
  assert.equal(a.ui.vm.screen, "home")
  // Nothing anywhere: 主页 says one line, where to add a folder.
  const none = mkdtempSync(join(tmpdir(), "tscope-tui-none-"))
  const b = await start({ data: join(none, "index"), home: none, config: join(none, "config") })
  assert.equal(b.ui.vm.screen, "first")
  await b.press("enter")
  assert.match(b.screen(), /没找到会话。去设置 › 来源添加目录（按 , 进设置，再按 a 添加）/)
})

test("搜不到 (v4 6e): how many sessions had none, whether the filters hide any, what to try", async () => {
  const a = await start()
  await a.press("s")
  await a.type("kubernetes rollout")
  await a.idle()
  assert.match(a.ui.vm.page.nohit.title, /^\d+ 个会话里没有“kubernetes rollout”$/)
  assert.match(a.screen(), /个会话里没有“kubernetes rollout”/)
  assert.match(a.screen(), /少打几个字再找/)
})

// 05 M6-2: Ctrl+E (导出) as a terminal sends it — the byte 0x05, no keyboard protocol — reaches
// the core as `ctrl+e`; a plain e stays a letter.
test("the reader's export sheet is drawn over it; Esc closes it, nothing written", async () => {
  const exports = join(dir, "exports")
  mkdirSync(exports, { recursive: true })
  const a = await start({ env: { ...process.env, TSCOPE_EXPORT_DIR: exports } })
  await a.press("j", "enter")
  assert.equal(a.ui.vm.screen, "reader")
  await a.press("ctrl+e")
  assert.ok(a.ui.vm.export, a.screen())
  assert.match(a.screen(), /这一条轨迹/)
  assert.match(a.screen(), /HTML/)
  await a.press("escape")
  assert.equal(a.ui.vm.export, null)
  assert.equal(a.ui.vm.screen, "reader")
  assert.doesNotMatch(a.screen(), /这一条轨迹/)
  assert.deepEqual(readdirSync(exports), [])
})

test("ctrl+e from the terminal's bytes", () => {
  const keys = createKeyReader().read("\x05e")
  assert.deepEqual(keys.map(keyName), ["ctrl+e", "e"])
  assert.equal(keyName(createKeyReader().read("\x03")[0]), "ctrl+c")
})
