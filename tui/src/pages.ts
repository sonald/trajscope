// Each page drawn from the core's view model (05 M4-3), in the v0.3 manner: one line per item,
// secondary text faint, red only for failures, the cursor in reverse.
import { type Frame, paint, split, text, truncate, widthOf } from "tui"
import type { Json } from "./rpc.ts"
import type { Ui } from "./app.ts"

interface Rect {
  x: number
  y: number
  columns: number
  rows: number
}

interface Styles {
  /** Text with no other style: the theme's ink on its background, or the terminal's own. */
  base: any
  muted: any
  bold: any
  sel: any
  bad: any
  accent: any
}

/** What text with no style of its own is drawn in, this frame. */
let base: any = undefined

function hex(s: string): number {
  return parseInt(s.slice(1), 16)
}

const CUBE = [0, 95, 135, 175, 215, 255]

/** The colour a 256-colour terminal shows for `#rrggbb`: tui's renderer's reduction. */
function at256(c: number): number {
  const ch = [(c >> 16) & 0xff, (c >> 8) & 0xff, c & 0xff]
  const lv = ch.map((v) => CUBE.reduce((b, x, i) => (Math.abs(x - v) < Math.abs(CUBE[b] - v) ? i : b), 0))
  const cubeDist = ch.reduce((d, v, i) => d + (CUBE[lv[i]] - v) ** 2, 0)
  const gray = Math.max(0, Math.min(23, Math.round((ch.reduce((a, b) => a + b, 0) / 3 - 8) / 10)))
  const g = 8 + gray * 10
  const grayDist = ch.reduce((d, v) => d + (g - v) ** 2, 0)
  return grayDist < cubeDist ? g * 0x010101 : (CUBE[lv[0]] << 16) | (CUBE[lv[1]] << 8) | CUBE[lv[2]]
}

function luminance(c: number): number {
  return [16, 8, 0]
    .map((s) => ((c >> s) & 0xff) / 255)
    .map((x) => (x <= 0.04045 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4))
    .reduce((acc, x, k) => acc + x * [0.2126, 0.7152, 0.0722][k], 0)
}

/** WCAG contrast of two colours as the terminal shows them. */
function contrast(a: string, b: string, depth: string): number {
  const [x, y] = [a, b].map(hex).map((c) => (depth === "256" ? at256(c) : c)).map(luminance)
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05)
}

/** The styles for this frame (06 M6-12, `vm.theme`), at 256 colours and true colour:
 *  - a chosen theme: its colours, with its background painted under everything;
 *  - none chosen, and the terminal has said what its background is: the built-in light or dark
 *    set by that background (02 §8.3), on the terminal's own background, each colour only where
 *    it reads there (else the terminal's own);
 *  - otherwise, and always at 16 colours: the terminal's own colours, which follow its light or
 *    dark. */
