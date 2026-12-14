// Each page drawn from the core's view model (05 M4-3), in the v0.3 manner: one line per item,
// secondary text faint, red only for failures, the cursor in reverse.
import { type Frame, split, text, truncate, widthOf } from "tui"
import type { Json } from "./rpc.ts"
import type { Ui } from "./app.ts"

interface Rect {
  x: number
  y: number
  columns: number
  rows: number
}

interface Styles {
  muted: any
  bold: any
  sel: any
  bad: any
  accent: any
}

function styles(frame: Frame): Styles {
  return {
    muted: frame.theme.muted,
    bold: frame.styles.style({ bold: true }),
    sel: frame.styles.style({ inverse: true }),
    bad: frame.styles.style({ fg: 1 }),
    accent: frame.styles.style({ fg: 4 }),
  }
}

/** Text clipped to a width. */
function put(frame: Frame, x: number, y: number, s: string, width: number, style?: any) {
  if (width <= 0) return
  text(frame, x, y, truncate(s ?? "", width), style)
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
]

export function draw(frame: Frame, ui: Ui) {
  const st = styles(frame)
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
    for (const [id, name, key] of SCREENS) {
      const on = vm.screen === id || (id === "datasets" && (vm.screen === "tasks" || vm.screen === "group"))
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
    case "reader":
      reader(frame, { x: body.x, y: top.y, columns: body.columns, rows: body.rows + 1 }, ui, st)
      break
  }
  // The bottom line: what went wrong, else the keys.
  const msg = ui.error ?? vm.notice
  if (msg) put(frame, foot.x + 1, foot.y, msg, foot.columns - 2, st.bad)
  else if (vm.page?.marked) put(frame, foot.x + 1, foot.y, vm.page.marked, foot.columns - 2, st.accent)
  else put(frame, foot.x + 1, foot.y, hints(vm), foot.columns - 2, st.muted)
}

function hints(vm: Json): string {
  switch (vm.screen) {
    case "home":
      return "j/k 移动 · Enter 打开 · / 搜索全部会话 · Ctrl+C 退出"
    case "sessions":
      return "打字就搜 · ↑/↓ 移动 · Enter 打开 · Esc 清空或回主页"
    case "tasks":
      return "j/k 移动 · Tab 换页签 · Enter 看这道题的采样 · Backspace 回数据集"
    case "group":
      return "←/→ 或 j/k 选采样 · Enter 打开 · Backspace 回题目表"
    case "stats":
      return vm.editing ? "改查询 · Enter 运行 · Esc 不改了" : "/ 改查询 · w 周 · m 月 · j/k 移动 · Enter 打开"
    case "reader":
      return "j/k 移动 · Enter 展开或看这一步 · [ ] 回合 · n/p 值得看的地方 · 1 概览 2 对话 3 改动 4 时间线 5 原文 · g/b/u 标注"
    default:
      return "j/k 移动 · Enter 打开 · Esc 回主页"
  }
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
    put(frame, r.x, y, "还没有打开过数据集。命令行里用 tscope dataset get <组织/名字> 下载。", r.columns, st.muted)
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
    text(frame, x + pad, y, s, style)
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
  const w = [Math.floor(r.columns * 0.5), 10, 10]
  cols(frame, r, y++, ["题目", "通过", "平均步数", "结束方式"], w, st.muted, [false, true, true, false])
  p.rows.forEach((t: Json, i: number) => {
    if (y >= r.y + r.rows) return
    cols(frame, r, y++, [t.task, t.passed, String(t.steps), t.ending], w, i === vm.cursor ? st.sel : undefined, [false, true, true, false])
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
  row("结果", g.samples.map((s: Json) => (s.passed === true ? ["通过", st.bold] : s.passed === false ? ["未通过", st.bad] : ["未评测", st.muted])))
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
  const rest: Rect = { ...body, y, rows: area.y + area.rows - 1 - y }
  switch (p.page) {
    case "convo":
      convo(frame, rest, ui, st)
      break
    case "overview":
      overview(frame, rest, p.content, st, p.flags ?? [])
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

function overview(frame: Frame, r: Rect, o: Json, st: Styles, flags: Json[]) {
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