function styles(frame: Frame, ui: Ui): Styles {
  const t = ui.vm?.theme
  const deep = ui.colors === "truecolor" || ui.colors === "256"
  if (t?.colors && deep) {
    const c = t.colors
    const on = (o: object) => frame.styles.style({ fg: c.ink, bg: c.bg, ...o })
    base = on({})
    return {
      base,
      muted: on({ fg: c.muted }),
      bold: on({ bold: true }),
      sel: frame.styles.style({ fg: c.ink, bg: c.sel }),
      bad: on({ fg: c.bad }),
      accent: on({ fg: c.accent }),
    }
  }
  const own: Styles = {
    base: undefined,
    muted: frame.theme.muted,
    bold: frame.styles.style({ bold: true }),
    sel: frame.styles.style({ inverse: true }),
    bad: frame.styles.style({ fg: 1 }),
    accent: frame.styles.style({ fg: 4 }),
  }
  const bg = frame.background
  base = undefined
  if (!t?.follow || !deep || !bg || !/^#[0-9a-fA-F]{6}$/.test(bg)) return own
  const c = luminance(hex(bg)) < 0.2 ? t.dark : t.light
  const reads = (fg: string, on = bg) => contrast(fg, on, ui.colors) >= 4.5
  const fg = (k: string, o: object, fallback: any) => (reads(c[k]) ? frame.styles.style({ fg: c[k], ...o }) : fallback)
  const ink = reads(c.ink)
  base = ink ? frame.styles.style({ fg: c.ink }) : undefined
  const selOk = ink && reads(c.ink, c.sel) && (ui.colors !== "256" || at256(hex(c.sel)) !== at256(hex(bg)))
  return {
    base,
    muted: fg("muted", {}, own.muted),
    bold: ink ? frame.styles.style({ fg: c.ink, bold: true }) : own.bold,
    sel: selOk ? frame.styles.style({ fg: c.ink, bg: c.sel }) : own.sel,
    bad: fg("bad", {}, own.bad),
    accent: fg("accent", {}, own.accent),
  }
}

/** Text clipped to a width. */
function put(frame: Frame, x: number, y: number, s: string, width: number, style?: any) {
  if (width <= 0) return
  text(frame, x, y, truncate(s ?? "", width), style ?? base)
}

/** `left` with `right` flush against the right edge. */
function line(frame: Frame, r: Rect, y: number, left: string, right: string, st: Styles, style?: any, rightStyle?: any) {
  const rw = widthOf(right ?? "")
  put(frame, r.x, y, left, r.columns - rw - (rw ? 2 : 0), style)
  if (rw) put(frame, r.x + r.columns - rw, y, right, rw, rightStyle ?? style ?? st.muted)
}

const SCREENS: [string, string, string][] = [
  ["home", "主页", "h"],
  ["sessions", "会话", "s"],
  ["datasets", "数据集", "d"],
  ["stats", "统计", "t"],
  ["judges", "判定列", "p"],
  ["review", "审查", "r"],
  ["settings", "设置", ","],
]

export function draw(frame: Frame, ui: Ui) {
  const st = styles(frame, ui)
  if (st.base !== undefined) paint(frame, frame.rect, st.base)
  const [top, body, foot] = split(frame.rect, "rows", [1, -1, 1]) as Rect[]
  const vm = ui.vm
  if (!vm) {
    put(frame, 0, 0, "正在连接 tscope serve……", frame.rect.columns, st.muted)
    return
  }
  // The top line: the app and its pages.
  if (vm.screen !== "reader") {
    put(frame, top.x + 1, top.y, "TrajScope 轨迹镜", 20, st.bold)
    let x = top.x + 20
    for (const [id, name, key] of (vm.nav ?? SCREENS) as [string, string, string][]) {
      const on = vm.screen === id || (id === "datasets" && (vm.screen === "tasks" || vm.screen === "group" || vm.screen === "compare"))
      const label = `${name} ${key}`
      put(frame, x, top.y, label, widthOf(label), on ? st.bold : st.muted)
      x += widthOf(label) + 3
    }
  }
  const inner: Rect = { x: body.x + 2, y: body.y + 1, columns: body.columns - 4, rows: body.rows - 1 }
  switch (vm.screen) {
    case "home":
      home(frame, inner, vm, st)
      break
    case "sessions":
      sessions(frame, inner, vm, st)
      break
    case "datasets":
      datasets(frame, inner, vm, st)
      break
    case "tasks":
      tasks(frame, inner, vm, st)
      break
    case "group":
      group(frame, inner, vm, st)
      break
    case "stats":
      stats(frame, inner, vm, st)
      break
    case "compare":
      compare(frame, inner, vm, st)
      break
    case "settings":
      settings(frame, inner, vm, st)
      break
    case "judges":
      judges(frame, inner, vm, st)
      break
    case "review":
      review(frame, inner, vm, st)
      break
    case "reader":
      reader(frame, { x: body.x, y: top.y, columns: body.columns, rows: body.rows + 1 }, ui, st)
      break
  }
  if (vm.export) exportBox(frame, body, vm.export, st)
  if (vm.tql_ask) tqlAskBox(frame, body, vm.tql_ask, vm.screen, st)
  if (vm.hub_open) hubOpenBox(frame, body, vm.hub_open, st)
  // The bottom line: what went wrong, else the keys.
  const msg = ui.error ?? vm.notice
  if (msg) put(frame, foot.x + 1, foot.y, msg, foot.columns - 2, st.bad)
  else if (vm.page?.marked) put(frame, foot.x + 1, foot.y, vm.page.marked, foot.columns - 2, st.accent)
  else put(frame, foot.x + 1, foot.y, hints(vm), foot.columns - 2, st.muted)
}

function hints(vm: Json): string {
  if (vm.export) return vm.export.help
  if (vm.tql_ask) return vm.tql_ask.help
  if (vm.hub_open) return vm.hub_open.help
  const ask = vm.ask_tql ? " · a 用一句话问" : ""
  switch (vm.screen) {
    case "home":
      return "j/k 移动 · Enter 打开 · / 搜索全部会话 · Ctrl+C 退出"
    case "sessions":
      return "打字就搜 · ↑/↓ 移动 · Enter 打开 · Ctrl+E 导出 · Esc 清空或回主页"
    case "datasets":
      return "j/k 移动 · Enter 打开 · o 打开 HuggingFace 数据集 · Esc 回主页"
    case "tasks":
      return "j/k 移动 · Tab 换页签 · Enter 看这道题的采样 · Ctrl+E 导出 · Backspace 回数据集"
    case "group":
      return "←/→ 或 j/k 选采样 · Enter 打开 · Backspace 回题目表"
    case "settings":
      return "j/k 移动 · Enter 改 · Esc 回主页"
    case "judges": {
      const p = vm.page
      if (p?.stage === "confirm") return "Enter 发送 · Esc 取消"
      if (p?.stage === "running") return "正在运行 · Esc 停下（已有的回答会留着，再运行会接着做）"
      if (p?.stage === "planning") return "正在算要发多少 · Esc 不做了"
      if (p?.stage === "new")
        return p.new?.step === "question" ? "写一个是非问题 · Enter 下一步 · Esc 不加了" : "j/k 选标注 · Enter 选定 · Esc 上一步"
      const next = p?.next ? ` · Enter ${p.next}` : ""
      return `j/k 换判定列 · Tab 换页签${next} · n 加一列 · Esc 回主页`
    }
    case "review":
      return vm.editing ? "改查询（要有 traj_id 列）· Enter 运行 · Esc 不改了" : `j/k 移动（往下就是跳过）· Enter 打开去标 · / 改查询${ask} · Ctrl+E 导出 · Esc 回主页`
    case "stats":
      return vm.editing ? "改查询 · Enter 运行 · Esc 不改了" : `/ 改查询${ask} · w 周 · m 月 · j/k 移动 · Enter 打开`
    case "reader": {
      if (vm.page?.note) return "打字写笔记 · Enter 记下（清空再 Enter 就删掉）· Esc 不改了"
      const a = vm.page?.ask
      if (a) return ASK_HINTS[a.stage] ?? ""
      const ask = vm.page?.llm ? " · a 问这条会话" : ""
      if (vm.page?.page === "timeline")
        return vm.page.replay ? "空格 暂停或接着 · + − 快慢 · Enter 看这一步 · Esc 停 · 1–5 换页" : "空格 按记录的节奏回放 · 1–5 换页 · [ ] 回合"
      return `j/k 移动 · Enter 展开 · [ ] 回合 · n/p 值得看的地方 · 1–5 换页 · Ctrl+E 导出 · g/b/u/i 标注 · m 笔记${ask}`
    }
    default:
      return "j/k 移动 · Enter 打开 · Esc 回主页"
  }
}

const ASK_HINTS: Record<string, string> = {
  typing: "打字提问 · Enter 发送前先看一眼 · Esc 关掉",
  confirm: "Enter 发送 · 空格 这个项目以后不用再问 · Esc 取消",
  waiting: "正在等模型回答 · Esc 关掉（答案到了会存下来）",
  answer: "1–9 跳到依据 · a 接着问 · Esc 关掉",
  failed: "a 重新问 · Esc 关掉",
}

/** Lines of at most `width` columns. */
function wrap(s: string, width: number): string[] {
  const out: string[] = []
  for (const para of String(s ?? "").split("\n")) {
    let cur = ""
    let w = 0
    for (const ch of para) {
      const cw = widthOf(ch)
      if (w + cw > width && cur) {
        out.push(cur)
        cur = ""
        w = 0
      }
      cur += ch
      w += cw
    }
    out.push(cur)
  }
  return out
}

/** 设置: the model, and when to show the send box. The key is not typed here. */
function settings(frame: Frame, r: Rect, vm: Json, st: Styles) {
  let y = r.y
  title(frame, r, y++, "设置", st)
  const m = vm.page?.model
  if (!m) {
    put(frame, r.x, y + 1, "找不到配置目录（TSCOPE_CONFIG_DIR）", r.columns, st.muted)
    return
  }
  y++
  put(frame, r.x, y++, "模型  用你自己的 API key。没打开 LLM 功能时，什么都不会发出去。", r.columns, st.muted)
  y++
  const values = [
    m.enabled ? "开" : "关",
    m.kind === "anthropic" ? "Anthropic" : "OpenAI 兼容",
    m.model || "（没填）",
    m.confirm_first ? "开 · 第一次在一个项目里用时，先给我看发什么、多少钱" : "关",
  ]
  vm.page.rows.forEach((name: string, i: number) => {
    const on = i === vm.cursor
    put(frame, r.x, y++, `${on ? "›" : " "} ${name}${" ".repeat(Math.max(2, 18 - widthOf(name)))}${values[i]}`, r.columns, on ? st.sel : undefined)
  })
  y++
  put(frame, r.x, y++, `  地址              ${m.base_url}`, r.columns, st.muted)
  const key = m.key_set || m.key.startsWith("用环境") ? m.key : `${m.key}（在桌面版的设置里填，或 tscope llm key）`
  put(frame, r.x, y++, `  API key           ${key}`, r.columns, m.ready || !m.enabled ? st.muted : st.bad)
  if (m.confirmed) put(frame, r.x, y++, `  ${m.confirmed} 个项目勾了“以后不用再问”`, r.columns, st.muted)
  y++
  put(frame, r.x, y, m.ready ? "阅读器里按 a 问这条会话，s 让模型写回合摘要。" : "打开并给了 key 之后，阅读器里才有问这条会话。", r.columns, st.muted)
}

/** 判定列 (05 M5-7, board Data-judge): the answers beside people's labels, and the three steps. */
function judges(frame: Frame, r: Rect, vm: Json, st: Styles) {
  const p = vm.page
  let y = r.y
  if (p?.new) {
    newJudge(frame, r, p, st)
    return
  }
  if (!p || p.judges.length === 0) {
    title(frame, r, y++, "判定列", st)
    y++
    put(frame, r.x, y++, "还没有判定列。一列是一个是非问题，先在人工标过的轨迹上试跑，过线才能对全部运行。", r.columns, st.muted)
    put(frame, r.x, y++, "按 n 加一列", r.columns, st.muted)
    if (p?.failed) put(frame, r.x, y++, p.failed, r.columns, st.bad)
    return
  }
  title(frame, r, y++, `判定列：${p.name}`, st)
  let x = r.x
  p.judges.forEach((j: Json, i: number) => {
    const label = `${j.name} · ${j.state}`
    put(frame, x, y, label, r.columns - (x - r.x), i === p.at ? st.sel : st.muted)
    x += widthOf(label) + 3
  })
  y += 2
  const side = Math.min(44, Math.floor(r.columns * 0.4))
  const left: Rect = { x: r.x, y, columns: r.columns - side - 3, rows: r.rows - (y - r.y) }
  const right: Rect = { x: r.x + r.columns - side, y, columns: side, rows: left.rows }
  // The table.
  let ly = left.y
  const names = ["all", "trial", "disagree"]
  let tx = left.x
  p.tabs.forEach((t: [string, number], i: number) => {
    const label = names[i] === "trial" ? t[0] : `${t[0]} ${t[1]}`
    put(frame, tx, ly, label, left.columns - (tx - left.x), p.tab === names[i] ? st.bold : st.muted)
    tx += widthOf(label) + 3
  })
  ly += 2
  const cw = Math.max(10, left.columns - 34)
  const head = `${truncate("轨迹", cw).padEnd(cw)}  人工  模型写的          和人工比`
  put(frame, left.x, ly++, head, left.columns, st.muted)
  if (p.rows.length === 0) put(frame, left.x, ly++, p.tab === "all" ? "还没有回答" : "没有", left.columns, st.muted)
  for (const row of p.rows) {
    if (ly >= left.y + left.rows) break
    const name = truncate(row.title, cw)
    const ans = `${row.answer}${row.steps ? " " + row.steps : ""}`
    const l = `${name}${" ".repeat(Math.max(0, cw - widthOf(name)))}  ${(row.human || "").padEnd(4)}  ${truncate(ans, 16)}${" ".repeat(Math.max(0, 16 - widthOf(truncate(ans, 16))))}  `
    put(frame, left.x, ly, l, left.columns)
    put(frame, left.x + widthOf(l), ly++, row.agree, left.columns - widthOf(l), row.agree === "不一致" ? st.bad : st.muted)
  }
  // The steps.
  let ry = right.y
  const head2 = (s: string) => put(frame, right.x, ry++, s, right.columns, st.bold)
  const kv = (k: string, v: string, note = "") =>
    line(frame, right, ry++, `  ${k}`, note ? `${v}（${note}）` : v, st, undefined, undefined)
  head2("问题")
  for (const l of wrap(p.question, right.columns - 2).slice(0, 4)) put(frame, right.x + 2, ry++, l, right.columns - 2)
  put(frame, right.x + 2, ry++, p.codes, right.columns - 2, st.muted)
  ry++
  head2("在人工标过的轨迹上试跑")
  if (p.trial) {
    kv("一致", p.trial.agree)
    kv("判“是”的准确率", p.trial.precision, p.trial.precision_bar)
    kv("“是”的召回率", p.trial.recall, p.trial.recall_bar)
    for (const l of wrap(`${p.trial.passed ? "✓ " : ""}${p.trial.why}`, right.columns - 2).slice(0, 2))
      put(frame, right.x + 2, ry++, l, right.columns - 2, p.trial.passed ? undefined : st.bad)
  } else put(frame, right.x + 2, ry++, "还没试跑", right.columns - 2, st.muted)
  ry++
  head2("对全部运行")
  if (p.counts.some((c: [string, number]) => c[1] > 0))
    put(frame, right.x + 2, ry++, p.counts.map((c: [string, number]) => `${c[0]} ${c[1]}`).join(" · "), right.columns - 2)
  if (p.model) kv("模型", p.model)
  if (p.progress) put(frame, right.x + 2, ry++, `正在运行 ${p.progress[0]} / ${p.progress[1]}`, right.columns - 2, st.accent)
  else if (p.stage === "planning") put(frame, right.x + 2, ry++, "正在算要发多少……", right.columns - 2, st.muted)
  else if (!p.llm) put(frame, right.x + 2, ry++, "LLM 功能没打开（, 去设置）：只能看", right.columns - 2, st.muted)
  else if (p.next) put(frame, right.x + 2, ry++, `Enter ${p.next}`, right.columns - 2, st.bold)
  for (const [m, style] of [[p.last, st.muted], [p.failed, st.bad]] as [string, any][])
    if (m) for (const l of wrap(m, right.columns - 2).slice(0, 3)) put(frame, right.x + 2, ry++, l, right.columns - 2, style)
  if (p.stage === "confirm" && p.send) judgeBox(frame, r, p.send, st)
}

/** 加一列: the question, then which label means 是 and which 否. */
function newJudge(frame: Frame, r: Rect, p: Json, st: Styles) {
  const n = p.new
  let y = r.y
  title(frame, r, y++, "加一列判定", st)
  y++
  put(frame, r.x, y++, "问题", r.columns, st.bold)
  const q = n.step === "question" ? `${n.draft}▏` : n.draft
  for (const l of wrap(q, r.columns - 2).slice(0, 3)) put(frame, r.x + 2, y++, l, r.columns - 2)
  put(frame, r.x + 2, y++, "回答是、否或说不清，并写出依据的步骤。", r.columns - 2, st.muted)
  y++
  if (n.step !== "question") {
    put(frame, r.x, y++, n.step === "yes" ? "人工标了哪个标注，算“是”" : `“是”= ${n.yes}；哪个标注算“否”`, r.columns, st.bold)
    n.codes.forEach((c: string, i: number) => {
      const on = i === n.pick
      put(frame, r.x, y++, `${on ? "›" : " "} ${c}`, r.columns, on ? st.sel : undefined)
    })
    y++
    put(frame, r.x, y++, "试跑用整条轨迹上标了这两个标注的会话，“是”“否”各至少 5 条。", r.columns, st.muted)
  }
  if (p.failed) put(frame, r.x, y++, p.failed, r.columns, st.bad)
}

function judgeBox(frame: Frame, area: Rect, s: Json, st: Styles) {
  const w = Math.min(area.columns - 8, 76)
  const inner = w - 4
  const body: [string, any][] = []
  body.push([s.what, undefined])
  body.push(["", undefined])
  body.push([`大小  ${s.size}`, undefined])
  body.push([`发给  ${s.to}`, undefined])
  if (s.note) for (const l of wrap(s.note, inner)) body.push([l, st.muted])
  body.push(["", undefined])
  body.push(["Enter 发送 · Esc 取消", st.bold])
  const h = Math.min(area.rows - 2, body.length + 4)
  const x = area.x + Math.floor((area.columns - w) / 2)
  const y0 = area.y + Math.max(1, Math.floor((area.rows - h) / 2))
  for (let i = 0; i < h; i++) {
    const edge = i === 0 ? `┌${"─".repeat(w - 2)}┐` : i === h - 1 ? `└${"─".repeat(w - 2)}┘` : `│${" ".repeat(w - 2)}│`
    text(frame, x, y0 + i, edge, st.muted)
  }
  put(frame, x + 2, y0 + 1, "发送给模型之前", inner, st.bold)
  body.slice(0, h - 4).forEach(([l, style], i) => put(frame, x + 2, y0 + 3 + i, l, inner, style))
}

/** 导出 (05 M6-2): what, how many, which format, where; nothing is written before Enter. */
function exportBox(frame: Frame, area: Rect, s: Json, st: Styles) {
  const w = Math.min(area.columns - 8, 84)
  const inner = w - 4
  const body: [string, any][] = []
  for (const l of wrap(s.what, inner)) body.push([l, undefined])
  body.push(["", undefined])
  body.push([`大小  ${s.size}`, undefined])
  body.push([`格式  ${s.formats.map(([n, on]: [string, boolean]) => (on ? `[${n}]` : n)).join("  ")}`, undefined])
  body.push([`写到  ${s.to}`, undefined])
  if (s.changes) for (const [i, l] of wrap(s.changes, inner - 6).entries()) body.push([`${i ? "      " : "脱敏  "}${l}`, undefined])
  body.push(["", undefined])
  for (const l of wrap(s.redaction, inner)) body.push([l, st.muted])
  if (s.result) {
    body.push(["", undefined])
    for (const l of wrap(s.result, inner)) body.push([l, s.stage === "failed" ? st.bad : undefined])
  }
  body.push(["", undefined])
  body.push([s.help, st.bold])
  const h = Math.min(area.rows - 2, body.length + 4)
  const x = area.x + Math.floor((area.columns - w) / 2)
  const y0 = area.y + Math.max(1, Math.floor((area.rows - h) / 2))
  for (let i = 0; i < h; i++) {
    const edge = i === 0 ? `┌${"─".repeat(w - 2)}┐` : i === h - 1 ? `└${"─".repeat(w - 2)}┘` : `│${" ".repeat(w - 2)}│`
    text(frame, x, y0 + i, edge, st.muted)
  }
  put(frame, x + 2, y0 + 1, s.stage === "done" ? "导出好了" : "导出", inner, st.bold)
  body.slice(0, h - 4).forEach(([l, style], i) => put(frame, x + 2, y0 + 3 + i, l, inner, style))
}

/** 用一句话问 (M6-6): the sentence, then what goes out, then the wait or what went wrong. */
function tqlAskBox(frame: Frame, area: Rect, a: Json, screen: string, st: Styles) {
  const w = Math.min(area.columns - 8, 76)
  const inner = w - 4
  const body: [string, any][] = []
  if (a.stage === "typing") {
    for (const l of wrap(`${a.draft}▏`, inner).slice(0, 3)) body.push([l, undefined])
    body.push(["", undefined])
    for (const l of wrap("生成的查询会填进页面的查询框，看过、改过再按 Enter 运行。", inner)) body.push([l, st.muted])
  } else {
    for (const l of wrap(`你问：${a.asked}`, inner).slice(0, 3)) body.push([l, undefined])
    body.push(["", undefined])
    if (a.stage === "confirm" && a.send) {
      body.push(["发给模型之前，什么都不会发出去：", st.muted])
      for (const p of a.send.parts) for (const l of wrap(p, inner - 2)) body.push([`  ${l}`, undefined])
      body.push([`大小  ${a.send.size}`, undefined])
      body.push([`发给  ${a.send.to}`, undefined])
      body.push([`${a.never_again ? "[x]" : "[ ]"} 以后不用再问`, st.muted])
    } else if (a.stage === "waiting") body.push(["正在生成查询……", st.muted])
    else if (a.failed) for (const l of wrap(a.failed, inner).slice(0, 4)) body.push([l, st.bad])
  }
  body.push(["", undefined])
  body.push([a.help, st.bold])
  const h = Math.min(area.rows - 2, body.length + 4)
  const x = area.x + Math.floor((area.columns - w) / 2)
  const y0 = area.y + Math.max(1, Math.floor((area.rows - h) / 2))
  for (let i = 0; i < h; i++) {
    const edge = i === 0 ? `┌${"─".repeat(w - 2)}┐` : i === h - 1 ? `└${"─".repeat(w - 2)}┘` : `│${" ".repeat(w - 2)}│`
    text(frame, x, y0 + i, edge, st.muted)
  }
  const head = a.stage === "confirm" ? "发送给模型之前" : screen === "review" ? "用一句话说要审查哪些轨迹" : "用一句话说要统计哪些会话"
  put(frame, x + 2, y0 + 1, head, inner, st.bold)
  body.slice(0, h - 4).forEach(([l, style], i) => put(frame, x + 2, y0 + 3 + i, l, inner, style))
}

/** 打开 HuggingFace 数据集 (06 M6-8): the name; what the first rows are recognised as and
 *  what the mapping makes of them; in 改映射 one row per field, the chosen one marked. */
function hubOpenBox(frame: Frame, area: Rect, h: Json, st: Styles) {
  const w = Math.min(area.columns - 8, 84)
  const inner = w - 4
  const body: [string, any][] = []
  body.push([`数据集  ${h.name}${h.typing && !h.rows.length ? "▏" : ""}`, undefined])
  if (h.size) body.push([h.size, undefined])
  if (h.stage === "mapping") {
    body.push(["", undefined])
    for (const l of wrap(`列：${h.columns}`, inner).slice(0, 2)) body.push([l, st.muted])
    for (const r of h.rows) {
      const mark = r.at ? "▸ " : "  "
      const value = r.typing ? `${r.value}▏` : r.value || "—"
      const label = r.label + " ".repeat(Math.max(1, 14 - widthOf(r.label)))
      body.push([`${mark}${label}${value}`, r.at ? st.sel : undefined])
    }
  }
  if (h.status) {
    body.push(["", undefined])
    body.push([h.status, undefined])
    body.push([h.found, st.muted])
    for (const l of h.samples) body.push([l, st.muted])
  }
  if (h.note) for (const l of wrap(h.note, inner).slice(0, 3)) body.push([l, h.stage === "failed" ? st.bad : st.muted])
  body.push(["", undefined])
  body.push([h.help, st.bold])
  const hgt = Math.min(area.rows - 2, body.length + 4)
  const x = area.x + Math.floor((area.columns - w) / 2)
  const y0 = area.y + Math.max(1, Math.floor((area.rows - hgt) / 2))
  for (let i = 0; i < hgt; i++) {
    const edge = i === 0 ? `┌${"─".repeat(w - 2)}┐` : i === hgt - 1 ? `└${"─".repeat(w - 2)}┘` : `│${" ".repeat(w - 2)}│`
    text(frame, x, y0 + i, edge, st.muted)
  }
  put(frame, x + 2, y0 + 1, h.stage === "mapping" ? "改映射" : "打开 HuggingFace 数据集", inner, st.bold)
  body.slice(0, hgt - 4).forEach(([l, style], i) => put(frame, x + 2, y0 + 3 + i, l, inner, style))
}

function title(frame: Frame, r: Rect, y: number, s: string, st: Styles) {
  put(frame, r.x, y, s, r.columns, st.bold)
}

function home(frame: Frame, r: Rect, vm: Json, st: Styles) {
  const p = vm.page
  let y = r.y
  if (p.resume) {
    put(frame, r.x, y++, "接着看", r.columns, st.muted)
    line(frame, r, y++, p.resume.title, p.resume.place, st)
    y++
  }
  put(frame, r.x, y++, "最近的会话", r.columns, st.muted)
  p.recent.forEach((row: Json, i: number) => {
    if (y >= r.y + r.rows - 5) return
    const on = i === vm.cursor
    const mark = row.live ? "● " : "  "
    line(frame, r, y, `${mark}${row.title}`, row.when, st, on ? st.sel : undefined, on ? st.sel : undefined)
    if (row.errors) put(frame, r.x + r.columns - widthOf(row.when) - 3, y, "✗", 1, st.bad)
    y++
    put(frame, r.x + 2, y++, row.sub, r.columns - 2, st.muted)
  })
  if (!p.recent.length) put(frame, r.x + 2, y++, "还没有会话", r.columns, st.muted)
  y++
  put(frame, r.x, y++, `这一周  ${p.week}`, r.columns, st.muted)
  if (p.datasets.length) {
    const ds = p.datasets.map((d: Json) => `${d.name}（${d.trajectories} 条）`).join("、")
    put(frame, r.x, y++, `数据集  ${ds}`, r.columns, st.muted)
  }
}

function sessions(frame: Frame, r: Rect, vm: Json, st: Styles) {
  const p = vm.page
  let y = r.y
  put(frame, r.x, y, "/ ", 2, st.muted)
  put(frame, r.x + 2, y, (p.query || "") + "▏", r.columns - 2)
  const f = p.filter
  const filt = `项目 ${f.project ?? "全部"} · 时间 ${f.days ? `最近 ${f.days} 天` : "全部"} · 来源 ${f.harness ?? "全部"} · 结果 ${f.outcome}`
  y += 2
  put(frame, r.x, y++, filt, r.columns, st.muted)
  y++
  if (!p.query) {
    put(frame, r.x, y++, `${p.all.length} 个会话`, r.columns, st.muted)
    p.all.forEach((row: Json, i: number) => {
      if (y >= r.y + r.rows) return
      const on = i === vm.cursor
      line(frame, r, y++, row.title, `${row.harness} · ${row.project} · ${row.when}`, st, on ? st.sel : undefined, on ? st.sel : undefined)
    })
    return
  }
  if (!p.found.length) {
    put(frame, r.x, y, `没有找到“${p.query}”`, r.columns, st.muted)
    return
  }
  put(frame, r.x, y++, `${p.found.length} 个会话 · ${p.total} 处`, r.columns, st.muted)
  let k = 0
  for (const s of p.found) {
    if (y >= r.y + r.rows) break
    y++
    line(frame, r, y++, s.title, `${s.project} · ${s.when}`, st, st.bold)
    for (const h of s.hits) {
      if (y >= r.y + r.rows) break
      const on = k === vm.cursor
      line(frame, { ...r, x: r.x + 2, columns: r.columns - 2 }, y++, h.excerpt, h.label, st, on ? st.sel : undefined, on ? st.sel : undefined)
      k++
    }
    if (s.more > 0 && y < r.y + r.rows) put(frame, r.x + 2, y++, `还有 ${s.more} 处`, r.columns, st.accent)
  }
}

function datasets(frame: Frame, r: Rect, vm: Json, st: Styles) {
  let y = r.y
  title(frame, r, y++, "数据集", st)
  y++
  const ds = vm.page.datasets
  if (!ds.length) {
    put(frame, r.x, y, "还没有打开过数据集。按 o 打开 HuggingFace 上的数据集。", r.columns, st.muted)
    return
  }
  ds.forEach((d: Json, i: number) => {
    const on = i === vm.cursor
    line(frame, r, y++, d.name, `${d.rows} 行 · ${d.trajectories} 条轨迹`, st, on ? st.sel : undefined, on ? st.sel : undefined)
    put(frame, r.x + 2, y++, `预设 ${d.preset}`, r.columns - 2, st.muted)
  })
}

/** Columns at fixed widths, the last one taking what is left. */
function cols(frame: Frame, r: Rect, y: number, cells: string[], widths: number[], style?: any, rightAlign: boolean[] = []) {
  let x = r.x
  cells.forEach((c, i) => {
    const w = i === cells.length - 1 ? r.columns - (x - r.x) : widths[i]
    const s = truncate(c ?? "", Math.max(0, w - 2))
    const pad = rightAlign[i] ? Math.max(0, w - 2 - widthOf(s)) : 0
    text(frame, x + pad, y, s, style ?? base)
    x += w
  })
}

function tasks(frame: Frame, r: Rect, vm: Json, st: Styles) {
  const p = vm.page
  if (!p) return
  let y = r.y
  title(frame, r, y++, p.dataset, st)
  put(frame, r.x, y++, `${p.tasks} 道题${p.per_task ? `，每题 ${p.per_task} 条采样` : `，${p.trajectories} 条采样`}`, r.columns, st.muted)
  y++
  let x = r.x
  for (const t of p.tabs) {
    const label = ` ${t.name} ${t.count} `
    put(frame, x, y, label, widthOf(label), t.name === p.tab ? st.sel : st.muted)
    x += widthOf(label) + 1
  }
  y += 2
  // 05 M5-7: judge columns (passed trials only), at most two.
  const judges: string[] = (p.judges ?? []).slice(0, 2)
  const jw = judges.map((j) => Math.max(12, widthOf(j) + 2))
  const w = [Math.floor(r.columns * 0.5) - jw.reduce((a, b) => a + b, 0), 10, 10, ...jw]
  const right = [false, true, true, ...judges.map(() => false), false]
  cols(frame, r, y++, ["题目", "通过", "平均步数", ...judges, "结束方式"], w, st.muted, right)
  p.rows.forEach((t: Json, i: number) => {
    if (y >= r.y + r.rows) return
    const js = judges.map((_, k) => t.judged?.[k] ?? "")
    cols(frame, r, y++, [t.task, t.passed, String(t.steps), ...js, t.ending], w, i === vm.cursor ? st.sel : undefined, right)
  })
  if (!p.rows.length) put(frame, r.x, y, "这一类没有题", r.columns, st.muted)
}

function group(frame: Frame, r: Rect, vm: Json, st: Styles) {
  const g = vm.page
  if (!g) return
  let y = r.y
  put(frame, r.x, y++, `‹ ${g.dataset}`, r.columns, st.muted)
  title(frame, r, y++, g.task, st)
  put(frame, r.x, y++, g.summary, r.columns, st.muted)
  if (g.prompt) put(frame, r.x, y++, g.prompt.split("\n")[0], r.columns, st.muted)
  y++
  const label = 12
  const n = Math.max(1, g.samples.length)
  const cw = Math.floor((r.columns - label) / n)
  const row = (name: string, cells: [string, any?][]) => {
    put(frame, r.x, y, name, label - 1, st.muted)
    cells.forEach(([c, style], i) => put(frame, r.x + label + i * cw, y, c, cw - 2, style))
    y++
  }
  row("", g.samples.map((s: Json, i: number) => [s.label, i === vm.cursor ? st.sel : st.muted]))
  row("结果", g.samples.map((s: Json) => [s.result, s.passed === true ? st.bold : s.passed === false ? st.bad : st.muted]))
  row("奖励", g.samples.map((s: Json) => [s.reward == null ? "没有" : String(+s.reward.toFixed(3))]))
  row("步数", g.samples.map((s: Json) => [String(s.steps)]))
  row("结束方式", g.samples.map((s: Json) => [s.ending]))
  if (g.split_at) row(`第 ${g.split_at} 步`, g.samples.map((s: Json) => [s.at_split ?? "（没有这一步）"]))
}

function compare(frame: Frame, r: Rect, vm: Json, st: Styles) {
  const c = vm.page
  if (!c) return
  let y = r.y
  put(frame, r.x, y++, "‹ 回到这道题的采样（Backspace）", r.columns, st.muted)
  title(frame, r, y++, "两条对比", st)
  const parts = [`${c.same} 步一样`]
  if (c.changed) parts.push(`${c.changed} 步不同`)
  if (c.only_left) parts.push(`左边多 ${c.only_left} 步`)
  if (c.only_right) parts.push(`右边多 ${c.only_right} 步`)
  put(frame, r.x, y++, parts.join("，"), r.columns, st.muted)
  y++
  const half = Math.floor((r.columns - 4) / 2)
  put(frame, r.x, y, c.left, half, st.muted)
  put(frame, r.x + half + 4, y++, c.right, half, st.muted)
  const mark: Record<string, string> = { same: "=", changed: "≠", only_left: "‹", only_right: "›" }
  for (const row of c.rows) {
    if (y >= r.y + r.rows) break
    const cell = (s: Json) => (s ? `${String(s.step).padStart(3)}  ${s.title}` : "—")
    const style = (s: Json) => (s?.failed ? st.bad : row.mark === "same" ? st.muted : undefined)
    put(frame, r.x, y, cell(row.left), half, style(row.left))
    put(frame, r.x + half + 1, y, mark[row.mark], 2, st.muted)
    put(frame, r.x + half + 4, y++, cell(row.right), half, style(row.right))
  }
}

const BARS = "▁▂▃▄▅▆▇█"

function stats(frame: Frame, r: Rect, vm: Json, st: Styles) {
  const p = vm.page
  let y = r.y
  title(frame, r, y, p.title ?? "统计", st)
  if (p.range) put(frame, r.x + 10, y, p.range, r.columns - 10, st.muted)
  y += 2
  put(frame, r.x, y, "查询 ", 5, st.muted)
  put(frame, r.x + 5, y++, p.query + (vm.editing ? "▏" : ""), r.columns - 5, vm.editing ? undefined : st.muted)
  if (p.cost == null) return
  y++
  const money = (c: number) => (c >= 10 ? `$${c.toFixed(0)}` : `$${c.toFixed(2)}`)
  put(frame, r.x, y++, `花费 ${money(p.cost)}${p.without_cost ? `（${p.without_cost} 个会话没记）` : ""}   用时 ${p.active}   ${p.sessions} 个会话`, r.columns, st.bold)
  y++
  put(frame, r.x, y++, "按项目，花费", r.columns, st.muted)
  const pmax = Math.max(1e-9, ...p.by_project.map((x: [string, number]) => x[1]))
  for (const [name, c] of p.by_project) {
    const bar = "█".repeat(Math.max(1, Math.round((c / pmax) * 24)))
    cols(frame, r, y++, [name, bar, money(c)], [18, 26], undefined, [false, false, true])
  }
  y++
  const dmax = Math.max(1e-9, ...p.by_day.map((x: [string, number]) => x[1]))
  const spark = p.by_day.map(([, c]: [string, number]) => (c > 0 ? BARS[Math.min(7, Math.floor((c / dmax) * 7.999))] : " ")).join("")
  put(frame, r.x, y++, `按天，花费   ${p.by_day[0]?.[0] ?? ""} ${spark} ${p.by_day.at(-1)?.[0] ?? ""}`, r.columns, st.muted)
  y++
  put(frame, r.x, y++, "花得最多的会话", r.columns, st.muted)
  p.top.forEach((t: Json, i: number) => {
    if (y >= r.y + r.rows) return
    cols(frame, r, y++, [t.title || "（没有标题）", t.project, money(t.cost), t.active], [Math.floor(r.columns * 0.5), 16, 10], i === vm.cursor ? st.sel : undefined, [false, false, true, true])
  })
}

/** 审查队列: what a query picks that has no label yet; labelled ones drop off on the way back. */
function review(frame: Frame, r: Rect, vm: Json, st: Styles) {
  const p = vm.page
  if (!p) return
  let y = r.y
  title(frame, r, y, "审查队列", st)
  put(frame, r.x + 10, y, p.progress, r.columns - 10, st.muted)
  y += 2
  put(frame, r.x, y, "查询 ", 5, st.muted)
  put(frame, r.x + 5, y++, p.query + (vm.editing ? "▏" : ""), r.columns - 5, vm.editing ? undefined : st.muted)
  if (p.failed) for (const l of wrap(p.failed, r.columns)) put(frame, r.x, y++, l, r.columns, st.bad)
  y++
  if (p.empty) {
    put(frame, r.x, y, p.empty, r.columns, st.muted)
    return
  }
  const room = r.y + r.rows - y - (p.more ? 1 : 0)
  const from = Math.max(0, vm.cursor - room + 1)
  p.rows.slice(from, from + room).forEach((row: Json, i: number) => {
    cols(frame, r, y++, [row.title, row.path], [Math.floor(r.columns * 0.45)], from + i === vm.cursor ? st.sel : undefined, [false, false])
  })
  if (p.more) put(frame, r.x, y, `另有 ${p.more} 条没列出`, r.columns, st.muted)
}

const TABS: [string, string][] = [
  ["overview", "概览"],
  ["convo", "对话"],
  ["changes", "改动"],
  ["timeline", "时间线"],
  ["raw", "原文"],
]

function reader(frame: Frame, area: Rect, ui: Ui, st: Styles) {
  const p = ui.vm.page
  if (!p) return
  // Header: where, the title, the tabs.
  const tabs = TABS.map(([id, name]) => (p.page === id ? `[${name}]` : ` ${name} `)).join(" ")
  const where = [p.harness, p.project].filter(Boolean).join(" · ")
  const head = p.trail?.length ? `${p.trail.join(" › ")} › ${p.title}` : p.title
  put(frame, area.x + 1, area.y, where, 24, st.muted)
  put(frame, area.x + 2 + Math.min(24, widthOf(where)), area.y, head, area.columns - widthOf(tabs) - 30, st.bold)
  put(frame, area.x + area.columns - widthOf(tabs) - 1, area.y, tabs, widthOf(tabs))
  let y = area.y + 2
  const body: Rect = { x: area.x + 2, y, columns: area.columns - 4, rows: area.rows - 3 }
  if (p.card) {
    put(frame, body.x, y++, p.card.head, body.columns, st.muted)
    put(frame, body.x, y, `${p.card.verdict}：`, 14, p.card.passed === false ? st.bad : st.bold)
    put(frame, body.x + widthOf(p.card.verdict) + 2, y++, p.card.detail, body.columns - 16, st.muted)
    y++
  }
  if (p.marks?.length) put(frame, body.x, y++, `整条标了：${p.marks.join(" · ")}`, body.columns, st.accent)
  if (p.search?.on || p.search?.query) {
    const s = p.search
    put(frame, body.x, y++, `/ ${s.query}${s.on ? "▏" : ""}   ${s.hits ? `第 ${s.at ?? "-"} / ${s.hits} 处` : s.query ? "没有找到" : ""}`, body.columns, st.muted)
  }
  if (p.note) put(frame, body.x, y++, `笔记 · ${p.note.what}：${p.note.draft}▏`, body.columns, st.accent)
  // The ask panel on the right, but for the confirm box, which goes over the page.
  const a = p.ask
  const side = a && a.stage !== "confirm" ? Math.max(30, Math.floor(body.columns * 0.4)) : 0
  const rest: Rect = { ...body, y, columns: body.columns - (side ? side + 3 : 0), rows: area.y + area.rows - 1 - y }
  page(frame, rest, ui, st)
  if (side) askPanel(frame, { x: rest.x + rest.columns + 3, y: body.y, columns: side, rows: area.y + area.rows - 1 - body.y }, a, st)
  if (a?.stage === "confirm") confirmBox(frame, area, a, st)
}

function page(frame: Frame, rest: Rect, ui: Ui, st: Styles) {
  const p = ui.vm.page
  switch (p.page) {
    case "convo":
      convo(frame, rest, ui, st)
      break
    case "overview":
      overview(frame, rest, p.content, st, p.flags ?? [], p)
      break
    case "changes":
    case "timeline":
    case "raw": {
      const lines: string[] =
        p.page === "changes" || p.page === "timeline" ? String(p.content ?? "").split("\n") : (p.content?.rows ?? []).map((x: Json) => `${"  ".repeat(x.depth)}${x.label ? `${x.label}: ` : ""}${x.preview}`)
      lines.slice(0, rest.rows).forEach((l, i) => put(frame, rest.x, rest.y + i, l, rest.columns))
      break
    }
  }
}

function convo(frame: Frame, r: Rect, ui: Ui, st: Styles) {
  const p = ui.vm.page
  // The detail, when a step is open, on the right.
  const d = p.detail
  const listW = d ? Math.floor(r.columns * 0.55) : r.columns
  ui.height = r.rows
  ui.rows.forEach((row: Json, i: number) => {
    if (i >= r.rows) return
    const index = ui.offset + i
    const on = index === p.focus
    const indent = "  ".repeat(row.depth ?? 0)
    const fold = row.open === true ? "▾ " : row.open === false ? "▸ " : ""
    const lead = row.lead ? `${row.lead}  ` : ""
    const marks = row.marks?.length ? `  [${row.marks.join(" · ")}]` : ""
    const left = `${indent}${fold}${lead}${row.title}${row.fact ? `  ${row.fact}` : ""}${marks}`
    const style = on ? st.sel : row.failed ? st.bad : row.kind === "prompt" ? st.bold : undefined
    line(frame, { ...r, columns: listW }, r.y + i, left, row.right ?? "", st, style, on ? st.sel : st.muted)
  })
  if (!d) return
  const x = r.x + listW + 2
  const w = r.columns - listW - 2
  let y = r.y
  put(frame, x, y++, d.name, w, st.bold)
  if (d.command) put(frame, x, y++, d.command, w)
  const status = d.is_error ? `出错${d.exit_code != null ? `（退出码 ${d.exit_code}）` : ""}` : d.exit_code != null ? `退出码 ${d.exit_code}` : ""
  if (status) put(frame, x, y++, status, w, d.is_error ? st.bad : st.muted)
  y++
  const out = String(d.output_head ?? "").split("\n")
  for (const l of out) {
    if (y >= r.y + r.rows) break
    put(frame, x, y++, l, w, st.muted)
  }
  if (d.hidden_lines && y < r.y + r.rows) put(frame, x, y++, `… 中间还有 ${d.hidden_lines} 行`, w, st.muted)
}

/** Where a claim's grounds are, or that it has none. */
function cites(c: Json): string {
  return c.cites?.length ? c.cites.map((x: Json) => x.label).join(" · ") : "没有依据"
}

/** The ask panel: the question, then the model's answer, claim by claim. */
function askPanel(frame: Frame, r: Rect, a: Json, st: Styles) {
  let y = r.y
  const end = r.y + r.rows
  const more = (n = 1) => y + n <= end
  put(frame, r.x, y++, a.kind === "summaries" ? "回合摘要" : "问这条会话", r.columns, st.bold)
  y++
  if (a.stage === "typing") {
    for (const l of wrap(`问：${a.draft}▏`, r.columns)) if (more()) put(frame, r.x, y++, l, r.columns)
    y++
    if (more()) put(frame, r.x, y++, "先给你看要发什么、多少钱，再发送。", r.columns, st.muted)
    return
  }
  if (a.kind !== "summaries") {
    put(frame, r.x, y++, "你问", r.columns, st.muted)
    for (const l of wrap(a.asked, r.columns)) if (more()) put(frame, r.x, y++, l, r.columns)
    y++
  }
  if (a.stage === "waiting") {
    if (more()) put(frame, r.x, y++, "正在等模型回答……", r.columns, st.muted)
    return
  }
  if (a.stage === "failed") {
    for (const l of wrap(a.failed ?? "出错了", r.columns)) if (more()) put(frame, r.x, y++, l, r.columns, st.bad)
    return
  }
  if (a.by && more()) put(frame, r.x, y++, a.by, r.columns, st.muted)
  a.claims.forEach((c: Json, i: number) => {
    const lines = wrap(c.text, r.columns - 3)
    lines.forEach((l, j) => {
      if (more()) put(frame, r.x, y++, `${j === 0 ? String(i + 1).padEnd(2) : "  "} ${l}`, r.columns)
    })
    if (more()) put(frame, r.x + 3, y++, cites(c), r.columns - 3, c.cites?.length ? st.accent : st.muted)
  })
  if (a.cost && more(2)) {
    y++
    put(frame, r.x, y++, a.cost, r.columns, st.muted)
  }
}

/** 发送给模型之前: what goes, to whom, how much; nothing goes without Enter. */
function confirmBox(frame: Frame, area: Rect, a: Json, st: Styles) {
  const w = Math.min(area.columns - 8, 76)
  const inner = w - 4
  const s = a.send ?? { size: "", to: "", parts: [], ok: false }
  const body: [string, any][] = []
  if (a.asked && a.kind !== "summaries") {
    for (const l of wrap(`问题：${a.asked}`, inner)) body.push([l, undefined])
    body.push(["", undefined])
  }
  body.push(["发送这些", st.muted])
  for (const p of s.parts) for (const l of wrap(`· ${p}`, inner)) body.push([l, undefined])
  body.push(["", undefined])
  body.push([`大小  ${s.size}`, undefined])
  body.push([`发给  ${s.to}`, undefined])
  body.push(["", undefined])
  body.push([`[${a.never_again ? "x" : " "}] 这个项目以后不用再问（空格）`, undefined])
  body.push(["", undefined])
  body.push(s.ok ? ["Enter 发送 · Esc 取消", st.bold] : ["太大了，放不进，不能发送 · Esc 取消", st.bad])
  const h = Math.min(area.rows - 2, body.length + 4)
  const x = area.x + Math.floor((area.columns - w) / 2)
  const y0 = area.y + Math.max(1, Math.floor((area.rows - h) / 2))
  for (let i = 0; i < h; i++) {
    const edge = i === 0 ? `┌${"─".repeat(w - 2)}┐` : i === h - 1 ? `└${"─".repeat(w - 2)}┘` : `│${" ".repeat(w - 2)}│`
    text(frame, x, y0 + i, edge, st.muted)
  }
  put(frame, x + 2, y0 + 1, "发送给模型之前", inner, st.bold)
  body.slice(0, h - 4).forEach(([l, style], i) => put(frame, x + 2, y0 + 3 + i, l, inner, style))
}

function overview(frame: Frame, r: Rect, o: Json, st: Styles, flags: Json[], p: Json) {
  if (!o) return
  let y = r.y
  put(frame, r.x, y++, o.result, r.columns, st.bold)
  put(frame, r.x, y++, o.facts.map((f: [string, string]) => `${f[0]} ${f[1]}`).join("   "), r.columns, st.muted)
  y++
  put(frame, r.x, y++, "你问了什么", r.columns, st.muted)
  for (const a of o.asks) {
    if (y >= r.y + r.rows - 6) break
    line(frame, r, y++, `${a.turn}  ${a.text}`, a.outcome, st)
  }
  y++
  // What a model wrote about the turns, marked as such, each claim with its grounds.
  const sum = p.summaries
  if (sum?.claims?.length) {
    line(frame, r, y++, "模型写的摘要", sum.by, st, st.muted)
    for (const c of sum.claims) {
      if (y >= r.y + r.rows - 4) break
      line(frame, r, y++, c.text, cites(c), st, undefined, c.cites?.length ? st.accent : st.muted)
    }
    y++
  } else if (p.llm && y < r.y + r.rows - 4) {
    put(frame, r.x, y++, "s 让模型写回合摘要（先给你看发什么、多少钱）", r.columns, st.muted)
    y++
  }
  if (o.moments.length) {
    put(frame, r.x, y++, "值得看的地方  n/p", r.columns, st.muted)
    for (const m of o.moments) {
      if (y >= r.y + r.rows - 3) break
      put(frame, r.x, y, m.label, 10, m.minor ? st.muted : st.bad)
      line(frame, { ...r, x: r.x + 10, columns: r.columns - 10 }, y++, m.detail, m.at, st)
    }
    y++
  }
  if (flags.length && y < r.y + r.rows - 2) {
    put(frame, r.x, y++, "规则检测到的", r.columns, st.muted)
    for (const f of flags) {
      if (y >= r.y + r.rows - 3) break
      line(frame, r, y++, f.detail ? `${f.title}：${f.detail}` : f.title, f.at, st)
    }
    y++
  }
  if (o.files.length && y < r.y + r.rows - 1) {
    put(frame, r.x, y++, `改了哪些文件 · +${o.lines_added} −${o.lines_removed}`, r.columns, st.muted)
    for (const f of o.files) {
      if (y >= r.y + r.rows) break
      line(frame, r, y++, f.path, f.change, st)
    }
  }
}
