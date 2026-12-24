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
  /** The session strip's colours (design/v4): what the model did, a tool, a subagent, a
   *  failure, the empty track; each also faint, for the turns not on screen. */
  kind: Record<string, any>
  faint: Record<string, any>
  /** A panel's background (the step's output), and a change's added and removed lines. */
  panel: any
  added: any
  removed: any
  /** Bold on the selection. */
  selBold: any
  /** In a panel: a line that says what failed, faint text. */
  panelBad: any
  panelMuted: any
  /** In a panel: what a band or card leads with. */
  panelBold: any
  /** The palette's colours, when the app knows them (for marks drawn on the selection). */
  pal?: Json
  /** Solid cells (bars): the background in a strip colour. */
  fill: Record<string, any>
}

/** Solid cells in the strip's colours and ink, from a palette. */
function fills(frame: Frame, c: Json) {
  const bg = (b: string) => frame.styles.style({ bg: b as `#${string}` })
  return { model: bg(c.model), tool: bg(c.tool), track: bg(c.line2), ink: bg(c.ink) }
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
/** `a` mixed with `b`: `k` of the way to `b`. */
function mix(a: string, b: string, k: number): `#${string}` {
  const [x, y] = [hex(a), hex(b)]
  const ch = [16, 8, 0].map((s) => Math.round(((x >> s) & 0xff) * (1 - k) + ((y >> s) & 0xff) * k))
  return `#${ch.map((v) => v.toString(16).padStart(2, "0")).join("")}`
}

/** The strip's colours from a palette on background `bg` (or the terminal's own). */
function kinds(frame: Frame, c: Json, bg: string | undefined, o: object = {}) {
  const st = (fg: string) => frame.styles.style({ fg: fg as `#${string}`, ...o })
  const away = (fg: string) => (bg ? st(mix(fg, bg, 0.6)) : frame.styles.style({ fg: fg as `#${string}`, dim: true, ...o }))
  const kind = {
    model: st(c.model),
    tool: st(c.tool),
    subagent: st(c.tool),
    fail: st(c.fail),
    // A failure read off the output (12-24 1C): red too, drawn ▚ (GUESS).
    guess: st(c.fail),
    track: st(c.line2),
    tool2: st(c.tool2),
    bgtask: st(c.bgtask),
    wait: st(c.line2),
    away: st(c.away),
    ink: st(c.add_bar),
    light: st(c.del_bar),
  }
  const faint = { model: away(c.model), tool: away(c.tool), subagent: away(c.tool), fail: away(c.fail), guess: away(c.fail), track: st(c.line) }
  return { kind, faint }
}

/** At 16 colours, or on a background the app does not know: the terminal's own blue, cyan and
 *  red, and dim for the turns not on screen. */
function ownKinds(frame: Frame) {
  const st = (fg: number, dim = false) => frame.styles.style({ fg, dim })
  return {
    kind: {
      model: st(4),
      tool: st(6),
      subagent: st(6),
      fail: st(1),
      guess: st(1),
      track: frame.theme.muted,
      tool2: st(6, true),
      bgtask: st(2, true),
      wait: frame.theme.muted,
      away: st(8, true),
      ink: frame.styles.style({}),
      light: frame.theme.muted,
    },
    faint: { model: st(4, true), tool: st(6, true), subagent: st(6, true), fail: st(1, true), guess: st(1, true), track: frame.theme.muted },
  }
}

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
      ...kinds(frame, c, c.bg, { bg: c.bg }),
      panel: frame.styles.style({ fg: c.ink, bg: c.code }),
      added: frame.styles.style({ fg: c.ink, bg: c.add_bg }),
      removed: frame.styles.style({ fg: c.muted, bg: c.del_bg }),
      selBold: frame.styles.style({ fg: c.ink, bg: c.sel, bold: true }),
      panelBad: frame.styles.style({ fg: c.bad, bg: c.code }),
      panelMuted: frame.styles.style({ fg: c.muted, bg: c.code }),
      panelBold: frame.styles.style({ fg: c.ink, bg: c.code, bold: true }),
      pal: c,
      fill: fills(frame, c),
    }
  }
  const own: Styles = {
    base: undefined,
    muted: frame.theme.muted,
    bold: frame.styles.style({ bold: true }),
    sel: frame.styles.style({ inverse: true }),
    bad: frame.styles.style({ fg: 1 }),
    accent: frame.styles.style({ fg: 4 }),
    ...ownKinds(frame),
    panel: undefined,
    added: undefined,
    removed: frame.theme.muted,
    selBold: frame.styles.style({ inverse: true, bold: true }),
    panelBad: frame.styles.style({ fg: 1 }),
    panelMuted: frame.theme.muted,
    panelBold: frame.styles.style({ bold: true }),
    fill: {
      model: frame.styles.style({ bg: 4 }),
      tool: frame.styles.style({ bg: 6 }),
      track: frame.styles.style({ bg: 8 }),
      ink: frame.styles.style({ inverse: true }),
    },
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
    ...kinds(frame, c, bg),
    panel: ink ? frame.styles.style({ fg: c.ink, bg: c.code }) : undefined,
    added: ink ? frame.styles.style({ fg: c.ink, bg: c.add_bg }) : undefined,
    removed: fg("muted", {}, own.muted),
    selBold: selOk ? frame.styles.style({ fg: c.ink, bg: c.sel, bold: true }) : own.selBold,
    panelBad: ink && reads(c.bad, c.code) ? frame.styles.style({ fg: c.bad, bg: c.code }) : own.bad,
    panelMuted: ink && reads(c.muted, c.code) ? frame.styles.style({ fg: c.muted, bg: c.code }) : own.muted,
    panelBold: ink ? frame.styles.style({ fg: c.ink, bg: c.code, bold: true }) : own.bold,
    pal: selOk ? c : undefined,
    fill: ink ? fills(frame, c) : own.fill,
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
    // 第一次打开 has no pages to go to yet.
    for (const [id, name, key] of (vm.screen === "first" ? [] : vm.nav ?? SCREENS) as [string, string, string][]) {
      const on = vm.screen === id || (id === "datasets" && (vm.screen === "tasks" || vm.screen === "group" || vm.screen === "compare"))
      // The page you are on: on the selection's colour.
      const label = ` ${name} `
      put(frame, x, top.y, label, widthOf(label), on ? st.selBold : st.muted)
      x += widthOf(label)
      // On 会话 letters are typed into the search: no page keys to show.
      if (vm.screen !== "sessions") put(frame, x, top.y, key, widthOf(key), st.muted)
      x += vm.screen === "sessions" ? 3 : widthOf(key) + 3
    }
    const topRight =
      vm.screen === "home"
        ? `${vm.page?.keys?.search ?? "/"} 搜索全部会话`
        : vm.screen === "sessions"
          ? `打字就是搜索 · ${vm.page?.keys?.clear ?? "Esc"} 清空，再按回主页`
          : ""
    if (topRight && x + widthOf(topRight) + 2 < top.columns) put(frame, top.x + top.columns - widthOf(topRight) - 2, top.y, topRight, widthOf(topRight), st.muted)
  }
  const inner: Rect = { x: body.x + 2, y: body.y + 1, columns: body.columns - 4, rows: body.rows - 1 }
  switch (vm.screen) {
    case "home":
      home(frame, inner, vm, st, ui)
      break
    case "sessions":
      sessions(frame, inner, vm, st, ui)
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
      review(frame, inner, vm, st, ui)
      break
    case "first":
      first(frame, inner, vm, st)
      break
    case "reader":
      reader(frame, { x: body.x, y: top.y, columns: body.columns, rows: body.rows + 1 }, ui, st)
      break
  }
  if (vm.export) exportBox(frame, body, vm.export, st)
  if (vm.tql_ask) tqlAskBox(frame, body, vm.tql_ask, vm.screen, st)
  if (vm.hub_open) hubOpenBox(frame, body, vm.hub_open, st)
  if (vm.drop_note) dropNote(frame, body, vm.drop_note, st)
  // 全部快捷键, over any page.
  if (vm.help_card) helpCard(frame, body, vm.help_card, st)
  // The bottom line: what went wrong, else the keys.
  const msg = ui.error ?? vm.notice
  if (msg) put(frame, foot.x + 1, foot.y, msg, foot.columns - 2, st.bad)
  else if (vm.page?.marked) put(frame, foot.x + 1, foot.y, vm.page.marked, foot.columns - 2, st.accent)
  else {
    // The strip's legend, when its own line has the marks of a file's changes.
    const legend = vm.screen === "reader" && legendBelow(ui.strip) ? "▲改了这个文件" : ""
    // 题目表's bars and 两条对比's marks, at the right of the keys.
    const marks = vm.screen === "tasks" ? TASK_LEGEND : vm.screen === "compare" ? PAIR_LEGEND : null
    const lw = legend ? legendWidth(legend) + 2 : marks ? marks.reduce((n, [g, w]) => n + widthOf(g) + widthOf(w) + 3, 0) : 0
    put(frame, foot.x + 1, foot.y, hints(vm), foot.columns - 2 - lw, st.muted)
    if (legend) legendAt(frame, foot.x + foot.columns - lw, foot.y, st, legend)
    if (marks) {
      let x = foot.x + foot.columns - lw
      for (const [g, what, kind] of marks) {
        const style = kind === "pass" ? (st.base ?? undefined) : kind === "fail" ? st.bad : st.muted
        x = put2(frame, x, foot.y, g, style)
        x = put2(frame, x, foot.y, what, st.muted) + 3
      }
    }
  }
}

/** The marks at the foot of 题目表 and 两条对比: the glyph, what it means, how it is coloured. */
const TASK_LEGEND: [string, string, string][] = [["▆", "通过", "pass"], ["▆", "没通过", "fail"], ["·", " 没评测", "none"], ["╱", "环境出错", "infra"]]
const PAIR_LEGEND: [string, string, string][] = [["=", " 同样的结果", "none"], ["≠", " 结果不同", "none"], ["‹", " 只有左边做了", "none"], ["›", " 只有右边做了", "none"]]

function hints(vm: Json): string {
  if (vm.export) return vm.export.help
  if (vm.tql_ask) return vm.tql_ask.help
  if (vm.hub_open) return vm.hub_open.help
  const ask = vm.ask_tql ? " · a 用一句话问" : ""
  switch (vm.screen) {
    case "first": {
      const k = vm.page?.keys ?? {}
      if (vm.page?.path != null) return `${k.complete ?? "Tab"} 补全目录名   ${k.done ?? "Enter"} 加上   ${k.close ?? "Esc"} 不加了`
      return `${k.home ?? "Enter"} 进入主页   ${k.add ?? "a"} 添加目录   ${k.hub ?? "o"} 打开 HuggingFace 数据集`
    }
    case "home": {
      const k = vm.page?.keys ?? {}
      if (vm.keyed) return `${k.move ?? "j/k"} 移动   ${k.resume ?? "Enter"} 打开   Esc 回到接着看   ${k.search ?? "/"} 搜索   ${k.all ?? "s"} 全部会话   ${k.stats ?? "t"} 统计   ${k.hub ?? "o"} 打开数据集`
      const first = vm.page?.resume ? `${k.resume ?? "Enter"} 继续接着看   ${k.move ?? "j/k"} 到列表里选` : `${k.move ?? "j/k"} 选一条   ${k.resume ?? "Enter"} 打开`
      return `${first}   ${k.search ?? "/"} 搜索   ${k.all ?? "s"} 全部会话   ${k.stats ?? "t"} 统计   ${k.hub ?? "o"} 打开数据集`
    }
    case "sessions": {
      const k = vm.page?.keys ?? {}
      const f = vm.page?.filters
      if (vm.help_card) return vm.help_card.close ?? "Esc 关掉"
      if (f?.menu != null) {
        const tick = f.menus?.[f.at]?.multi ? `${k.tick ?? "Space"} 勾选   ` : ""
        return `↑/↓ 选   ${tick}${k.done ?? "Enter"} 好了   ${k.next ?? "Tab"} 下一个筛选   Esc 关掉   ${k.clear_filters ?? "Ctrl+R"} 清掉筛选`
      }
      if (f?.at != null) return `←/→ 换筛选   Enter 展开   ${k.clear_filters ?? "Ctrl+R"} 清掉筛选   Esc 回列表`
      return `${k.move ?? "↑/↓"} 选   ${k.open ?? "Enter"} 打开   ${k.filters ?? "Tab"} 到筛选   ${k.clear ?? "Esc"} 清空/回主页   ${k.export ?? "Ctrl+E"} 导出   ${k.help ?? "F1"} 全部快捷键`
    }
    case "datasets": {
      const k = vm.page?.keys ?? {}
      return `${k.down ?? "j"}/${k.up ?? "k"} 选   ${k.open ?? "Enter"} 题目表   ${k.hub ?? "o"} 打开   ${k.remove ?? "Delete"} 移除   ${k.mapping ?? "m"} 改映射   ${k.back ?? "Esc"} 回主页`
    }
    case "tasks": {
      const k = vm.page?.keys ?? {}
      return `${k.down ?? "j"}/${k.up ?? "k"} 选   ${k.open ?? "Enter"} 看这道题的采样   ${k.tab ?? "Tab"} 换一类   ${k.export ?? "Ctrl+E"} 导出   ${k.back ?? "Esc"} 回数据集`
    }
    case "group": {
      const k = vm.page?.keys ?? {}
      return `${k.down ?? "j"}/${k.up ?? "k"} 换一条   ${k.open ?? "Enter"} 打开   ${k.compare ?? "c"} 和通过的那条对比   ${k.prev ?? "←"}/${k.next ?? "→"} 上一题/下一题   ${k.back ?? "Esc"} 回题目表`
    }
    case "compare": {
      const k = vm.page?.keys ?? {}
      return `${k.down ?? "j"}/${k.up ?? "k"} 上下   ${k.open ?? "Enter"} 在对话里看这一步   ${k.swap ?? "x"} 换一条来比   ${k.back ?? "Esc"} 回这道题`
    }
    case "settings": {
      const k = vm.page?.keys ?? {}
      if (vm.page?.center) return vm.page.center.help
      if (vm.page?.edit) return `打字只是打字   ${k.save ?? "Enter"} 存下   ${k.cancel ?? "Esc"} 不改了`
      return `${k.sections ?? "1–5"} 跳到一节   ${k.down ?? "j"}/${k.up ?? "k"} 上下   ${k.toggle ?? "Enter"} 改这一项   ${k.space ?? "Space"} 开关   ${k.add ?? "a"} 添加目录   ${k.remove ?? "Delete"} 移除   ${k.rebuild ?? "Ctrl+R"} 重建索引   ${k.help ?? "?"} 全部快捷键   ${k.back ?? "Esc"} 回去`
    }
    case "judges": {
      const p = vm.page
      if (p?.stage === "confirm") return "Enter 发送 · Esc 取消"
      if (p?.stage === "running") return "正在运行 · Esc 停下（已有的回答会留着，再运行会接着做）"
      if (p?.stage === "planning") return "正在算要发多少 · Esc 不做了"
      if (p?.stage === "new") {
        if (p.new?.editing) return "改这一列的问题 · Enter 改好了 · Esc 不改"
        return p.new?.step === "question" ? "写一个是非问题 · Enter 下一步 · Esc 不加了" : "j/k 选标注 · Enter 选定 · Esc 上一步"
      }
      const k = p?.keys ?? {}
      if (!p?.judges?.length) return `${k.new ?? "n"} 加一列   ${k.back ?? "Esc"} 回主页`
      if (p?.focus === "rows")
        return `${k.row_down ?? "j"}/${k.row_up ?? "k"} 选   ${k.open ?? "Enter"} 在对话里看那一步   ${k.tab ?? "Tab"} 换页签   ${k.row_back ?? "Esc"} 回到判定列`
      const go = p?.card?.go ? `${k.start ?? "Enter"} ${p.card.go}   ` : ""
      const edit = p?.card?.edit ? `${k.edit ?? "e"} 改问题   ` : ""
      return `${k.down ?? "j"}/${k.up ?? "k"} 换一列   ${go}${k.rows ?? "↓"} 到下面的列表   ${edit}${k.new ?? "n"} 加一列   ${k.back ?? "Esc"} 回主页`
    }
    case "review": {
      const p = vm.page ?? {}
      const k = p.keys ?? {}
      if (vm.editing) return "改查询（要有 traj_id 列）· Enter 运行 · Esc 不改了"
      if (p.note) return `打字写整条的笔记 · ${k.save ?? "Enter"} 记下，从队里拿掉 · ${k.cancel ?? "Esc"} 不写了`
      if (p.empty) return `${p.empty.again ? `${k.open ?? "Enter"} 再看跳过的   ` : ""}${k.query ?? "/"} 改查询${ask}   ${k.home ?? "Esc"} 回主页`
      const labels: string[] = k.labels ?? []
      const yielded: string[] = k.yielded ?? []
      const mark = labels.length ? `${labels.join(" ")} 你的标注键（大写 = 整条），在这里直接标   ` : ""
      const note = `${k.note ?? "M"} 整条的笔记${yielded.length ? `（${yielded[0]}）` : ""}`
      return `${k.open ?? "Enter"} 打开，看完 ${k.back ?? "Backspace"} 回来   ${k.skip ?? "j"} 跳过   ${mark}${note}   ${k.query ?? "/"} 改查询${ask}`
    }
    case "stats":
      return vm.editing ? "改查询 · Enter 运行 · Esc 不改了" : `/ 改查询${ask} · w 周 · m 月 · j/k 移动 · Enter 打开`
    case "reader": {
      if (vm.page?.note) return "打字写笔记 · Enter 记下（清空再 Enter 就删掉）· Esc 不改了"
      const a = vm.page?.ask
      if (a) return ASK_HINTS[a.stage] ?? ""
      const ask = vm.page?.llm ? " · a 问这条会话" : ""
      const foot: [string, string][] | undefined = vm.page?.keys?.foot
      if (foot) return foot.map(([k, what]) => `${k} ${what}`).join("   ")
      if (vm.page?.replay) return "空格 暂停或接着 · + − 快慢 · Enter 停在这一步 · Esc 停下回原处"
      return `j/k 移动 · Enter 展开 · [ ] 回合 · n/p 值得看的地方 · 1–4 换页 · 空格 回放 · g/b/u/i 标注 · m 笔记${ask}`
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

/** 设置 (design/v4 b3-settings): one page; 模型 on the left (and this month's spend), 来源,
 *  发送 and 外观 on the right, 快捷键 under 模型. In a narrow terminal one column. The key is not
 *  typed here (desktop, or `tscope llm key`). */
function settings(frame: Frame, r: Rect, vm: Json, st: Styles) {
  if (vm.page?.center) {
    keyCenter(frame, r, vm.page.center, st)
    return
  }
  // In a narrow terminal the one column can be taller than the screen: drawn once to find
  // where the cursor's row lands, then again moved up so that row shows.
  let off = 0
  let dry = true
  let curY = 0
  const pt = (x: number, y: number, s: string, width: number, style: any) => {
    const yy = y - off
    if (dry || yy < r.y || yy >= r.y + r.rows) return
    put(frame, x, yy, s, width, style)
  }
  const pt2 = (x: number, y: number, s: string, style: any): number => {
    const w = widthOf(s ?? "")
    pt(x, y, s, w, style)
    return x + w
  }
  const two = r.columns >= 160
  const draw = () => {
    const p = vm.page
    if (!p) return
    const rows: string[] = p.rows.map((x: Json) => x.id)
    const cur = rows[vm.cursor] ?? ""
    const edit = p.edit
    const gap = 6
    const lw = two ? Math.round((r.columns - gap) * 0.54) : r.columns
    const L: Rect = { ...r, columns: lw }
    const R: Rect = two ? { ...r, x: r.x + lw + gap, columns: r.columns - lw - gap } : r
    const section = (c: Rect, y: number, n: number) => {
      const s = p.sections[n - 1]
      const x = pt2(c.x, y, s.title, st.bold)
      pt(x + 2, y, s.sub, c.columns - (x - c.x) - 6, st.muted)
      pt(c.x + c.columns - 1, y, String(n), 1, st.faint)
    }
    // A row: the band and ▌ when the cursor is on it; its label in a column of 14.
    const row = (c: Rect, y: number, id: string, label: string, value: string, right: string, valueStyle: any) => {
      const on = id === cur
      if (on) curY = y
      if (on) pt(c.x, y, "▌" + " ".repeat(c.columns - 1), c.columns, st.sel)
      const sty = on ? st.sel : undefined
      pt(c.x + 2, y, label, 14, sty)
      const rw = widthOf(right)
      pt(c.x + 17, y, value, c.columns - 19 - (rw ? rw + 2 : 0), on ? st.sel : (valueStyle ?? sty))
      if (rw) pt(c.x + c.columns - rw, y, right, rw, on ? st.sel : st.faint)
    }
    const typed = (field: string, shown: string) => (edit?.field === field ? `${edit.text}▏` : shown)

    // ---- left: 模型, the month, 快捷键
    let y = r.y
    const t = pt2(L.x, y, "设置", st.bold)
    pt(t + 2, y, "改了马上生效", 20, st.muted)
    y += 2
    section(L, y++, 2)
    const m = p.model
    if (!m) {
      pt(L.x, ++y, "找不到配置目录（TSCOPE_CONFIG_DIR），设置存不下来。", L.columns, st.muted)
      y += 2
    } else {
      y++
      row(L, y++, "on", "模型功能", m.enabled ? "[x] 打开" : "[ ] 关", "问这条会话、回合摘要、判定列、用一句话问", undefined)
      y++
      row(L, y++, "service", "服务", m.kind === "anthropic" ? "[Anthropic]  OpenAI 兼容" : " Anthropic  [OpenAI 兼容]", "", undefined)
      y++
      row(L, y++, "url", "地址", typed("url", m.base_url), edit?.field === "url" ? `${p.keys.save} 存下 · ${p.keys.cancel} 不改了` : "", undefined)
      y++
      const key = m.key_set || String(m.key).startsWith("用环境") ? `${m.key}，这里不显示` : "还没有（在桌面版的设置里填，或 tscope llm key）"
      row(L, y++, "key", "API key", key, "", m.ready || !m.enabled ? st.muted : st.bad)
      y++
      const anth = m.kind === "anthropic"
      row(L, y++, "model", "默认模型", typed("model", `${m.model || "（没填）"}${anth ? " ▾" : ""}`), anth ? `${p.keys.toggle} 换一个` : "每次发送前还能换", undefined)
      y++
      const test = p.test ? (p.test.bad ? p.test.text : `✓ ${p.test.text}`) : "还没试过"
      row(L, y++, "test", "测试连接", test, `在这一行按 ${p.keys.toggle} 再试`, p.test?.bad ? st.bad : p.test ? undefined : st.faint)
      y += 2
      // 这个月花在模型上
      const sp = p.spend
      const x = pt2(L.x + 2, y, "这个月花在模型上  ", st.muted)
      const x2 = pt2(x, y, sp.usd_text, st.bold)
      pt(x2 + 2, y, sp.tokens_text, 20, st.muted)
      y++
      const most = Math.max(0, ...sp.lines.map((l: Json) => l.usd))
      for (const l of sp.lines) {
        pt(L.x + 4, y, l.name, 12, undefined)
        // No bar for a feature not used this month.
        const w = l.count === 0 ? 0 : most > 0 ? Math.max(1, Math.round((l.usd / most) * 24)) : 1
        pt(L.x + 17, y, "▆".repeat(w), w, st.faint)
        pt(L.x + 17 + (w ? w + 2 : 0), y, l.text, L.columns - 21 - w, st.muted)
        y++
      }
    }
    y += 1
    section(L, y++, 5)
    row(L, y++, "keys", "", p.keys_line ?? "", `${p.keys.toggle} 打开整张表`, undefined)

    // ---- right: 来源, 发送, 外观 (under the left in a narrow terminal)
    y = two ? r.y : y + 2
    section(R, y++, 1)
    p.sources.forEach((s: Json, i: number) => {
      row(R, y, `source:${i}`, s.name, s.path, s.count, undefined)
      y++
    })
    if (edit?.field === "add") pt(R.x + 2, y++, `添加目录：${edit.text}▏  ${p.keys.save} 添加 · ${p.keys.cancel} 不加了`, R.columns - 2, st.sel)
    pt(R.x + 2, y++, `+ 添加目录 ${p.keys.add}   移除 ${p.keys.remove}   重建索引 ${p.keys.rebuild}`, R.columns - 2, st.muted)
    y++
    section(R, y++, 3)
    if (m) {
      y++
      row(R, y++, "confirm", "先给我看", m.confirm_first ? "[x] 开" : "[ ] 关", "", undefined)
      for (const l of wrap("第一次在一个项目里用模型功能时，先列出要发的内容、多少 token、多少钱，确认了才发。", R.columns - 2)) pt(R.x + 2, y++, l, R.columns - 2, st.muted)
      p.places.forEach((l: Json, i: number) => {
        row(R, y, `place:${i}`, l.name, "", `${l.when}  恢复`, undefined)
        y++
      })
    }
    y++
    section(R, y++, 4)
    y++
    const swatch = (c: Json) => (c.on ? `[x] ${c.label}` : `[ ] ${c.label}`)
    row(R, y++, "colors", "颜色", p.look.choices.map(swatch).join("  "), "", undefined)
    y++
    row(R, y++, "font", "字号", typed("font", `${p.look.font_size}（桌面版）`), p.look.font_note, undefined)
    y++
    pt(R.x + 2, y, "终端版", 14, undefined)
    pt(R.x + 17, y, p.look.terminal, R.columns - 17, st.muted)
  }
  draw()
  if (!two && curY - r.y > r.rows - 3) off = curY - r.y - (r.rows - 3)
  dry = false
  draw()
}

/** 设置 › 快捷键 (design/v4 tui-keys): the groups on the left, the open group's actions on the
 *  right (or what a search found), scrolled to the selected one; under it what a new key
 *  clashes with. */
function keyCenter(frame: Frame, r: Rect, c: Json, st: Styles) {
  const wide = r.columns >= 160
  const L1 = wide ? 30 : 22
  const nameW = wide ? 36 : 26
  const keysW = wide ? 20 : 16
  let y = r.y
  let x = put2(frame, r.x, y, "设置 › ", st.muted)
  x = put2(frame, x, y, "快捷键", st.bold)
  put(frame, x + 2, y, c.sub, r.columns - (x + 2 - r.x) - 36, st.muted)
  const box = c.stage === "search" ? `搜：${c.query}▏` : c.query ? `搜：${c.query}` : "/ 搜动作或按键"
  put(frame, r.x + r.columns - 34, y, box, 34, c.stage === "search" ? st.sel : st.muted)
  y += 2
  // ---- left: the groups
  c.groups.forEach((g: Json, i: number) => {
    const yy = y + i * 2
    if (yy >= r.y + r.rows) return
    const on = i === c.group && !c.searching
    if (on) put(frame, r.x, yy, "▌" + " ".repeat(L1 - 2), L1 - 1, st.sel)
    put(frame, r.x + 2, yy, g.name, L1 - 16, on ? st.selBold : st.muted)
    const n = String(g.count)
    put(frame, r.x + L1 - 3 - n.length, yy, n, n.length, on ? st.sel : st.muted)
    if (g.changed > 0) put(frame, r.x + L1 - 13, yy, `改过 ${g.changed}`, 8, on ? st.sel : st.muted)
  })
  for (let yy = r.y + 2; yy < r.y + r.rows; yy++) put(frame, r.x + L1, yy, "│", 1, st.muted)
  // ---- right: the rows, one line each, with a heading where the page part changes
  const X = r.x + L1 + 3
  const W = r.columns - L1 - 3
  const hx = put2(frame, X, y, c.heading, st.bold)
  put(frame, hx + 2, y, c.heading_sub, W - (hx + 2 - X), st.muted)
  y += 2
  const lines: Json[] = []
  let last = ""
  let selAt = 0
  c.rows.forEach((row: Json, i: number) => {
    const sub = c.searching ? (row.sub ? `${row.group} · ${row.sub}` : row.group) : row.sub
    if (sub && sub !== last) {
      if (lines.length) lines.push({ kind: "gap" })
      lines.push({ kind: "sub", text: sub })
    }
    last = sub
    if (i === c.row) selAt = lines.length
    lines.push({ kind: "row", row, i })
    if (i === c.row && c.stage === "conflict" && c.conflict_sub) lines.push({ kind: "more", text: c.conflict_sub })
  })
  const room = r.y + r.rows - 2 - y
  const off = Math.max(0, Math.min(selAt - Math.floor(room / 2), lines.length - room))
  lines.slice(off, off + room).forEach((l: Json, k: number) => {
    const yy = y + k
    if (l.kind === "sub") put(frame, X, yy, l.text, W, st.muted)
    if (l.kind === "more") put(frame, X + nameW + keysW, yy, l.text, W - nameW - keysW, st.muted)
    if (l.kind !== "row") return
    const row = l.row
    const sel = l.i === c.row
    const bg = sel ? st.sel : undefined
    if (sel) put(frame, X - 2, yy, "▌" + " ".repeat(W + 1), W + 2, st.sel)
    put(frame, X, yy, row.name, nameW - 2, sel ? st.selBold : row.fixed ? st.muted : bg)
    let right = ""
    let rightStyle = sel ? st.sel : st.muted
    if (sel && c.stage === "capture") {
      put(frame, X + nameW, yy, "按新键…", keysW, st.selBold)
      right = "Esc 放弃"
    } else if (sel && c.stage === "conflict") {
      const kx = put2(frame, X + nameW, yy, `${c.old ?? ""} → `, st.sel)
      put(frame, kx, yy, c.pressed ?? "", keysW, st.bad)
      right = c.conflict ?? ""
      rightStyle = st.bad
    } else {
      put(frame, X + nameW, yy, row.keys.join("  "), keysW - 2, bg)
      if (row.fixed) right = "固定"
      else if (row.changed) right = `改过 · ${row.was}`
    }
    if (right) put(frame, X + nameW + keysW, yy, right, W - nameW - keysW, rightStyle)
  })
  if (off + room < lines.length) put(frame, X, y + room, `往下还有 ${lines.length - off - room} 行`, W, st.muted)
  // What the last key did, on the bottom line.
  if (c.note) put(frame, X, r.y + r.rows - 1, c.note.text, W, c.note.bad ? st.bad : st.base)
}

/** 判定列 (design/v4 B3): the columns on the left; on the right the open one's question, its
 *  three steps, the trial as figures and a 2×2 grid, what 对全部运行 sends, then the items
 *  the model disagreed on with its reason. */
function judges(frame: Frame, r: Rect, vm: Json, st: Styles) {
  const p = vm.page
  if (p?.new) {
    judges(frame, r, { ...vm, page: { ...p, new: null, stage: "idle" } }, st)
    newJudge(frame, r, p, st)
    return
  }
  const keys = p?.keys ?? {}
  let y = r.y
  if (!p || p.judges.length === 0) {
    // 一列都还没有 (b3-states): what a column is; on the right whether what it needs is there.
    const e = p?.empty
    title(frame, r, y++, "判定列", st)
    y++
    const PW = e ? Math.max(widthOf(e.labelled), widthOf(e.model)) + 2 : 0
    const W = Math.min(r.columns - PW - 12, 84)
    const top = y
    for (const t of e?.lines ?? [p?.about ?? ""]) for (const l of wrap(t, W)) put(frame, r.x, y++, l, W)
    if (e && r.columns > W + PW + 8) {
      const X = r.x + W + 6
      paint(frame, { x: X - 2, y: top - 1, columns: PW + 4, rows: 5 }, st.panel ?? st.sel)
      put(frame, X, top, "现在", PW, st.bold)
      put(frame, X, top + 1, e.labelled, PW, e.labelled_ok ? st.base : st.muted)
      put(frame, X, top + 2, e.model, PW, e.model_on ? st.base : st.muted)
    }
    y += 2
    const button = `${keys.new ?? "n"} 加一列判定`
    put(frame, r.x, y, button, widthOf(button), st.bold)
    if (e?.off_hint) put(frame, r.x + widthOf(button) + 4, y, e.off_hint, r.columns - widthOf(button) - 4, st.muted)
    y += 2
    if (p?.failed) put(frame, r.x, y++, p.failed, r.columns, st.bad)
    return
  }
  const LW = Math.min(54, Math.max(36, Math.floor(r.columns * 0.24)))
  const onJudges = p.focus === "judges"
  // The columns, and how far each got.
  const x0 = put2(frame, r.x, y, "判定列", st.bold)
  put(frame, x0 + 2, y, p.count ?? "", LW - (x0 + 2 - r.x), st.muted)
  y += 2
  p.judges.forEach((j: Json, i: number) => {
    if (y + 2 > r.y + r.rows - 2) return
    const on = i === p.at
    if (on) {
      paint(frame, { x: r.x, y, columns: LW, rows: 2 }, st.sel)
      for (let k = 0; k < 2; k++) text(frame, r.x, y + k, "▌", onJudges ? st.selBold : st.sel)
    }
    put(frame, r.x + 2, y, j.name, LW - 3, on ? st.selBold : undefined)
    const subStyle = j.failed ? (on && st.pal ? frame.styles.style({ fg: st.pal.bad, bg: st.pal.sel }) : st.bad) : on ? st.sel : st.muted
    put(frame, r.x + 2, y + 1, j.sub, LW - 3, subStyle)
    y += 3
  })
  put(frame, r.x + 2, y, `+ 加一列  ${keys.new ?? "n"}`, LW - 3, st.muted)
  for (let yy = r.y; yy < r.y + r.rows; yy++) text(frame, r.x + LW + 2, yy, "│", st.kind.track)

  const RX = r.x + LW + 5
  const RW = r.x + r.columns - RX
  let ry = r.y
  put(frame, RX, ry++, p.name, RW, st.bold)
  for (const l of wrap(p.question, RW).slice(0, 2)) put(frame, RX, ry++, l, RW)
  ry++
  // 问题 → 在你标过的上试跑 → 对全部运行.
  let sx = RX
  const steps: Json[] = p.steps ?? []
  steps.forEach((s, i) => {
    const current = !s.done && steps.slice(0, i).every((x) => x.done)
    const label = s.done ? `✓ ${s.text}` : `${i + 1} ${s.text}`
    sx = put2(frame, sx, ry, label, current ? st.bold : s.done ? undefined : st.muted)
    if (i < steps.length - 1) sx = put2(frame, sx + 2, ry, "────", st.kind.track) + 2
  })
  ry += 2
  // The trial: three figures, then the grid; what 对全部运行 sends on the right.
  const top = ry
  let bottom = ry
  let cardX = RX
  const tr = p.trial
  if (tr) {
    let fy = top
    for (const f of tr.figures as Json[]) {
      put(frame, RX, fy++, f.big, 28, st.bold)
      put(frame, RX, fy++, f.label, 28)
      put(frame, RX, fy++, f.sub, 28, st.muted)
      fy++
    }
    const GX = RX + 32
    const CW = 14
    const LBL = 9
    const cx = (c: number) => GX + LBL + c * (CW + 2)
    put(frame, cx(0) + Math.floor((CW - 7) / 2), top, "模型 是", 7, st.muted)
    put(frame, cx(1) + Math.floor((CW - 7) / 2), top, "模型 否", 7, st.muted)
    const c = st.pal
    const agree = c ? frame.styles.style({ fg: c.ink, bg: mix(c.ink, c.bg, 0.68), bold: true }) : frame.styles.style({ inverse: true, bold: true })
    const differ = c ? frame.styles.style({ fg: c.ink, bg: c.bad_soft ?? mix(c.bad, c.bg, 0.7), bold: true }) : frame.styles.style({ bg: 1, bold: true })
    const cross = c ? frame.styles.style({ fg: c.bad, bg: c.bad_soft ?? mix(c.bad, c.bg, 0.7) }) : frame.styles.style({ bg: 1 })
    ;(tr.grid as Json[][]).forEach((row, i) => {
      const gy = top + 2 + i * 4
      put(frame, GX, gy + 1, i === 0 ? "人工 是" : "人工 否", LBL, st.muted)
      row.forEach((cell, j) => {
        const box: Rect = { x: cx(j), y: gy, columns: CW, rows: 3 }
        paint(frame, box, cell.agree ? agree : differ)
        const n = String(cell.n)
        text(frame, box.x + Math.floor((CW - widthOf(n)) / 2), gy + 1, n, cell.agree ? agree : differ)
        if (!cell.agree) text(frame, box.x + CW - 2, gy, "✗", cross)
      })
    })
    let ny = top + 2 + 2 * 4
    put(frame, GX + LBL, ny++, tr.note, cx(1) + CW - GX - LBL + 12, st.muted)
    if (tr.by) put(frame, GX + LBL, ny++, tr.by, RX + RW - GX - LBL, st.muted)
    bottom = Math.max(fy - 1, ny)
    cardX = cx(1) + CW + 8
  }
  const card = p.card
  if (card) {
    // A narrow terminal: the card under the grid.
    let cy = top
    if (RX + RW - cardX < 36) {
      cardX = RX
      cy = bottom + 2
    }
    const cw = RX + RW - cardX
    put(frame, cardX, cy++, card.title, cw, st.bold)
    for (const l of card.lines as string[]) for (const w of wrap(l, cw)) put(frame, cardX, cy++, w, cw, card.warn ? st.bad : st.muted)
    if (p.stage === "running" && p.progress) {
      const [done, total] = p.progress as [number, number]
      const bw = Math.min(40, cw)
      const fill = total ? Math.round((done / total) * bw) : 0
      cy++
      put2(frame, cardX, cy, "█".repeat(fill), st.bold)
      put2(frame, cardX + fill, cy++, "░".repeat(bw - fill), st.muted)
      cy++
      put(frame, cardX, cy++, `${keys.stop ?? "Esc"} 停下`, cw, st.bold)
    } else if (card.go || card.edit) {
      cy++
      let kx = cardX
      if (card.go) {
        kx = put2(frame, kx, cy, keys.start ?? "Enter", st.bold)
        kx = put2(frame, kx + 1, cy, card.go) + 5
      }
      if (card.edit) {
        kx = put2(frame, kx, cy, keys.edit ?? "e", st.bold)
        put2(frame, kx + 1, cy, "改问题", st.muted)
      }
      cy++
    }
    // What the last Enter did, or why it could not.
    for (const [m, style] of [[p.last, undefined], [p.failed, st.bad]] as [string, any][])
      if (m) for (const w of wrap(m, cw).slice(0, 3)) put(frame, cardX, ++cy, w, cw, style)
    bottom = Math.max(bottom, cy)
  }
  // The items: 不一致 / 试跑的 / 全部.
  ry = bottom + 2
  if (ry >= r.y + r.rows - 2) return
  let tx = RX
  for (const t of p.tabs as Json[]) {
    const label = ` ${t.label} `
    tx = put2(frame, tx, ry, label, t.on ? st.selBold : st.muted) + 2
  }
  tx = put2(frame, tx, ry, `${keys.tab ?? "Tab"} 换`, st.muted)
  const note = p.rows_note ?? ""
  if (tx + 4 + widthOf(note) <= RX + RW) right(frame, RX, ry, note, RW, st.muted)
  ry++
  for (let c = RX; c < RX + RW; c++) text(frame, c, ry, "─", st.kind.track)
  ry++
  const rows: Json[] = p.rows ?? []
  if (!rows.length) put(frame, RX, ry, p.rows_empty ?? "", RW, st.muted)
  // Two lines a row; the list scrolls to keep the selected row on screen.
  const room = Math.max(1, Math.floor((r.y + r.rows - ry) / 2))
  const first = Math.max(0, Math.min(p.row - room + 1, rows.length - room))
  const TW = Math.min(30, Math.max(18, Math.floor(RW * 0.18)))
  rows.slice(first, first + room).forEach((row, k) => {
    const i = first + k
    const on = i === p.row && !onJudges
    const style = on ? st.sel : undefined
    if (on) paint(frame, { x: RX - 1, y: ry, columns: RW + 1, rows: 1 }, st.sel)
    const muted = on ? st.sel : st.muted
    put(frame, RX, ry, row.title, TW, style)
    let x = put2(frame, RX + TW + 2, ry, row.sub, muted) + 3
    if (row.you) x = put2(frame, x, ry, `你 ${row.you} · `, style)
    x = put2(frame, x, ry, "模型 ", style)
    const red = on && st.pal ? frame.styles.style({ fg: st.pal.bad, bg: st.pal.sel }) : st.bad
    x = put2(frame, x, ry, row.model, row.agree === false ? red : style)
    if (row.agree === false) x = put2(frame, x + 1, ry, "✗", red)
    const step = row.step ? `${row.step} ›` : "›"
    const sw = widthOf(step)
    put(frame, x + 2, ry, row.why, RX + RW - x - 2 - sw - 3, style)
    right(frame, RX, ry, step, RW, muted)
    ry += 2
  })
  if (p.stage === "confirm" && p.send_card) {
    const k = p.keys ?? {}
    sendCardBox(frame, r, p.send_card, [[k.send ?? "Enter", "发送"], [k.cancel ?? "Esc", "返回"]], st)
  }
}

/** 加一列: the question, then which label means 是 and which 否. */
/** A dialog's frame in the middle of `area`: where to write in it and where its buttons go. */
function dialog(frame: Frame, area: Rect, w: number, h: number, st: Styles) {
  const W = Math.min(area.columns - 6, w)
  const H = Math.min(area.rows - 2, h)
  const x = area.x + Math.floor((area.columns - W) / 2)
  const y0 = area.y + Math.max(1, Math.floor((area.rows - H) / 2))
  for (let i = 0; i < H; i++) text(frame, x, y0 + i, " ".repeat(W))
  box(frame, { x, y: y0, columns: W, rows: H }, st)
  return { X: x + 3, y: y0 + 1, inner: W - 6, end: y0 + H - 2 }
}

/** 加一列判定 (design/v4 b3-dialogs): 1 / 3 the question; 2 / 3 and 3 / 3 the labels with their
 *  keys and how many carry each. */
function newJudge(frame: Frame, r: Rect, p: Json, st: Styles) {
  const n = p.new
  const k = p.keys ?? {}
  const q = n.step === "question"
  const items: Json[] = n.items ?? []
  const h = q ? 11 + (n.note && n.editing ? 2 : 0) : items.length + 10 + (n.step === "no" ? 1 : 0)
  const { X, inner, end, y: top } = dialog(frame, r, q ? 80 : 64, h + (p.failed ? 1 : 0), st)
  let y = top
  put(frame, X, y, n.title || (n.editing ? "改问题" : "加一列判定"), inner, st.bold)
  y += 2
  if (q) {
    put(frame, X, y++, "问一个是非题，模型对每条轨迹回答是或否", inner, st.muted)
    y++
    for (const l of wrap(`${n.draft}▏`, inner).slice(0, 2)) put(frame, X, y++, l, inner, st.sel)
    y++
    const say = n.editing ? n.note : "下一步选你标的哪个标注算“是”、哪个算“否”，用来试跑对比"
    for (const l of wrap(say, inner).slice(0, 2)) put(frame, X, y++, l, inner, st.muted)
  } else {
    if (n.step === "no" && n.yes) put(frame, X, y++, `“是”= ${n.yes}`, inner, st.muted)
    items.forEach((c: Json, i: number) => {
      const on = i === n.pick
      const style = on ? st.sel : c.taken ? st.muted : undefined
      put(frame, X, y, `${on ? "›" : " "} ${c.key}  ${c.taken ? `${c.name}（已经算“是”）` : c.name}`, inner - 12, style)
      right(frame, X, y++, c.count, inner, on ? st.sel : st.muted)
    })
    y++
    put(frame, X, y++, "至少要有两种标注；“是”和“否”不能是同一个。", inner, st.muted)
  }
  if (p.failed) put(frame, X, end - 2, p.failed, inner, st.bad)
  const go = n.editing ? "改好了" : q ? "下一步" : "选这个"
  const back = n.editing ? "不改" : q ? "取消" : "上一步"
  buttons(frame, X, end, inner, [[k.next ?? k.pick ?? "Enter", go], [k.back ?? "Esc", back]], "", st)
}

/** 发给模型之前 (design/v4 b3-dialogs): how many, how many tokens and how much, where; what each
 *  request carries and the first as it goes; then the keys. */
function sendCardBox(frame: Frame, area: Rect, c: Json, keys: [string, string][], st: Styles, remember?: string) {
  const first: string[] = c.first ?? []
  const h = 12 + first.length + (c.note ? 1 : 0) + (remember ? 2 : 0)
  const { X, inner, end, y: top } = dialog(frame, area, 84, h, st)
  let y = top
  put(frame, X, y, "发给模型之前", inner, st.bold)
  y += 2
  const col = Math.floor(inner / 3)
  ;(c.figures ?? []).forEach((f: Json, i: number) => {
    put(frame, X + i * col, y, f.big, col - 2, st.bold)
    put(frame, X + i * col, y + 1, f.label, col - 2, st.muted)
    put(frame, X + i * col, y + 2, f.sub, col - 2, st.muted)
  })
  y += 4
  for (const l of wrap(c.each ?? "", inner).slice(0, 2)) put(frame, X, y++, l, inner, st.muted)
  for (const l of first) put(frame, X + 2, y++, l, inner - 2, st.panel)
  if (c.note) put(frame, X, y++, c.note, inner, st.muted)
  if (remember) {
    y++
    put(frame, X, y++, `${c.remember ? "[x]" : "[ ]"} ${remember}`, inner, st.muted)
  }
  buttons(frame, X, end, inner, keys, "", st)
}

/** 导出 (design/v4 b3-dialogs 从列表导出): the formats (Tab changes), what goes out, how big,
 *  where it is written, that it is redacted; nothing is written before Enter. */
function exportBox(frame: Frame, area: Rect, s: Json, st: Styles) {
  const k = s.keys ?? {}
  const plan = s.stage === "plan"
  const title = s.stage === "done" ? "导出好了" : s.stage === "writing" ? "正在导出……" : s.stage === "failed" ? "没导出来" : "导出"
  const result: string[] = s.result ? wrap(s.result, 70).slice(0, 3) : []
  const changes: string[] = s.changes ? wrap(s.changes, 60).slice(0, 2) : []
  const { X, inner, end, y: top } = dialog(frame, area, 84, 13 + changes.length + result.length, st)
  let y = top
  put(frame, X, y, title, inner, st.bold)
  y += 2
  if (plan) {
    let c = X
    for (const [n, on] of s.formats as [string, boolean][]) {
      const short = n.split(/\s+/)[0].replace("-Format", "")
      c = put2(frame, c, y, on ? ` ${short} ` : `[${short}]`, on ? st.sel : st.muted) + 2
    }
    y += 2
  }
  const row = (label: string, value: string, style?: any) => {
    put(frame, X, y, label, 8, st.muted)
    put(frame, X + 10, y++, value, inner - 10, style)
  }
  row("导出什么", s.what)
  row("多大", s.size)
  row("写到", s.to)
  row("脱敏", "打开 · 去掉密钥、邮箱和本机路径里的用户名")
  for (const l of changes) put(frame, X + 10, y++, l, inner - 10, st.muted)
  if (result.length) y++
  for (const l of result) put(frame, X, y++, l, inner, s.stage === "failed" ? st.bad : undefined)
  if (plan) buttons(frame, X, end, inner, [[k.go ?? "Enter", "导出"], [k.close ?? "Esc", "关掉"], [k.next ?? "Tab", "换格式"]], "", st)
  else if (s.stage !== "writing") buttons(frame, X, end, inner, [[k.close ?? "Esc", "关掉"]], "", st)
}

/** 用一句话问 (design/v4 b3-dialogs): the sentence; before it goes, 发给模型之前; then the query
 *  the model wrote, to put in the page's box (Enter), ask again (Tab) or close. */
function tqlAskBox(frame: Frame, area: Rect, a: Json, screen: string, st: Styles) {
  const k = a.keys ?? {}
  if (a.stage === "confirm" && a.card) {
    sendCardBox(frame, area, a.card, [[k.send ?? "Enter", "发送"], [k.back ?? "Esc", "返回"]], st, `这里以后不用再问 ${k.never ?? "Space"}`)
    return
  }
  const W = Math.min(area.columns - 6, 80) - 6
  const tql: string[] = a.stage === "answered" ? wrap(a.tql ?? "", W - 2) : []
  const note: string[] = a.stage === "answered" ? wrap(a.answer_note ?? "", W).slice(0, 2) : []
  // Title, the sentence, the note, the query, the buttons, a blank line between each.
  const h = a.stage === "answered" ? 9 + note.length + tql.length : a.stage === "failed" ? 10 : 9
  const { X, inner, end, y: top } = dialog(frame, area, 80, h, st)
  let y = top
  put(frame, X, y, "用一句话问", inner, st.bold)
  y += 2
  if (a.stage === "typing") {
    for (const l of wrap(`${a.draft}▏`, inner).slice(0, 2)) put(frame, X, y++, l, inner, st.sel)
    y++
    const say = screen === "review" ? "说要审查哪些轨迹。模型写出查询，放进审查页的查询框，你看过再运行。" : "说要统计哪些会话。模型写出查询，放进统计页的查询框，你看过再运行。"
    for (const l of wrap(say, inner).slice(0, 2)) put(frame, X, y++, l, inner, st.muted)
    buttons(frame, X, end, inner, [[k.ask ?? "Enter", "让模型写"], [k.close ?? "Esc", "关掉"]], "", st)
    return
  }
  put(frame, X, y++, a.asked, inner, st.muted)
  y++
  if (a.stage === "waiting") {
    put(frame, X, y, "模型正在写查询……", inner, st.muted)
    buttons(frame, X, end, inner, [[k.wait_close ?? "Esc", "不等了"]], "", st)
  } else if (a.stage === "answered") {
    for (const l of note) put(frame, X, y++, l, inner, st.muted)
    y++
    for (const l of tql) put(frame, X + 2, y++, l, inner - 2, st.panel)
    buttons(frame, X, end, inner, [[k.put ?? "Enter", "放进查询框"], [k.again ?? "Tab", "再问一句"], [k.answered_close ?? "Esc", "关掉"]], "", st)
  } else {
    for (const l of wrap(a.failed ?? "", inner).slice(0, 3)) put(frame, X, y++, l, inner, st.bad)
    buttons(frame, X, end, inner, [[k.retry ?? "Enter", "改一改再问"], [k.failed_close ?? "Esc", "关掉"]], "", st)
  }
}

/** 打开 HuggingFace 数据集 (06 M6-8): the name; what the first rows are recognised as and
 *  what the mapping makes of them; in 改映射 one row per field, the chosen one marked. */
/** 打开 HuggingFace 数据集 and 改映射 (design/v4 b3-dialog-data): the name; looked at, what the
 *  rows are read as, the files and the first 3 rows; downloading, a bar a file; broken off,
 *  which file; 改映射, the rows on the left and row 1 as read on the right. */
function hubOpenBox(frame: Frame, area: Rect, h: Json, st: Styles) {
  const mapping = h.stage === "mapping"
  const w = Math.min(area.columns - 6, mapping ? 132 : 104)
  const tall = mapping ? Math.max((h.rows ?? []).length, Math.min(16, (h.mapping?.first?.steps ?? []).length + 3)) + 7 : 0
  const bars = (h.getting?.files ?? []).length
  const hgt = Math.min(area.rows - 2, mapping ? tall : h.stage === "listed" ? 22 : h.stage === "getting" ? bars + 13 : 11)
  const x = area.x + Math.floor((area.columns - w) / 2)
  const y0 = area.y + Math.max(1, Math.floor((area.rows - hgt) / 2))
  box(frame, { x, y: y0, columns: w, rows: hgt }, st)
  const X = x + 3
  const inner = w - 6
  const end = y0 + hgt - 2
  const k = h.keys ?? {}
  let y = y0 + 1
  if (mapping) {
    put(frame, X, y, h.mapping?.title ?? "改映射", inner, st.bold)
    mappingRows(frame, X, y + 2, inner, end - 2, h, st)
    buttons(frame, X, end, inner, [[k.save, "存为我的映射"], [k.back, "返回"]], h.note ?? `${k.down}/${k.up} 选一项   ${k.change} 换列或换样子`, st)
    return
  }
  put(frame, X, y, "打开 HuggingFace 数据集", inner, st.bold)
  y += 2
  if (h.stage === "typing" || h.stage === "failed" || h.stage === "listed" || h.stage === "listing") {
    const name = `${h.name}${h.typing ? "▏" : ""}`
    put(frame, X, y, name, inner, h.typing ? st.sel : st.base)
    y += 2
  } else {
    put(frame, X, y, h.name, inner, st.base)
    y += 2
  }
  if (h.stage === "listing") put(frame, X, y, "正在问 Hub 这个数据集有哪些文件，读前几行……", inner, st.muted)
  if (h.stage === "typing" || h.stage === "failed") {
    if (h.note) for (const l of wrap(h.note, inner).slice(0, 3)) put(frame, X, y++, l, inner, h.stage === "failed" ? st.bad : st.muted)
    buttons(frame, X, end, inner, [[k.look, "查看"], [k.close, "取消"]], "", st)
    return
  }
  if (h.stage === "listed") {
    hubListed(frame, X, y, inner, end - 2, h, st)
    buttons(frame, X, end, inner, [[k.go, h.go], [k.mapping, "改映射"], [k.close, "取消"]], h.foot ?? "", st)
    return
  }
  if (h.stage === "getting") {
    const g = h.getting ?? {}
    if (g.total) {
      const nx = put2(frame, X, y, g.total, st.bold)
      put(frame, nx + 2, y, g.eta ?? "", inner, st.muted)
      y += 2
    }
    const names = (g.files ?? []).map((f: Json) => widthOf(f.name))
    const nw = Math.min(40, Math.max(0, ...names))
    const bw = Math.max(10, Math.min(30, inner - nw - 18))
    for (const f of g.files ?? []) {
      if (y >= end - 3) break
      put(frame, X, y, f.name, nw, st.base)
      progressBar(frame, X + nw + 3, y, bw, f.fill, st)
      put(frame, X + nw + 3 + bw + 2, y, f.text, inner - nw - bw - 5, st.muted)
      y += 1
    }
    put(frame, X, y + 1, g.say ?? "", inner, st.muted)
    if (h.local) buttons(frame, X, end, inner, [[k.stop, "关掉"]], "", st)
    else buttons(frame, X, end, inner, [[k.background, "放到后台"], [k.stop, "停下"]], "（下好的留着，下次接着下）", st)
    return
  }
  if (h.stage === "unfinished") {
    const u = h.unfinished ?? {}
    put(frame, X, y, u.line ?? "", inner, st.bad)
    put(frame, X, y + 1, u.sub ?? "", inner, st.muted)
    buttons(frame, X, end, inner, [[k.again, "再试一次"], [k.close, "关掉"]], "", st)
  }
}

/** A thin bar `w` cells wide, `fill` (0–1) of it in ink. */
function progressBar(frame: Frame, x: number, y: number, w: number, fill: number, st: Styles) {
  const n = Math.max(0, Math.min(w, Math.round(w * (fill ?? 0))))
  if (n > 0) text(frame, x, y, "━".repeat(n), st.bold)
  if (w > n) text(frame, x + n, y, "━".repeat(w - n), st.faint.track ?? st.muted)
}

/** The keys a box ends with, the first as its main one; `say` on the right. */
function buttons(frame: Frame, x: number, y: number, w: number, keys: [string, string][], say: string, st: Styles) {
  let c = x
  keys.forEach(([key, what], i) => {
    if (!key) return
    c = put2(frame, c, y, `${key} `, i === 0 ? st.bold : st.muted)
    c = put2(frame, c, y, what, i === 0 ? st.bold : st.base) + 4
  })
  if (say) right(frame, c, y, say, w - (c - x), st.muted)
}

/** Looked at: what the rows are read as (left), the files (right), the first 3 rows. */
function hubListed(frame: Frame, X: number, y: number, inner: number, end: number, h: Json, st: Styles) {
  const rw = Math.min(36, Math.floor(inner * 0.36))
  const lw = inner - rw - 4
  const RX = X + lw + 4
  if (h.title) {
    put(frame, X, y, h.title, lw, st.bold)
    put(frame, X, y + 1, h.sub ?? "", lw, st.muted)
  }
  let ly = y + 2
  for (const f of h.format ?? []) {
    if (ly >= end - 6) break
    put(frame, X, ly, f.what, 10, st.muted)
    const cx = put2(frame, X + 10, ly, f.column, st.base, lw - 10)
    if (f.note) put(frame, cx + 2, ly, f.note, lw - (cx + 2 - X), st.muted)
    ly++
  }
  if (h.files) {
    put(frame, RX, y, "文件", rw, st.bold)
    const lines = [h.files.line, h.files.here, h.files.to, h.files.free].filter((l: any) => !!l)
    lines.forEach((l: string, i: number) => put(frame, RX, y + 1 + i, l, rw, st.muted))
  }
  if (h.note) put(frame, X, ly++, h.note, inner, st.muted)
  let ry = Math.max(ly, y + 6) + 1
  const reads = h.reads ?? []
  if (!reads.length) return
  put(frame, X, ry, "前 3 行读出来是这样", inner, st.bold)
  ry++
  const tw = Math.min(34, Math.max(...reads.map((r: Json) => widthOf(r.task))))
  const bw = Math.max(8, Math.min(24, inner - tw - 40))
  for (const r of reads) {
    if (ry > end) break
    put(frame, X, ry, r.task, tw, st.base)
    const n = h.most ? Math.max(1, Math.round((bw * r.steps) / h.most)) : 1
    text(frame, X + tw + 3, ry, "▆".repeat(n), r.passed === true ? st.bold : r.passed === false ? st.kind.fail : st.muted)
    put(frame, X + tw + 3 + bw + 2, ry, r.text, inner - tw - bw - 5, r.passed === false ? st.bad : st.muted)
    ry++
  }
}

/** 改映射: the rows (▸ the chosen one) on the left, row 1 as read with them on the right. */
function mappingRows(frame: Frame, X: number, y: number, inner: number, end: number, h: Json, st: Styles) {
  const lw = Math.min(64, Math.floor(inner * 0.5))
  const RX = X + lw + 3
  const rw = inner - lw - 3
  let ly = y
  for (const r of h.rows ?? []) {
    if (ly > end) break
    const style = r.at ? st.sel : undefined
    if (r.at) text(frame, X, ly, " ".repeat(lw), st.sel)
    put(frame, X, ly, r.at ? "▸" : " ", 1, style ?? st.muted)
    put(frame, X + 2, ly, r.label, 12, style ?? st.muted)
    const value = r.typing ? `${r.value}▏` : r.kind === "shape" ? `${r.value} ▸` : r.value
    const cx = put2(frame, X + 14, ly, value, r.at ? st.selBold : r.kind === "more" ? st.muted : st.base, lw - 14)
    if (r.note) put(frame, cx + 2, ly, r.note, lw - (cx + 2 - X), style ?? st.muted)
    ly += 1
  }
  for (let i = y; i <= end; i++) text(frame, RX - 2, i, "│", st.faint.track ?? st.muted)
  const first = h.mapping?.first
  put(frame, RX, y, "第 1 行这样读出来", rw, st.muted)
  if (!first) {
    put(frame, RX, y + 1, "这样读不出轨迹：换一列或换个样子", rw, st.bad)
    return
  }
  const tx = put2(frame, RX, y + 1, first.task, st.bold, rw)
  put(frame, tx + 2, y + 1, first.head, rw - (tx + 2 - RX), st.muted)
  let ry = y + 3
  const steps = first.steps ?? []
  for (const s of steps) {
    if (ry > end) break
    if (ry === end && steps.length > ry - y - 3 + 1) {
      put(frame, RX, ry, `还有 ${steps.length - (ry - y - 3)} 步`, rw, st.muted)
      break
    }
    const res = String(s.result ?? "")
    const resW = Math.min(18, widthOf(res))
    put(frame, RX, ry, String(s.n).padStart(3), 3, st.muted)
    put(frame, RX + 4, ry, s.command, rw - 6 - resW, st.base)
    right(frame, RX + rw - resW, ry, res, resW, s.failed ? st.bad : st.muted)
    ry++
  }
}

function title(frame: Frame, r: Rect, y: number, s: string, st: Styles) {
  put(frame, r.x, y, s, r.columns, st.bold)
}

/** 主页's left column at a width: the rest is 这一周 (none in a narrow terminal). */
export function homeLeft(columns: number): number {
  return columns >= 150 ? Math.round(columns * 0.66) : columns
}

/** A small strip in cells (design/v4 B2): per turn the model's share ▆ then the tools' (▚ a
 *  subagent's), a red ▆ where a check failed, a cell between turns (· after you were away).
 *  `width` cells for the working time; returns the column after it. */
function cells(frame: Frame, y: number, x: number, t: Json, width: number, live: boolean, st: Styles, ticks: number[] = []): number {
  const turns: number[][] = t.turns ?? []
  const total = Math.max(1, t.ms ?? 0)
  const fails: number[] = t.fails ?? []
  if (!turns.length || width < 1) return x
  // A search's hits: ╹ under the cell each one is in.
  const tick = (c: number) => text(frame, c, y + 1, "╹", st.bold)
  if (turns.length * 2 > width) {
    for (const f of ticks) tick(x + Math.max(0, Math.min(width - 1, Math.floor((f * width) / total))))
    // Too many turns: one run, the model's share first, red cells kept.
    const model = turns.reduce((a, u) => a + u[2], 0)
    const tool = turns.reduce((a, u) => a + u[3], 0)
    const m = Math.max(1, Math.round((width * model) / Math.max(1, model + tool)))
    text(frame, x, y, "▆".repeat(m), st.kind.model)
    if (width > m) text(frame, x + m, y, "▆".repeat(width - m), st.kind.tool)
    for (const f of fails) text(frame, x + Math.min(width - 1, Math.floor((f * width) / total)), y, "▆", st.kind.fail)
  } else {
    const gaps = turns.length - 1
    const k = Math.max(width - gaps, turns.length) / total
    let c = x
    turns.forEach((u, i) => {
      const [a, b, model, tool, sub, away] = u
      if (i > 0) {
        if (away) text(frame, c, y, "·", st.muted)
        c++
      }
      const n = Math.max(1, Math.round((b - a) * k))
      const m = n > 1 ? Math.max(1, Math.round((n * model) / Math.max(1, model + tool))) : 1
      if (m > 0) text(frame, c, y, "▆".repeat(Math.min(m, n)), st.kind.model)
      if (n > m) {
        const subCells = Math.round(((n - m) * sub) / Math.max(1, tool))
        text(frame, c + m, y, "▆".repeat(n - m - subCells), st.kind.tool)
        if (subCells) text(frame, c + n - subCells, y, "▚".repeat(subCells), st.kind.subagent)
      }
      for (const f of fails) if (f >= a && f <= b) text(frame, c + Math.min(n - 1, Math.floor((f - a) * k)), y, "▆", st.kind.fail)
      const next = turns[i + 1]?.[0] ?? Infinity
      for (const f of ticks) if ((f >= a || i === 0) && f < next) tick(c + Math.max(0, Math.min(n - 1, Math.floor((f - a) * k))))
      c += n
    })
    x = c
    if (live) text(frame, x + 1, y, "●", st.kind.model)
    return x
  }
  if (live) text(frame, x + width + 1, y, "●", st.kind.model)
  return x + width
}

/** Bars from the bottom row `y`, `h` rows high, whole cells; the labels under them. */
function dayBars(frame: Frame, y: number, x: number, days: Json[], h: number, bw: number, gap: number, st: Styles) {
  const max = Math.max(1, ...days.map((d) => d.ms as number))
  days.forEach((d: Json, i: number) => {
    const today = i === days.length - 1
    const n = Math.round(((d.ms as number) / max) * h)
    const cx = x + i * (bw + gap)
    for (let row = 0; row < n; row++) text(frame, cx, y - row, " ".repeat(bw), today ? st.fill.ink : st.fill.track)
    put(frame, cx, y + 1, d.label, bw + gap - 1, today ? st.bold : st.muted)
  })
}

/** 第一次打开 (design/v4 b2-first, b3-states): each folder — how many sessions since when, a
 *  bar a month on one scale, the index — what can be opened already, and 添加目录: no file
 *  picker in a terminal, so a path, Tab completes. */
function first(frame: Frame, r: Rect, vm: Json, st: Styles) {
  const p = vm.page
  const keys = p.keys ?? {}
  const X = r.x + 2
  const W = r.columns - 4
  let y = r.y + 1
  put(frame, X, y++, p.title, W, st.bold)
  put(frame, X, y++, p.lead, W, st.muted)
  y++
  const nameW = Math.max(24, Math.floor(W * 0.18))
  const countW = 24
  const indexW = 34
  const histX = X + nameW + countW
  const histW = Math.max(8, Math.min(p.axis.months * 2, W - nameW - countW - indexW - 4))
  const idxX = X + W - indexW
  put(frame, X, y, "来源", nameW, st.muted)
  put(frame, X + nameW, y, "会话", countW, st.muted)
  put(frame, histX, y, `每个月 · ${p.axis.from}`, histW, st.muted)
  if (p.axis.months >= 10 && histW > widthOf(p.axis.from) + widthOf(p.axis.to) + 12) put(frame, histX + histW - widthOf(p.axis.to), y, p.axis.to, widthOf(p.axis.to), st.muted)
  put(frame, idxX, y, "索引", indexW, st.muted)
  y++
  put(frame, X, y++, "─".repeat(W), W, st.kind.track)
  const BARS = " ▁▂▃▄▅▆▇█"
  for (const [i, s] of (p.sources as Json[]).entries()) {
    put(frame, X, y, s.name, nameW - 2, st.bold)
    put(frame, X, y + 1, s.path, nameW - 2, st.muted)
    if (s.missing) {
      let x = put2(frame, X + nameW, y, "没找到这个目录", st.bold)
      x = put2(frame, x + 3, y, "放在别处？", st.muted)
      x = put2(frame, x, y, `添加目录 ${keys.add ?? "a"}`, st.base)
      put(frame, x + 3, y, s.missing_note, X + W - x - 3, st.muted)
    } else {
      put(frame, X + nameW, y, s.count, countW, st.bold)
      put(frame, X + nameW, y + 1, s.sub, countW - 1, st.muted)
      // A bar a month, two columns each: the lower row its height, the upper when it is tall.
      const step = Math.max(1, Math.floor(histW / Math.max(1, p.axis.months)))
      ;(s.bars as number[]).forEach((v, m) => {
        if (!v || m * step + 1 > histW) return
        const h = Math.max(1, Math.round(v * 16))
        text(frame, histX + m * step, y + 1, BARS[Math.min(8, h)], st.kind.track)
        if (h > 8) text(frame, histX + m * step, y, BARS[h - 8], st.kind.track)
      })
      if (s.index) {
        progressBar(frame, idxX, y + 1, 16, s.fill, st)
        put(frame, idxX + 18, y + 1, s.index, indexW - 18, st.muted)
      }
    }
    y += 2
    if (i < p.sources.length - 1) put(frame, X, y, "─".repeat(W), W, st.kind.track)
    y++
  }
  // 添加目录: the path, Tab completes, Enter adds.
  if (p.path != null) {
    y++
    put(frame, X, y, "添加目录", 10, st.base)
    const bw = Math.min(60, W - 40)
    put(frame, X + 10, y, `▏${p.path}`, bw, st.bold)
    text(frame, X + 10 + Math.min(bw - 1, widthOf(p.path) + 1), y, "▏", st.bold)
    put(frame, X + 12 + bw, y, `${keys.complete ?? "Tab"} 补全 · ${keys.done ?? "Enter"} 加上 · ${keys.close ?? "Esc"} 不加了`, W - bw - 12, st.muted)
    y += 2
  }
  // 已经可以看了.
  const recent: Json[] = p.recent ?? []
  if (recent.length && y + 3 < r.y + r.rows) {
    y++
    const e = put2(frame, X, y, "已经可以看了", st.bold)
    put(frame, e + 2, y, "最新的在前，建好一条多一条", W, st.muted)
    y += 2
    for (const row of recent) {
      if (y + 2 >= r.y + r.rows - 2) break
      const when = row.day ? `${String(row.day).replace(/^\d+月/, "")} ${row.clock}` : row.clock
      put(frame, X, y, when, 17, st.muted)
      put(frame, X + 18, y, row.title, W - 18 - 30, st.base)
      put(frame, X + 18, y + 1, row.meta, W - 18 - 30, st.muted)
      const m = String(row.money ?? "")
      put(frame, X + W - widthOf(m), y, m, widthOf(m), row.has_cost ? st.base : st.muted)
      const d = row.active ?? ""
      put(frame, X + W - 12 - widthOf(d), y, d, widthOf(d), st.muted)
      if (row.fails) put(frame, X + W - 28, y, `✗${row.fails}`, 5, st.bad)
      y += 2
    }
  }
}

function home(frame: Frame, r: Rect, vm: Json, st: Styles, ui?: Ui) {
  const p = vm.page
  const keys = p.keys ?? {}
  const W = homeLeft(r.columns)
  const L: Rect = { x: r.x, y: r.y, columns: W, rows: r.rows }
  let y = r.y
  if (p.resume) {
    const go = `${keys.resume ?? "Enter"} 继续  ${keys.list ?? "j"} 到列表`
    const c = put2(frame, L.x, y, "接着看", st.muted)
    put(frame, c + 2, y, p.resume.place, L.columns - (c + 2 - L.x) - widthOf(go) - 2, st.muted)
    put(frame, L.x + L.columns - widthOf(go), y, go, widthOf(go), st.base)
    y++
    const t = put2(frame, L.x, y, p.resume.title, st.bold, L.columns)
    put(frame, t + 2, y, p.resume.meta, L.x + L.columns - t - 2, st.muted)
    y += 2
    const s = ui?.strip
    if (s?.cells) {
      strip(frame, { x: L.x, y, columns: L.columns, rows: 3 }, s, st)
      // "停在这里" after the ▲ (which sits one to the right of a ✗ there).
      const fails = new Set((s.cells?.fails ?? []) as number[])
      for (const m of (s.marks ?? []) as number[]) {
        const at = fails.has(m) ? m + 1 : m
        if (s.mark_label) put(frame, L.x + at + 1, y + 2, s.mark_label, 10, st.muted)
      }
      y += 4
    }
    put(frame, L.x - 1, y, "─".repeat(L.columns + 1), L.columns + 1, st.kind.track)
    y++
  }
  // 最近的会话 and what the colours mean.
  let c = put2(frame, L.x, y, "最近的会话", st.bold)
  c = put2(frame, c + 2, y, "长度是用时 ", st.muted)
  for (const [k, name] of [["model", "模型"], ["tool", "工具"], ["fail", "没通过"]]) {
    c = put2(frame, c + 1, y, "▆", st.kind[k])
    c = put2(frame, c, y, name, st.muted)
  }
  const all = `${keys.all ?? "s"} 全部`
  put(frame, L.x + L.columns - widthOf(all), y, all, widthOf(all), st.muted)
  // 索引还在建 (b3-states): how far, under the heading; new sessions come in as it goes.
  if (p.indexing) {
    y++
    const e = put2(frame, L.x, y, p.indexing.text, st.muted, L.columns - 24)
    const bw = Math.min(22, L.x + L.columns - e - 4 - widthOf(all))
    if (bw > 4) progressBar(frame, e + 2, y, bw, p.indexing.fill, st)
  }
  y += 2
  const sw = Math.min(34, Math.max(10, Math.floor(L.columns * 0.25)))
  const x1 = L.x + L.columns
  // As many whole rows as fit (3 lines each, the last needs 2), the selected one among them.
  const fit = Math.max(1, Math.floor((r.y + r.rows - y + 1) / 3))
  const skip = vm.keyed ? Math.max(0, (vm.cursor ?? 0) - fit + 1) : 0
  p.recent.forEach((row: Json, i: number) => {
    if (i < skip || y + 1 >= r.y + r.rows) return
    const on = !!vm.keyed && i === vm.cursor
    const bg = on ? st.sel : undefined
    if (on) {
      paint(frame, { x: L.x - 1, y, columns: L.columns + 1, rows: 2 }, st.sel)
      text(frame, L.x - 1, y, "▌", st.selBold)
      text(frame, L.x - 1, y + 1, "▌", st.selBold)
    }
    const when = row.day ? `${String(row.day).replace(/^\d+月/, "")} ${row.clock}` : row.clock
    put(frame, L.x, y, when, 15, on ? st.sel : st.muted)
    const tw = L.columns - 16 - sw - 30
    const tx = L.x + 16
    const end = put2(frame, tx, y, row.title, on ? st.selBold : st.base, tw - 1)
    if (row.corrected && end + 2 < tx + tw - 6) put(frame, end + 2, y, "你纠正", 6, st.bad)
    const meta = row.live ? `${row.meta}` : row.meta
    const me = put2(frame, tx, y + 1, meta, on ? st.sel : st.muted, tw - 1)
    if (row.live) put(frame, me, y + 1, " · 正在写入", tx + tw - me - 1, st.accent)
    const len = Math.max(3, Math.round(Math.min(1, (row.track?.ms ?? 0) / (90 * 60_000)) * sw))
    const e = cells(frame, y, tx + tw, row.track ?? {}, len, !!row.live, st)
    if (row.long) put(frame, e + 1, y, "›", 1, st.muted)
    if (row.fails) put(frame, x1 - 28, y, `✗${row.fails}`, 5, st.bad)
    const d = row.active ?? ""
    put(frame, x1 - 11 - widthOf(d), y, d, widthOf(d), on ? st.sel : st.muted)
    const m = String(row.money ?? "").replace(/ ([MK]) token$/, "$1 tok")
    put(frame, x1 - widthOf(m), y, m, widthOf(m), on ? st.sel : row.has_cost ? st.base : st.muted)
    void bg
    y += 3
  })
  if (!p.recent.length && p.nosessions) {
    const say = `${p.nosessions.text}（按 ${p.nosessions.settings} 进设置，再按 ${p.nosessions.add} 添加）`
    put(frame, L.x, y++, say, L.columns, st.muted)
  } else if (!p.recent.length) put(frame, L.x, y++, "还没有会话", L.columns, st.muted)
  // Still being built: a placeholder row says more are coming.
  if (p.indexing && y + 1 < r.y + r.rows) {
    for (const [dx, w] of [[0, 5], [16, 24], [42, 16], [60, 6]]) if (L.x + dx + w < x1) text(frame, L.x + dx, y, " ".repeat(w), st.fill.track)
    y += 2
  }
  const wk = p.week
  if (W === r.columns) {
    // No room for 这一周 beside: one line under the list.
    if (y < r.y + r.rows) put(frame, L.x, r.y + r.rows - 1, `这一周  ${wk.text}`, L.columns, st.muted)
    return
  }
  // 这一周, on the right.
  const X = L.x + W + 3
  const SW = r.x + r.columns - X
  for (let yy = r.y; yy < r.y + r.rows; yy++) text(frame, L.x + W + 1, yy, "│", st.kind.track)
  y = r.y
  c = put2(frame, X, y, "这一周", st.bold)
  put(frame, c + 2, y, `最近 7 天 · ${wk.range}`, SW - (c + 2 - X), st.muted)
  const stats = `${keys.stats ?? "t"} 统计`
  put(frame, X + SW - widthOf(stats), y, stats, widthOf(stats), st.muted)
  y += 2
  const colW = Math.floor(SW / 3)
  ;[
    [String(wk.sessions), "个会话"],
    [wk.work, "在干活"],
    [wk.cost, "花费"],
  ].forEach(([v, label], i) => {
    const e = put2(frame, X + i * colW, y, v, st.bold, colW - 1)
    // The index is still being built: the numbers will grow.
    if (p.indexing && e + 7 < X + (i + 1) * colW) put(frame, e + 1, y, p.indexing.still, 6, st.muted)
    put(frame, X + i * colW, y + 1, label, colW - 1, st.muted)
  })
  if (wk.without_cost) put(frame, X + 2 * colW, y + 2, `${wk.without_cost} 个没记花费`, colW, st.muted)
  y += 4
  put(frame, X, y, "每天干了多久", SW, st.muted)
  const h = 8
  const bw = Math.max(2, Math.min(5, Math.floor((SW - 6 * 4) / 7)))
  dayBars(frame, y + h + 1, X, wk.days ?? [], h, bw, 4, st)
  y += h + 4
  put(frame, X, y, "时间花在哪", SW, st.muted)
  y++
  const split: Json[] = wk.split ?? []
  const tot = Math.max(1, split.reduce((a, s) => a + (s.ms as number), 0))
  let bx = X
  split.forEach((s: Json, i: number) => {
    const n = i === split.length - 1 ? X + SW - bx : Math.round(((s.ms as number) / tot) * SW)
    const style = s.kind === "away" ? st.fill.track : st.fill[s.kind]
    if (n > 0) text(frame, bx, y, " ".repeat(n), style)
    bx += n
  })
  y += 2
  for (const s of split) {
    const style = s.kind === "away" ? st.kind.track : st.kind[s.kind]
    const e2 = put2(frame, X, y, "▆", style)
    put(frame, e2, y, s.name, SW - 12, st.base)
    put(frame, X + SW - widthOf(s.text), y, s.text, widthOf(s.text), st.muted)
    y++
  }
  y++
  if (y < r.y + r.rows) {
    put(frame, X, y, "数据集", SW, st.muted)
    const hub = `${keys.hub ?? "o"} 打开 HuggingFace`
    put(frame, X + SW - widthOf(hub), y, hub, widthOf(hub), st.muted)
    y += 2
  }
  for (const d of p.datasets ?? []) {
    if (y >= r.y + r.rows) break
    const pct = d.passed == null ? null : Math.round(d.passed * 100)
    const what = pct == null ? `${d.tasks} 题 · 没有评测` : `${d.tasks} 题 · ${pct}%`
    const barW = Math.max(6, Math.min(24, SW - 40))
    put(frame, X, y, d.name, SW - barW - widthOf(what) - 4, st.base)
    const bx2 = X + SW - widthOf(what) - barW - 3
    const on = pct == null ? 0 : Math.round((pct / 100) * barW)
    if (on) text(frame, bx2, y, " ".repeat(on), st.fill.ink)
    if (barW > on) text(frame, bx2 + on, y, " ".repeat(barW - on), st.fill.track)
    put(frame, X + SW - widthOf(what), y, what, widthOf(what), st.muted)
    y += 2
  }
}

/** Text at x, clipped to `width` (default its own); returns the column after it. */
function put2(frame: Frame, x: number, y: number, s: string, style?: any, width?: number): number {
  const w = Math.min(widthOf(s ?? ""), width ?? Infinity)
  put(frame, x, y, s, w, style)
  return x + w
}

/** 会话's preview column at a terminal width: none in a narrow terminal. */
export function sessionsPreview(columns: number): number {
  return columns >= 150 ? Math.round(columns * 0.38) : 0
}

/** One line of 会话's list, by the day it falls in: a day's header, a session, or the blank
 *  between days. */
type ListLine = { head?: Json; row?: number }

function sessions(frame: Frame, r: Rect, vm: Json, st: Styles, ui: Ui) {
  const p = vm.page
  const keys = p.keys ?? {}
  const PW = sessionsPreview(r.columns + 4)
  const L: Rect = { x: r.x, y: r.y, columns: PW ? r.columns - PW - 4 : r.columns, rows: r.rows }
  let y = r.y
  // The search box: what you typed, else what it looks through.
  text(frame, L.x, y, "▏", st.bold)
  if (p.query) put(frame, L.x + 2, y, p.query, L.columns - 2, st.bold)
  else put(frame, L.x + 2, y, L.columns >= 60 ? "搜索全部会话：提问、回复、命令、文件名、输出" : "搜索全部会话", L.columns - 2, st.muted)
  y += 2
  const f = p.filters
  const menuAt = filterBar(frame, L, y, f, keys, st, p.list ? undefined : p.status)
  y += 2
  if (p.list) sessionList(frame, { x: L.x, y, columns: L.columns, rows: r.y + r.rows - y - 1 }, vm, p.list, st, ui)
  else found(frame, { x: L.x, y, columns: L.columns, rows: r.y + r.rows - y }, vm, p, st, ui)
  if (PW) {
    for (let yy = r.y; yy < r.y + r.rows; yy++) text(frame, L.x + L.columns + 1, yy, "│", st.kind.track)
    const pr: Rect = { x: L.x + L.columns + 3, y: r.y, columns: PW, rows: r.rows - 1 }
    if (p.hit) hitPane(frame, pr, p, keys, st, ui)
    else preview(frame, pr, p, keys, st, ui)
  }
  // The open menu, over the list.
  if (menuAt != null && f.menu != null) filterMenu(frame, menuAt, y - 1, f.menus[f.at], f.menu, st)
}

/** The four filters as chips, Tab 到筛选, and the count; returns where the focused chip starts. */
function filterBar(frame: Frame, L: Rect, y: number, f: Json, keys: Json, st: Styles, status?: string): number | null {
  if (!f) return null
  let x = L.x
  let at: number | null = null
  const focus = st.pal ? frame.styles.style({ fg: st.pal.bg, bg: st.pal.ink, bold: true }) : frame.styles.style({ inverse: true, bold: true })
  ;(f.menus as Json[]).forEach((m, i) => {
    const on = f.at === i
    if (on) at = x
    const name = ` ${m.name} `
    const value = `${m.value} ▾ `
    put(frame, x, y, name, widthOf(name), on ? focus : (st.panelMuted ?? st.muted))
    put(frame, x + widthOf(name), y, value, widthOf(value), on ? focus : (st.panelBold ?? st.bold))
    x += widthOf(name) + widthOf(value) + 2
  })
  if (f.at == null) {
    const k = `${keys.filters ?? "Tab"} 到筛选`
    x = put2(frame, x + 1, y, k, st.muted)
  }
  const clear = `${keys.clear_filters ?? "Ctrl+R"} 清掉`
  const count = status ? status : f.dropped ? `${f.count} 个会话 · 筛掉了 ${f.dropped} 个 · ${clear}` : `${f.count} 个会话`
  const cw = widthOf(count)
  if (x + 2 + cw <= L.x + L.columns) put(frame, L.x + L.columns - cw, y, count, cw, st.muted)
  else if (f.dropped) put(frame, L.x + L.columns - widthOf(`${f.count} 个会话`), y, `${f.count} 个会话`, L.columns, st.muted)
  return at
}

/** A filter's menu under its chip: ticks for the ones that take several, a dot for the one set. */
function filterMenu(frame: Frame, x: number, y: number, m: Json, cursor: number, st: Styles) {
  const items: Json[] = m.items ?? []
  const w = Math.max(24, ...items.map((it) => widthOf(it.label) + 12))
  box(frame, { x, y, columns: w, rows: items.length + 2 }, st)
  items.forEach((it, i) => {
    const on = i === cursor
    const style = on ? st.selBold : undefined
    if (on) put(frame, x + 1, y + 1 + i, " ".repeat(w - 2), w - 2, st.sel)
    const mark = m.multi ? (it.on ? "[✓]" : "[ ]") : it.on ? " ✓ " : "   "
    put(frame, x + 2, y + 1 + i, mark, 3, on ? st.selBold : it.on ? st.bold : st.muted)
    put(frame, x + 6, y + 1 + i, it.label, w - 14, style)
    if (it.count != null) right(frame, x + 2, y + 1 + i, String(it.count), w - 4, on ? st.sel : st.muted)
  })
}

/** Every session the filters keep, by day, one line each: when, what you asked (你纠正 in red),
 *  where, its small strip, ✗ checks that failed, how long it worked, what it cost. */
function sessionList(frame: Frame, R: Rect, vm: Json, list: Json, st: Styles, ui: Ui) {
  const from: number = list.from ?? 0
  const rows: Json[] = list.rows ?? []
  const to = from + rows.length
  if (!list.total) {
    const none = vm.page?.nosessions
    const say = none ? `${none.text}（按 ${none.settings} 进设置，再按 ${none.add} 添加）` : "没有会话"
    put(frame, R.x, R.y + 1, say, R.columns, st.muted)
    return
  }
  // The lines of the rows sent, with their days' headers.
  const lines: ListLine[] = []
  const lineOf = new Map<number, number>()
  for (const g of list.groups as Json[]) {
    const a = Math.max(from, g.start)
    const b = Math.min(to, g.start + g.len)
    if (a >= b) continue
    if (lines.length) lines.push({})
    if (a === g.start) lines.push({ head: g })
    for (let i = a; i < b; i++) {
      lineOf.set(i, lines.length)
      lines.push({ row: i })
    }
  }
  // Scrolled so the selected one shows, by the row at the top (its day's header with it).
  const cursor: number = Math.min(Math.max(0, vm.cursor ?? 0), list.total - 1)
  const startOf = (i: number) => {
    const l = lineOf.get(i) ?? 0
    return l > 0 && lines[l - 1].head ? l - 1 : l
  }
  let top = Math.max(from, Math.min(ui.listTop ?? 0, to - 1))
  if (cursor < top) top = cursor
  while (top < cursor && (lineOf.get(cursor) ?? 0) - startOf(top) >= R.rows) top++
  ui.listTop = top
  const fixed = 16
  const tail = 30
  const mid = Math.max(20, R.columns - fixed - tail)
  const titleW = Math.floor(mid * 0.4)
  const metaW = Math.floor(mid * 0.3)
  const sw = Math.max(6, mid - titleW - metaW - 3)
  const x1 = R.x + R.columns
  let y = R.y
  for (let l = startOf(top); l < lines.length && y < R.y + R.rows; l++, y++) {
    const ln = lines[l]
    if (ln.head) {
      const c = put2(frame, R.x, y, ln.head.label, st.bold)
      put(frame, c + 2, y, ln.head.text, x1 - c - 2, st.muted)
      continue
    }
    if (ln.row == null) continue
    const row = rows[ln.row - from]
    const on = ln.row === cursor
    if (on) {
      paint(frame, { x: R.x - 1, y, columns: R.columns + 1, rows: 1 }, st.sel)
      text(frame, R.x - 1, y, "▌", st.selBold)
    }
    put(frame, R.x, y, row.clock, 6, on ? st.sel : st.muted)
    const tx = R.x + fixed
    const end = put2(frame, tx, y, row.title, on ? st.selBold : st.base, titleW - (row.corrected ? 7 : 0))
    if (row.corrected) put(frame, end + 1, y, "你纠正", 6, on ? st.sel : st.bad)
    const mx = tx + titleW + 1
    const meta = String(row.meta ?? "").replace(/ · \d+ 个回合$/, "")
    put(frame, mx, y, meta, metaW, on ? st.sel : st.muted)
    const len = Math.max(3, Math.round(Math.min(1, (row.track?.ms ?? 0) / (90 * 60_000)) * (sw - 2)))
    const e = cells(frame, y, mx + metaW + 2, row.track ?? {}, len, !!row.live, st)
    if (row.long) put(frame, e, y, "›", 1, st.muted)
    if (row.fails) put(frame, x1 - 27, y, `✗${row.fails}`, 4, st.bad)
    const d = row.active ?? ""
    put(frame, x1 - 11 - widthOf(d), y, d, widthOf(d), on ? st.sel : st.muted)
    const m = String(row.money ?? "").replace(/ ([MK]) token$/, "$1 tok")
    put(frame, x1 - widthOf(m), y, m, widthOf(m), on ? st.sel : row.has_cost ? st.base : st.muted)
  }
}

/** The query's words in reverse wherever they are in `s` (any case), from column `x`. */
function marked(frame: Frame, x: number, y: number, s: string, query: string, width: number, style: any, st: Styles): number {
  const end = put2(frame, x, y, s, style, width)
  const q = query.trim().toLowerCase()
  if (!q) return end
  const mark = st.pal ? frame.styles.style({ fg: st.pal.bg, bg: st.pal.ink }) : frame.styles.style({ inverse: true })
  const lower = s.toLowerCase()
  // Only where lowering kept every character's length: the columns still line up.
  if (lower.length !== s.length) return end
  for (let i = lower.indexOf(q); i >= 0; i = lower.indexOf(q, i + q.length)) {
    const cx = x + widthOf(s.slice(0, i))
    const w = Math.min(widthOf(s.slice(i, i + q.length)), x + width - cx)
    if (w > 0) put(frame, cx, y, s.slice(i, i + q.length), w, mark)
  }
  return end
}

/** One line of a search's results: a session's two lines, a hit, how many more, or a blank. */
type FoundLine = { s: number; kind: "row" | "meta" | "hit" | "more" | "blank"; hit?: number; j?: number }

/** What a search found (design/v4 b2-search), most relevant first: each session as in the list,
 *  its hits ticked under its small strip, then the hits it lists — what it is, the words in
 *  place, how it went, where — and how many more it has. */
function found(frame: Frame, R: Rect, vm: Json, p: Json, st: Styles, ui: Ui) {
  const list: Json[] = p.found ?? []
  if (!list.length) {
    const n = p.nohit
    if (!n) {
      put(frame, R.x, R.y + 1, p.status ?? `没有找到“${p.query}”`, R.columns, st.muted)
      return
    }
    // 搜不到 (b3-states): in the middle, what to try instead.
    const mid = (s: string, y: number, style: any) => put(frame, R.x + Math.max(0, Math.floor((R.columns - widthOf(s)) / 2)), y, s, R.columns, style)
    let y = R.y + Math.max(2, Math.floor(R.rows / 4))
    mid(n.title, y, st.bold)
    y += 2
    if (n.sub) mid(n.sub, y++, st.muted)
    const tries = n.clear ? `在全部会话里找 ${p.keys?.clear_filters ?? "Ctrl+R"}     或者少打几个字再找` : "少打几个字再找"
    mid(tries, y + 1, st.muted)
    return
  }
  const lines: FoundLine[] = []
  let k = 0
  let at = 0
  list.forEach((s, i) => {
    if (i) lines.push({ s: i, kind: "blank" })
    lines.push({ s: i, kind: "row" }, { s: i, kind: "meta" })
    ;(s.hits as Json[]).forEach((_, j) => {
      if (k === vm.cursor) at = lines.length
      lines.push({ s: i, kind: "hit", hit: k++, j })
    })
    if (s.more > 0) lines.push({ s: i, kind: "more" })
  })
  // Scrolled so the selected hit shows, with its session's lines when they fit.
  let top = Math.min(ui.foundTop ?? 0, Math.max(0, lines.length - 1))
  const head = lines.findIndex((l) => l.s === lines[at].s && l.kind === "row")
  if (at < top) top = at - head < R.rows ? head : at
  if (at >= top + R.rows) top = at - head < R.rows ? Math.max(head, at - R.rows + 1) : at - R.rows + 1
  if (at >= top + R.rows) top = at - R.rows + 1
  ui.foundTop = top
  const fixed = 14
  const tail = 30
  const mid = Math.max(20, R.columns - fixed - tail)
  const titleW = Math.floor(mid * 0.58)
  const sw = Math.max(6, mid - titleW - 3)
  const tx = R.x + fixed
  const sx = tx + titleW + 2
  const x1 = R.x + R.columns
  const query: string = p.query ?? ""
  let y = R.y
  for (let l = top; l < lines.length && y < R.y + R.rows; l++, y++) {
    const ln = lines[l]
    const row = list[ln.s]
    if (ln.kind === "row") {
      // Today's: the clock; "昨天 21:00"; a date over its clock.
      const when = row.day ? `${row.day} ${row.clock}` : row.clock
      if (widthOf(when) <= fixed - 2) put(frame, R.x, y, when, fixed - 2, st.muted)
      else put(frame, R.x, y, row.day, fixed - 2, st.muted)
      const end = put2(frame, tx, y, row.title, st.bold, titleW - (row.corrected ? 7 : 0))
      if (row.corrected) put(frame, end + 1, y, "你纠正", 6, st.bad)
      const len = Math.max(3, Math.round(Math.min(1, (row.track?.ms ?? 0) / (90 * 60_000)) * (sw - 2)))
      const e = cells(frame, y, sx, row.track ?? {}, len, !!row.live, st, row.ticks ?? [])
      if (row.long) put(frame, e, y, "›", 1, st.muted)
      if (row.fails) put(frame, x1 - 27, y, `✗${row.fails}`, 4, st.bad)
      const d = row.active ?? ""
      put(frame, x1 - 11 - widthOf(d), y, d, widthOf(d), st.muted)
      const m = String(row.money ?? "").replace(/ ([MK]) token$/, "$1 tok")
      put(frame, x1 - widthOf(m), y, m, widthOf(m), row.has_cost ? st.base : st.muted)
    } else if (ln.kind === "meta") {
      if (row.day && widthOf(`${row.day} ${row.clock}`) > fixed - 2) put(frame, R.x, y, row.clock, fixed - 2, st.muted)
      put(frame, tx, y, row.meta ?? "", titleW, st.muted)
    } else if (ln.kind === "hit") {
      const h: Json = row.hits[ln.j ?? 0]
      const on = ln.hit === vm.cursor
      const hx = R.x + 6
      if (on) {
        paint(frame, { x: hx - 1, y, columns: x1 - hx + 1, rows: 1 }, st.sel)
        text(frame, hx - 1, y, "▌", st.selBold)
      }
      put(frame, hx + 1, y, h.tag ?? "", 6, on ? st.sel : st.muted)
      const lw = widthOf(h.label ?? "")
      const room = x1 - 2 - lw - 2 - tx
      const out: string = h.outcome ?? ""
      const ow = out ? widthOf(out) + 2 : 0
      const ex = marked(frame, tx, y, h.excerpt ?? "", query, Math.max(8, room - Math.min(ow, 16)), on ? st.sel : st.base, st)
      if (out && ex + 2 < x1 - lw - 3) put(frame, ex + 2, y, out, x1 - lw - 3 - ex - 2, h.failed ? st.bad : on ? st.sel : st.muted)
      put(frame, x1 - 1 - lw, y, h.label ?? "", lw, on ? st.sel : st.muted)
    } else if (ln.kind === "more") {
      put(frame, R.x + 7, y, `还有 ${row.more} 处`, R.columns - 7, st.muted)
    }
  }
}

/** The selected hit, without opening its session: where it is, the session's strip with its
 *  turn standing out and the session's hits ticked, what it was, how it went, and its output
 *  with the lines that say what failed in red. */
function hitPane(frame: Frame, R: Rect, p: Json, keys: Json, st: Styles, ui: Ui) {
  const h = p.hit
  const end = R.y + R.rows
  const open = `${keys.open ?? "Enter"} 在对话里打开这一处`
  const e = put2(frame, R.x, end, open, st.muted)
  put(frame, e + 3, end, "↓ 下一处", R.columns - (e + 3 - R.x), st.muted)
  let y = R.y
  put(frame, R.x, y++, h.head, R.columns, st.muted)
  y++
  const s = ui.strip
  if (s?.cells && s.path === h.path) strip(frame, { x: R.x, y, columns: R.columns, rows: 3 }, s, st)
  y += 4
  const v = h.view
  const tag = v?.tag ?? h.tag ?? ""
  const tw = tag ? widthOf(tag) + 2 : 0
  if (tag) put(frame, R.x, y, tag, tw, st.muted)
  marked(frame, R.x + tw, y++, v?.title ?? h.excerpt ?? "", p.query ?? "", R.columns - tw, st.bold, st)
  if (v?.outcome) put(frame, R.x, y++, v.outcome, R.columns, v.failed ? st.bad : st.muted)
  y++
  const out: string[] = v?.output ?? []
  if (!v) {
    put(frame, R.x, y, "正在读这条会话……", R.columns, st.muted)
    return
  }
  if (!out.length) return
  const bad = new Set<number>(v.bad ?? [])
  const room = Math.max(1, end - 1 - y)
  // The first line that says what failed shows, with what led to it.
  const first = (v.bad ?? [])[0] ?? 0
  const from = first >= room - 2 ? Math.max(0, Math.min(first - Math.floor(room / 2), out.length - room)) : 0
  const shown = out.slice(from, from + room)
  paint(frame, { x: R.x, y, columns: R.columns, rows: shown.length + 2 }, st.panel ?? st.base)
  y++
  shown.forEach((l, i) => {
    put(frame, R.x + 2, y + i, l, R.columns - 4, bad.has(from + i) ? st.panelBad : st.panel)
  })
}

/** The selected session, without opening it: where and when, what you asked, how it went, its
 *  strip, four numbers, what is worth a look, the files, and each turn's small strip. */
function preview(frame: Frame, R: Rect, p: Json, keys: Json, st: Styles, ui: Ui) {
  const o = p.preview
  const end = R.y + R.rows
  const keysLine = `${keys.open ?? "Enter"} 打开   ↑/↓ 换一条`
  put(frame, R.x, end, keysLine, R.columns, st.muted)
  if (!o) {
    if (p.list?.total) put(frame, R.x, R.y, "正在读这条会话……", R.columns, st.muted)
    return
  }
  let y = R.y
  put(frame, R.x, y++, o.meta, R.columns, st.muted)
  put(frame, R.x, y++, o.title, R.columns, st.bold)
  const said = wrap(o.result ?? "", R.columns).slice(0, 2)
  // No line starts with a closing mark: the character before it goes down with it.
  if (said.length === 2 && /^[。，、；：！？）」』”]/.test(said[1])) {
    const head = [...said[0]]
    said[1] = head.pop() + said[1]
    said[0] = head.join("")
  }
  for (const l of said) put(frame, R.x, y++, l, R.columns, st.base)
  y++
  const s = ui.strip
  if (s?.cells && s.path === o.path) {
    strip(frame, { x: R.x, y, columns: R.columns, rows: 3 }, s, st)
    y += 4
  } else y += 4
  // The four numbers.
  const nums: Json[] = o.numbers ?? []
  const colW = Math.floor(R.columns / Math.max(1, nums.length))
  nums.forEach((n, i) => {
    const x = R.x + i * colW
    const e = put2(frame, x, y, n.value, st.bold, colW - 1)
    if (n.light) put(frame, e + 1, y, n.light, colW - (e + 1 - x) - 1, st.muted)
    put(frame, x, y + 1, n.sub, colW - 2, st.muted)
  })
  y += 3
  if (o.moments?.length && y + 2 < end) {
    put(frame, R.x, y++, "值得看的地方", R.columns, st.muted)
    const shown: Json[] = (o.moments as Json[]).slice(0, 4)
    const lw = Math.max(...shown.map((m) => widthOf(m.label))) + 2
    for (const m of shown) {
      if (y >= end - 1) break
      put(frame, R.x, y, m.label, lw, m.minor ? st.muted : st.bad)
      put(frame, R.x + lw, y, m.detail, R.columns - lw - widthOf(m.at) - 2, undefined)
      right(frame, R.x, y++, m.at, R.columns, st.muted)
    }
    y++
  }
  if (o.files?.length && y + 2 < end) {
    put(frame, R.x, y++, "改了哪些文件", R.columns, st.muted)
    const shown: Json[] = (o.files as Json[]).slice(0, 3)
    const most = Math.max(1, ...shown.map((f) => fileLines(f.change).reduce((a, b) => a + b, 0)))
    const barW = Math.max(6, Math.min(16, Math.floor(R.columns * 0.2)))
    for (const f of shown) {
      if (y >= end - 1) break
      const [add, del] = fileLines(f.change)
      const na = Math.round((barW * add) / most)
      const nd = Math.round((barW * del) / most)
      put(frame, R.x, y, f.path, R.columns - barW - 14, undefined)
      const bx = R.x + R.columns - barW - 12
      if (na) text(frame, bx, y, "━".repeat(na), st.kind.ink)
      if (nd) text(frame, bx + na, y, "━".repeat(nd), st.kind.light)
      right(frame, R.x, y++, f.change, R.columns, st.muted)
    }
    if (o.files.length > shown.length && y < end - 1) put(frame, R.x, y++, `还有 ${o.files.length - shown.length} 个`, R.columns, st.muted)
    y++
  }
  if (o.turns?.length && y + 2 < end) {
    put(frame, R.x, y++, "每个回合", R.columns, st.muted)
    const sizeW = 14
    const trackW = Math.max(8, Math.min(20, Math.floor(R.columns * 0.22)))
    const titleW = R.columns - 4 - trackW - sizeW - 2
    for (const t of o.turns as Json[]) {
      if (y >= end - 1) break
      put(frame, R.x, y, String(t.turn), 3, st.muted)
      put(frame, R.x + 3, y, t.title, titleW, undefined)
      const parts: [string, number, number][] = o.tracks?.[String(t.turn)] ?? []
      const tx = R.x + 3 + titleW + 1
      const kinds: string[] = Array(trackW).fill("")
      for (const [k, a, b] of parts) {
        const c0 = Math.min(trackW - 1, Math.floor(a * trackW))
        const c1 = Math.max(c0 + 1, Math.min(trackW, Math.ceil(b * trackW)))
        for (let c = c0; c < c1; c++) if (kinds[c] !== "fail") kinds[c] = k
      }
      kinds.forEach((k, c) => k && text(frame, tx + c, y, k === "subagent" ? "▚" : "▆", st.kind[k] ?? st.kind.track))
      right(frame, R.x, y++, t.size, R.columns, st.muted)
    }
  }
}

/** `n` cells of one kind of task (design/v4 B3): 有对有错 grey, 全对 ink, 全错 red (solid cells
 *  when the palette is known), 未评测 ░, 环境问题 ╱. */
function kindCells(frame: Frame, x: number, y: number, n: number, kind: string, st: Styles) {
  if (n <= 0) return
  const c = st.pal
  if (kind === "unevaluated") return text(frame, x, y, "░".repeat(n), st.muted)
  if (kind === "infra") return text(frame, x, y, "╱".repeat(n), st.muted)
  const color = c && (kind === "mixed" ? c.line2 : kind === "passed" ? c.ink : c.bad)
  if (color) text(frame, x, y, " ".repeat(n), frame.styles.style({ bg: color }))
  else text(frame, x, y, "█".repeat(n), kind === "passed" ? st.base : kind === "failed" ? st.bad : st.kind.track)
}

/** The tasks by kind as one bar `w` cells wide, a cell between kinds. */
function kindBar(frame: Frame, x: number, y: number, w: number, kinds: Json[], st: Styles) {
  const shown = kinds.filter((k) => k.n > 0)
  const total = Math.max(1, shown.reduce((a, k) => a + k.n, 0))
  const room = w - (shown.length - 1)
  let cx = x
  shown.forEach((k, i) => {
    const n = i === shown.length - 1 ? x + w - cx : Math.max(1, Math.round((k.n / total) * room))
    kindCells(frame, cx, y, n, k.kind, st)
    cx += n + 1
  })
}

function swatchCell(frame: Frame, x: number, y: number, kind: string, st: Styles) {
  kindCells(frame, x, y, 1, kind, st)
}

/** 数据集 (design/v4 b3-datasets): the datasets as cards on the left (a bar of their tasks by
 *  kind, the share of samples that passed), the chosen one on the right. */
function datasets(frame: Frame, r: Rect, vm: Json, st: Styles) {
  const p = vm.page
  const keys = p.keys ?? {}
  const LW = Math.min(60, Math.max(40, Math.floor(r.columns * 0.3)))
  let y = r.y
  const x0 = put2(frame, r.x, y, p.title ?? "数据集", st.bold)
  put(frame, x0 + 2, y, p.count ?? "", LW - (x0 + 2 - r.x), st.muted)
  y += 2
  box(frame, { x: r.x, y, columns: LW, rows: 3 }, st)
  put(frame, r.x + 2, y + 1, "打开 HuggingFace 数据集：组织/名字", LW - 8, st.muted)
  right(frame, r.x + LW - 5, y + 1, keys.hub ?? "o", 3, st.bold)
  y += 3
  put(frame, r.x, y, "也可以把文件或目录的路径粘贴进来", LW, st.muted)
  y += 2
  const cards: Json[] = p.datasets ?? []
  if (!cards.length) put(frame, r.x, y, "还没有导入过数据集。", LW, st.muted)
  cards.forEach((c, i) => {
    if (y + 4 > r.y + r.rows) return
    const on = i === vm.cursor
    if (on) {
      paint(frame, { x: r.x, y, columns: LW, rows: 4 }, st.sel)
      for (let k = 0; k < 4; k++) text(frame, r.x, y + k, "▌", st.selBold)
    }
    const cx = r.x + 2
    const cw = LW - 3
    put(frame, cx, y, c.name, cw - 8, on ? st.selBold : st.bold)
    right(frame, cx, y, c.rate, cw, on ? st.selBold : st.bold)
    kindBar(frame, cx, y + 1, Math.min(28, cw - 12), c.kinds ?? [], st)
    right(frame, cx, y + 1, "采样通过", cw, on ? st.sel : st.muted)
    // × is ambiguous-width in terminals: x.
    put(frame, cx, y + 2, String(c.sub).replace(" × ", " x "), cw, on ? st.sel : st.muted)
    put(frame, cx, y + 3, c.about, cw, on ? st.sel : st.muted)
    y += 5
  })
  if (cards.length && y < r.y + r.rows) {
    let lx = r.x + 2
    for (const k of p.legend ?? []) {
      swatchCell(frame, lx, y, k.kind, st)
      lx = put2(frame, lx + 2, y, k.name, st.muted) + 3
    }
  }
  for (let yy = r.y; yy < r.y + r.rows; yy++) text(frame, r.x + LW + 2, yy, "│", st.kind.track)
  const g = p.page
  const RX = r.x + LW + 5
  const RW = r.x + r.columns - RX
  if (!g) {
    if (cards.length) put(frame, RX, r.y, "正在读……", RW, st.muted)
    return
  }
  // The name and where it came from; the tasks by kind; the kinds as tabs into the task table.
  let ry = r.y
  const open = `${keys.open ?? "Enter"} 打开题目表`
  const nx = put2(frame, RX, ry, g.card.name, st.bold)
  put(frame, nx + 2, ry, g.meta, RX + RW - nx - 2 - widthOf(open) - 3, st.muted)
  right(frame, RX, ry, open, RW, st.bold)
  ry += 2
  kindBar(frame, RX, ry, RW, g.card.kinds, st)
  ry += 2
  let tx = put2(frame, RX, ry, `全部 ${g.card.tasks}`, st.bold) + 4
  for (const k of g.card.kinds as Json[]) {
    if (!k.n) continue
    swatchCell(frame, tx, ry, k.kind, st)
    tx = put2(frame, tx + 2, ry, `${k.name} ${k.n}`, st.muted) + 4
  }
  ry += 2
  const half = Math.floor((RW - 4) / 2)
  const R2 = RX + half + 4
  // 走了几步 and 怎么结束的.
  let ly = ry
  put(frame, RX, ly++, "走了几步", half, st.bold)
  if (g.steps) {
    for (const l of wrap(g.steps.note, half)) put(frame, RX, ly++, l, half, st.muted)
    ly++
    const bins: [number, number][] = g.steps.bins
    const most = Math.max(1, ...bins.map(([a, b]) => Math.max(a, b)))
    const up = 5
    const down = 4
    const pitch = Math.max(2, Math.floor(half / Math.max(1, bins.length)))
    const bw = Math.max(1, Math.min(4, Math.floor(pitch / 2)))
    const base = ly + up
    for (let c = RX; c < RX + pitch * bins.length; c++) text(frame, c, base, "─", st.kind.track)
    bins.forEach(([a, b], i) => {
      const bx = RX + i * pitch + Math.floor((pitch - bw) / 2)
      const na = a ? Math.max(1, Math.round((a / most) * up)) : 0
      const nb = b ? Math.max(1, Math.round((b / most) * down)) : 0
      for (let k = 0; k < na; k++) kindCells(frame, bx, base - 1 - k, bw, "passed", st)
      for (let k = 0; k < nb; k++) kindCells(frame, bx, base + 1 + k, bw, "failed", st)
    })
    ly = base + down + 1
    for (const [i, label] of g.steps.ticks as [number, string][]) put(frame, RX + i * pitch, ly, label, pitch * 3, st.muted)
    right(frame, RX, ly, "步数", pitch * bins.length, st.muted)
    ly++
  } else put(frame, RX, ly++, "这份数据的采样没有分步", half, st.muted)
  let ey = ry
  put(frame, R2, ey++, "怎么结束的", half, st.bold)
  ey++
  const ends: Json[] = g.endings ?? []
  if (!ends.length) put(frame, R2, ey++, "这份数据没有记结束方式", half, st.muted)
  const emost = Math.max(1, ...ends.map((e) => e.n))
  const ebar = Math.max(6, half - 22)
  for (const e of ends) {
    put(frame, R2, ey, e.name, 10, undefined)
    const n = Math.max(1, Math.round((e.n / emost) * ebar))
    if (e.infra) text(frame, R2 + 11, ey, "╱".repeat(n), st.muted)
    else text(frame, R2 + 11, ey, "▆".repeat(n), st.muted)
    put(frame, R2 + 12 + n, ey, String(e.n), 8, st.muted)
    ey++
  }
  // 认出来的格式 and 判定列.
  ry = Math.max(ly, ey) + 1
  let fy = ry
  const fx = put2(frame, RX, fy, "认出来的格式", st.bold)
  put(frame, fx + 2, fy, g.format_by, half - (fx + 2 - RX) - 10, st.muted)
  right(frame, RX, fy++, `${keys.mapping ?? "m"} 改映射`, half, st.muted)
  for (const f of g.format ?? []) {
    put(frame, RX, fy, f.what, 8, undefined)
    const cx2 = put2(frame, RX + 9, fy, f.column, st.bold, half - 9)
    put(frame, cx2 + 2, fy, f.note, RX + half - cx2 - 2, st.muted)
    fy++
  }
  let jy = ry
  put(frame, R2, jy, "判定列", half, st.bold)
  right(frame, R2, jy++, `${keys.judges ?? "p"} 加一列`, half, st.muted)
  const js: Json[] = g.judges ?? []
  if (!js.length) put(frame, R2, jy++, "还没有判定列问过这个数据集", half, st.muted)
  for (const j of js) {
    const run = j.run ?? ""
    const jx = put2(frame, R2, jy, j.name, undefined, half - widthOf(run) - 2)
    put(frame, jx + 2, jy, j.trial, R2 + half - jx - 2 - widthOf(run) - 2, j.failed ? st.bad : st.muted)
    right(frame, R2, jy, run, half, undefined)
    jy++
  }
  // 按仓库: a column per repository, passed (ink) over failed (red), the best first.
  ry = Math.max(fy, jy) + 1
  const repos: Json[] = g.repos ?? []
  if (!repos.length || ry + 6 > r.y + r.rows) return
  const rx = put2(frame, RX, ry, "按仓库", st.bold)
  put(frame, rx + 2, ry++, "题目名 __ 前面那段；黑色是通过的采样，红色是没通过的，按通过率排", RW - (rx + 2 - RX), st.muted)
  ry++
  const h = Math.max(3, Math.min(6, r.y + r.rows - ry - 2))
  const pitch = Math.max(8, Math.floor(RW / repos.length))
  const shown = repos.slice(0, Math.floor(RW / pitch))
  const rmost = Math.max(1, ...shown.map((x) => x.passed + x.failed))
  const base = ry + h + 1
  shown.forEach((x, i) => {
    const all = x.passed + x.failed
    const cells = Math.max(1, Math.round((all / rmost) * h))
    const pass = x.passed ? Math.max(1, Math.round((x.passed / all) * cells)) : 0
    const bx = RX + i * pitch + Math.floor((pitch - 2) / 2)
    for (let k = 0; k < cells; k++) kindCells(frame, bx, base - 1 - k, 2, k >= cells - pass ? "passed" : "failed", st)
    const pct = String(x.rate)
    put(frame, RX + i * pitch + Math.floor((pitch - widthOf(pct)) / 2), base - 1 - cells, pct, pitch, undefined)
    const name = truncate(x.name, pitch - 1)
    put(frame, RX + i * pitch + Math.max(0, Math.floor((pitch - widthOf(name)) / 2)), base, name, pitch - 1, st.muted)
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

/** A sample as a bar `n` cells long (design/v4 B3): passed ink, failed red, not evaluated
 *  dotted, the environment's problem hatched. */
function sampleCells(frame: Frame, x: number, y: number, n: number, kind: string, st: Styles) {
  if (n <= 0) return
  if (kind === "none") return text(frame, x, y, "·".repeat(n), st.muted)
  if (kind === "infra") return text(frame, x, y, "╱".repeat(n), st.muted)
  text(frame, x, y, "▆".repeat(n), kind === "pass" ? st.base : st.bad)
}

/** 题目表 (design/v4 b3-tasks, tui-tasks): the dataset's figures in two lines, the tasks by kind
 *  as a bar over the tabs, a task in two lines (its samples side by side, each as long as its
 *  steps); the chosen task on the right, its samples one step a cell. */
function tasks(frame: Frame, r: Rect, vm: Json, st: Styles) {
  const p = vm.page
  if (!p) return
  const keys = p.keys ?? {}
  const RWID = Math.min(80, Math.max(48, Math.floor(r.columns * 0.36)))
  const LW = r.columns - RWID - 3
  const L: Rect = { x: r.x, y: r.y, columns: LW, rows: r.rows }
  let y = r.y
  // 数据集 › swe-mini  its format · when it came.
  let x = put2(frame, L.x, y, "数据集 › ", st.muted)
  x = put2(frame, x, y, p.dataset, st.bold)
  put(frame, x + 2, y++, p.meta, L.x + LW - x - 2, st.muted)
  const f: Json[] = p.figures ?? []
  x = put2(frame, L.x, y, `${f[0]?.big ?? ""} ${f[0]?.label ?? ""}`, st.bold)
  const more = [f[0]?.sub, `${f[1]?.big} ${f[1]?.label}`, f[1]?.sub, f[2]?.big === "—" ? f[2]?.sub : `平均 ${f[2]?.big}（${f[2]?.sub}）`, String(f[3]?.big ?? "").startsWith("0") ? `还没有${f[3]?.label}` : `${f[3]?.label} ${f[3]?.big}`]
  put(frame, x + 2, y++, more.filter(Boolean).join(" · "), L.x + LW - x - 2, st.muted)
  y++
  kindBar(frame, L.x, y++, LW, p.kinds ?? [], st)
  let tx = L.x
  for (const t of p.tabs ?? []) {
    const label = ` ${t.name} ${t.n} `
    if (t.on) put(frame, tx, y, label, widthOf(label), st.selBold)
    else {
      if (t.kind !== "all") swatchCell(frame, tx, y, t.kind, st)
      put(frame, tx + 1, y, `${t.name} ${t.n}`, widthOf(label), st.muted)
    }
    tx += widthOf(label) + 2
  }
  put(frame, tx + 1, y++, `${keys.tab ?? "Tab"} 换一类`, L.x + LW - tx - 1, st.muted)
  y++
  // Columns: 题目 | the samples | 通过 (and, under it, how they ended) | 平均 | a judge column.
  const judge = (p.judges ?? [])[0]
  const per = Math.max(1, p.per_task ?? 1)
  const JW = judge ? Math.max(widthOf(judge) + 2, per * 2 + 1) : 0
  const AW = 8
  const PW = 12
  const TW = Math.max(24, Math.floor(LW * 0.34))
  const SW = Math.max(per * 3, LW - TW - PW - AW - JW - 2)
  const sx = L.x + TW
  const px0 = sx + SW + 1
  const ax = px0 + PW
  const jx = ax + AW
  put(frame, L.x, y, "题目", TW, st.muted)
  put(frame, sx, y, p.stepped ? `${per} 条采样 · 每条的长度是步数` : `${per} 条采样`, SW, st.muted)
  put(frame, px0, y, p.passed_head, PW, st.muted)
  put(frame, ax, y, "平均", AW, st.muted)
  if (judge) put(frame, jx, y, judge, JW, st.muted)
  y++
  for (let c = L.x; c < L.x + LW; c++) text(frame, c, y, "─", st.kind.track)
  y++
  const rows: Json[] = p.rows ?? []
  if (!rows.length) {
    // In the middle: which tab is empty, why, and where to go (design/v4 b3-states).
    const mid = (s: string, at: number, style?: any) => {
      const w = Math.min(widthOf(s), LW)
      put(frame, L.x + Math.max(0, Math.floor((LW - w) / 2)), at, s, w, style)
    }
    mid(p.empty, y + 3, st.bold)
    if (p.empty_why) mid(p.empty_why, y + 4, st.muted)
    mid(`${keys.tab ?? "Tab"} 换一类`, y + (p.empty_why ? 6 : 5), st.muted)
  }
  const room = Math.max(1, Math.floor((r.y + r.rows - y) / 3))
  const top = Math.max(0, Math.min(vm.cursor - room + 2, rows.length - room))
  const longest = Math.max(0, ...rows.flatMap((t) => (t.bars as Json[]).map((b) => b.steps)))
  const sub = Math.max(2, Math.floor(SW / per))
  rows.slice(top, top + room).forEach((t, k) => {
    const i = top + k
    const on = i === vm.cursor
    if (on) {
      paint(frame, { x: L.x, y, columns: LW, rows: 2 }, st.sel)
      text(frame, L.x, y, "▌", st.selBold)
      text(frame, L.x, y + 1, "▌", st.selBold)
    }
    put(frame, L.x + 1, y, t.task, TW - 2, on ? st.selBold : st.bold)
    put(frame, L.x + 1, y + 1, t.title, TW - 2, on ? st.sel : st.muted)
    ;(t.bars as Json[]).forEach((b, n) => {
      const len = longest ? Math.max(1, Math.round((b.steps / longest) * (sub - 2))) : 1
      sampleCells(frame, sx + n * sub, y, len, b.kind, st)
    })
    const ex = put2(frame, px0, y, t.passed, on ? st.sel : t.passed === "没评测" ? st.muted : undefined)
    if (t.failed) put(frame, ex + 1, y, `✗${t.failed}`, PW, st.bad)
    put(frame, ax, y, t.steps, AW, on ? st.sel : undefined)
    if (judge) {
      const a = ((t.judged ?? [])[0] ?? []).map((v: boolean | null) => (v === true ? "是" : v === false ? "否" : "·")).join(" ")
      put(frame, jx, y, a, JW, on ? st.sel : undefined)
    }
    put(frame, px0, y + 1, t.ending, L.x + LW - px0, on ? st.sel : st.muted)
    y += 3
  })
  for (let yy = r.y; yy < r.y + r.rows; yy++) text(frame, r.x + LW + 1, yy, "│", st.kind.track)
  taskPreview(frame, { x: r.x + LW + 3, y: r.y, columns: RWID, rows: r.rows }, p.preview, keys, st)
}

/** The chosen task: its text, its samples one step a cell (the shared first steps faint, a line
 *  where they part), what each did there. */
function taskPreview(frame: Frame, R: Rect, v: Json, keys: Json, st: Styles) {
  if (!v) return
  let y = R.y
  put(frame, R.x, y++, v.head, R.columns, st.muted)
  put(frame, R.x, y++, v.task, R.columns, st.bold)
  y++
  for (const l of wrap(v.prompt ?? "", R.columns).slice(0, 4)) put(frame, R.x, y++, l, R.columns, undefined)
  y++
  if (v.split) put(frame, R.x, y++, v.split, R.columns, st.bold)
  y++
  const samples: Json[] = v.samples ?? []
  const gap = samples.length <= 4 ? 2 : 1
  const rewards = samples.some((s) => s.reward)
  const cx = R.x + 16 + (rewards ? 6 : 0)
  const first = y
  for (const s of samples) {
    const lx = put2(frame, R.x, y, s.label, undefined)
    put(frame, lx + 1, y, s.passed === false ? `✗${s.result}` : s.result, cx - lx - 2, s.passed === false ? st.bad : undefined)
    if (rewards) put(frame, R.x + 16, y, s.reward, 6, st.muted)
    const cells = String(s.cells)
    const fit = R.x + R.columns - cx - 1
    for (let i = 0; i < Math.min(cells.length, fit); i++) {
      const shared = i < v.same
      text(frame, cx + i + (i >= v.same && v.same > 0 ? 1 : 0), y, cellGlyph(cells[i]), cellStyle(cells[i], shared, st))
    }
    y += gap
  }
  if (v.same > 0 && (v.at ?? []).length) for (let yy = first; yy < y - gap + 1; yy++) text(frame, cx + v.same, yy, "│", st.bold)
  y += 2 - gap
  if (samples.some((s) => String(s.cells).length)) {
    let lx = R.x
    const guess = samples.some((s) => String(s.cells).includes("~"))
    const items = [["▆", st.kind.tool, "一步"], ["▆", st.kind.fail, "报错"], ...(guess ? [["▚", st.kind.guess, "按输出认出来的报错"]] : []), ["▆", st.kind.tool2, "几条都一样"]]
    for (const [glyph, style, what] of items as [string, any, string][]) {
      text(frame, lx, y, glyph, style)
      lx = put2(frame, lx + 1, y, what, st.muted) + 3
    }
    y += 2
  }
  if ((v.at ?? []).length) {
    put(frame, R.x, y++, v.at_title, R.columns, st.bold)
    for (const [label, what] of v.at as [string, string][]) {
      if (y >= R.y + R.rows - 2) break
      const lx = put2(frame, R.x, y, label, st.muted)
      put(frame, lx + 2, y++, what, R.x + R.columns - lx - 2, undefined)
    }
    y++
  }
  if (y < R.y + R.rows) put(frame, R.x, y, `${keys.open ?? "Enter"} ${v.open}`, R.columns, st.bold)
}

/** A step's cell (`group::cell`): ▆, or ▚ for a failure read off the output (12-24 1C). */
function cellGlyph(c: string): string {
  return c === "~" ? "▚" : "▆"
}

/** A step's cell colour: a tool call teal, a failure red, the ones all share fainter. */
function cellStyle(c: string, shared: boolean, st: Styles): any {
  if (c === "x") return shared ? st.faint.fail : st.kind.fail
  if (c === "~") return shared ? st.faint.guess : st.kind.guess
  return shared ? st.kind.tool2 : st.kind.tool
}

/** A sample's steps one a cell (design/v4 B3, tui-group): `w` columns a step ("▆ " at 2), the
 *  ones all share darker, a failed one red (▚ when read off the output). */
function stepCells(frame: Frame, x: number, y: number, cells: string, same: number, w: number, st: Styles, room = 9999) {
  const n = Math.min(cells.length, Math.floor(room / w))
  for (let i = 0; i < n; i++) {
    const shared = i < same
    text(frame, x + i * w, y, cellGlyph(cells[i]), cellStyle(cells[i], shared, st))
  }
}

/** "√通过", "✗没通过", "未评测" in its colour. */
function verdictText(frame: Frame, x: number, y: number, s: Json, width: number, st: Styles, on = false): number {
  const t = s.passed === true ? `√${s.result}` : s.passed === false ? `✗${s.result}` : s.result
  put(frame, x, y, t, width, s.passed === false ? st.bad : s.passed === true ? (on ? st.sel : undefined) : st.muted)
  return x + Math.min(width, widthOf(t))
}

/** 一道题的采样 (design/v4 b3-group, tui-group): the task; its samples one step a cell, the
 *  steps, how each ended, the judge's answer (or the reward); what each did after they part;
 *  the chosen sample's every step on the right. */
function group(frame: Frame, r: Rect, vm: Json, st: Styles) {
  const g = vm.page
  if (!g) return
  const k = g.keys ?? {}
  const samples: Json[] = g.samples ?? []
  const RW = Math.min(76, Math.max(46, Math.floor(r.columns * 0.36)))
  const LW = r.columns - RW - 3
  const L: Rect = { x: r.x, y: r.y, columns: LW, rows: r.rows }
  let y = r.y
  let x = put2(frame, L.x, y, `‹ ${g.back}`, st.muted)
  x = put2(frame, x + 4, y, g.place, st.muted)
  put(frame, x + 4, y++, `${k.prev ?? "←"}/${k.next ?? "→"} 上一题/下一题`, L.x + LW - x - 4, st.muted)
  put(frame, L.x, y++, g.title, LW, st.bold)
  y++
  for (const l of wrap(g.prompt ?? "", LW).slice(0, 3)) put(frame, L.x, y++, l, LW, undefined)
  y++
  x = put2(frame, L.x, y, g.count, st.bold)
  put(frame, x + 4, y++, g.split, L.x + LW - x - 4, st.muted)
  y++
  // The cells, a sample a row: label and verdict, cells, steps, ending, the judge or the reward.
  const rewarded = !!g.reward_head
  const parts: string[] = g.parts ?? []
  const LBW = 16
  const SW = 8
  const EW = 12
  const JW = g.judge ? widthOf(g.judge) + 4 : 0
  const RWD = rewarded ? 7 + parts.length * 6 : 0
  const room = Math.max(10, LW - LBW - SW - EW - JW - RWD - 2)
  const w = g.longest * 2 <= room ? 2 : 1
  const sx = L.x + LBW
  const ix = sx + room + 1
  for (const t of g.ticks ?? []) put(frame, sx + (t - 1) * w, y, String(t), 3, st.muted)
  if (rewarded) {
    put(frame, ix + SW + EW, y, "奖励", 6, st.muted)
    parts.forEach((p, i) => put(frame, ix + SW + EW + 7 + i * 6, y, p, 5, st.muted))
  }
  y++
  const gap = samples.length <= 4 ? 2 : 1
  const first = y
  samples.forEach((s, i) => {
    const on = i === vm.cursor
    if (on) {
      paint(frame, { x: L.x, y, columns: LW, rows: 1 }, st.sel)
      text(frame, L.x, y, "▌", st.selBold)
    }
    const lx = put2(frame, L.x + 1, y, s.label, on ? st.selBold : st.bold)
    verdictText(frame, lx + 1, y, s, LBW - (lx - L.x) - 2, st, on)
    stepCells(frame, sx, y, String(s.cells), g.same, w, st, room)
    put(frame, ix, y, s.steps, SW, on ? st.sel : undefined)
    put(frame, ix + SW, y, s.ending, EW - 1, on ? st.sel : undefined)
    if (g.judge) put(frame, ix + SW + EW, y, `${g.judge} ${s.judged}`, JW, on ? st.sel : undefined)
    if (rewarded) {
      put(frame, ix + SW + EW, y, s.reward, 6, on ? st.selBold : st.bold)
      ;(s.parts as number[]).forEach((v, j) => {
        const n = Math.round(v * 4)
        put(frame, ix + SW + EW + 7 + j * 6, y, "▆".repeat(n) + "▁".repeat(4 - n), 4, n ? undefined : st.muted)
      })
    }
    y += gap
  })
  if (g.same > 0 && g.split_at) put(frame, sx + g.same * w - 1, y - gap + 1, "└从这里走岔", 14, st.muted)
  y = Math.max(y, first + samples.length * gap) + 1
  if (rewarded) {
    put(frame, L.x, y++, g.reward_head, LW, st.muted)
    y++
  }
  // What each did after they part: a column a sample (four to a band).
  if (g.after_title && y < r.y + r.rows - 3) {
    put(frame, L.x, y++, g.after_title, LW, st.bold)
    y++
    const per = Math.min(4, samples.length)
    const cw = Math.floor(LW / per)
    for (let band = 0; band * per < samples.length; band++) {
      let bottom = y
      samples.slice(band * per, band * per + per).forEach((s, c) => {
        const cx = L.x + c * cw
        let yy = y
        const hx = put2(frame, cx, yy, s.label, st.bold)
        put(frame, hx + 1, yy++, s.passed === true ? "✓" : s.passed === false ? "✗" : "", 2, s.passed === false ? st.bad : undefined)
        if (!(s.after ?? []).length) put(frame, cx, yy++, g.after_none ?? "", cw - 1, st.muted)
        for (const a of s.after as Json[]) {
          if (yy >= r.y + r.rows) break
          put(frame, cx, yy, String(a.n), 3, st.muted)
          put(frame, cx + 3, yy++, a.command, cw - 4, undefined)
          if ((a.result || a.failed) && yy < r.y + r.rows) put(frame, cx + 3, yy++, a.failed ? `✗ ${a.result}` : a.result, cw - 4, a.failed ? st.bad : st.muted)
        }
        bottom = Math.max(bottom, yy)
      })
      y = bottom + 1
      if (y >= r.y + r.rows - 2) break
    }
  }
  for (let yy = r.y; yy < r.y + r.rows; yy++) text(frame, r.x + LW + 1, yy, "│", st.kind.track)
  // The chosen sample's every step.
  const s = samples[vm.cursor]
  if (!s) return
  const R: Rect = { x: r.x + LW + 3, y: r.y, columns: RW, rows: r.rows }
  y = R.y
  x = put2(frame, R.x, y, s.label, st.bold)
  x = verdictText(frame, x + 2, y, s, RW - (x - R.x) - 2, st)
  put(frame, x + 2, y++, s.head, R.x + RW - x - 2, st.muted)
  y++
  const lines: Json[] = s.lines ?? []
  const room2 = R.y + R.rows - y - 3
  const step = lines.length * 2 <= room2 ? 2 : 1
  const top = lines.length * step > room2 ? Math.max(0, Math.min((g.split_at ?? 1) - 3, lines.length - room2)) : 0
  for (const l of lines.slice(top)) {
    if (y >= R.y + R.rows - 3) break
    const on = g.same > 0 && l.n === g.split_at
    if (on) paint(frame, { x: R.x - 1, y, columns: RW + 1, rows: 1 }, st.sel)
    put(frame, R.x, y, String(l.n).padStart(3), 3, on ? st.sel : st.muted)
    const res = l.failed ? `✗ ${l.result}` : l.result
    const rw = Math.min(widthOf(res), Math.floor(RW * 0.4))
    put(frame, R.x + 5, y, l.command, RW - 7 - rw, on ? st.sel : undefined)
    if (rw) put(frame, R.x + RW - rw, y, res, rw, l.failed ? st.bad : on ? st.sel : st.muted)
    y += step
  }
  y = Math.min(y + (step === 2 ? 1 : 2), R.y + R.rows - 1)
  const ox = put2(frame, R.x, y, `${k.open ?? "Enter"} 打开这条`, st.bold)
  if (s.vs_text) put(frame, ox + 4, y, `${k.compare ?? "c"} ${s.vs_text}`, R.x + RW - ox - 4, undefined)
}

/** 两条对比 (design/v4 b3-compare; the terminal one was not drawn — as the desktop): the two
 *  samples' cells, then their steps lined up on the commands they share: `=` the same result,
 *  `≠` a different one, `‹` `›` only one did it (the other side hatched); the same first steps
 *  folded into a line. */
function compare(frame: Frame, r: Rect, vm: Json, st: Styles) {
  const c = vm.page
  if (!c) return
  const k = c.keys ?? {}
  let y = r.y
  put(frame, r.x, y++, `‹ ${c.back}`, r.columns, st.muted)
  const tx = put2(frame, r.x, y, c.title, st.bold)
  put(frame, tx + 3, y++, c.said, r.x + r.columns - tx - 3, st.muted)
  y++
  const longest = Math.max(String(c.left.cells).length, String(c.right.cells).length)
  const room = Math.floor(r.columns * 0.6)
  const w = longest * 2 <= room ? 2 : 1
  for (const s of [c.left, c.right]) {
    const lx = put2(frame, r.x, y, s.label, st.bold)
    put(frame, lx + 1, y, s.passed === true ? "✓" : s.passed === false ? "✗" : "", 2, s.passed === false ? st.bad : undefined)
    stepCells(frame, r.x + 12, y, String(s.cells), c.same, w, st, room)
    put(frame, r.x + 12 + Math.min(room, String(s.cells).length * w) + 2, y, s.steps, 20, st.muted)
    y += 2
  }
  const mid = 5
  const half = Math.floor((r.columns - mid) / 2)
  const rx = r.x + half + mid
  let hx = put2(frame, r.x, y, c.left.label, st.bold)
  verdictText(frame, hx + 2, y, c.left, half - (hx - r.x) - 2, st)
  hx = put2(frame, rx, y, c.right.label, st.bold)
  verdictText(frame, hx + 2, y, c.right, half - (hx - rx) - 12, st)
  const swap = `${k.swap ?? "x"} 换一条`
  put(frame, r.x + r.columns - widthOf(swap), y++, swap, widthOf(swap), st.muted)
  for (let cx = r.x; cx < r.x + r.columns; cx++) text(frame, cx, y, "─", st.kind.track)
  y++
  if (c.same > 0) {
    line(frame, r, y++, `${c.folded_span}  ${c.folded}`, "两条都一样，收起了 ▸", st, st.muted, st.muted)
  }
  const rows: Json[] = c.rows ?? []
  // A row a line, or every other line when they all fit so (calmer, as the desktop's).
  const lines = Math.max(1, r.y + r.rows - y)
  const gap = rows.length * 2 <= lines ? 2 : 1
  const room2 = Math.floor(lines / gap)
  const top = Math.max(0, Math.min(vm.cursor - room2 + 2, rows.length - room2))
  const mark: Record<string, string> = { same: "=", changed: "≠", only_left: "‹", only_right: "›" }
  const side = (x: number, s: Json | null, on: boolean, muted: boolean) => {
    if (!s) {
      put(frame, x, y, "╱".repeat(half), half, st.kind.track)
      return
    }
    put(frame, x, y, String(s.step).padStart(3), 3, on ? st.sel : st.muted)
    const res = s.failed ? `✗ ${s.result}` : s.result
    const rw = Math.min(widthOf(res), Math.floor(half * 0.35))
    put(frame, x + 5, y, s.title, half - 7 - rw, on ? st.sel : muted ? st.muted : undefined)
    if (rw) put(frame, x + half - rw, y, res, rw, s.failed ? st.bad : on ? st.sel : st.muted)
  }
  rows.slice(top, top + room2).forEach((row, n) => {
    const on = top + n === vm.cursor
    if (on) paint(frame, { x: r.x, y, columns: r.columns, rows: 1 }, st.sel)
    const muted = row.mark === "same"
    side(r.x, row.left, on, muted)
    put(frame, r.x + half + 2, y, mark[row.mark], 1, on ? st.sel : st.muted)
    side(rx, row.right, on, muted)
    y += gap
  })
}

/** 统计 (design/v4 b2-stats): the week or the month of the sessions a query picks — four
 *  numbers, every day's working time and cost, where the time went, by project, and the
 *  costliest sessions on their small strips. */
function stats(frame: Frame, r: Rect, vm: Json, st: Styles) {
  const p = vm.page
  const keys = p.keys ?? {}
  let y = r.y
  // 这一周 · 最近 7 天 · its days · 周 w 月 m; the query and 用一句话问 on the right.
  let x = put2(frame, r.x, y, p.title ?? "统计", st.bold)
  if (p.range) x = put2(frame, x + 2, y, p.range, st.muted)
  const on = st.pal ? frame.styles.style({ fg: st.pal.bg, bg: st.pal.ink, bold: true }) : frame.styles.style({ inverse: true, bold: true })
  x += 3
  for (const [span, name, key] of [["week", "周", keys.week ?? "w"], ["month", "月", keys.month ?? "m"]] as const) {
    const s = ` ${name} ${key} `
    put(frame, x, y, s, widthOf(s), p.span === span ? on : st.muted)
    x += widthOf(s) + 1
  }
  const ask = vm.ask_tql ? `${keys.ask ?? "a"} 用一句话问` : ""
  const qx = Math.max(x + 4, r.x + Math.floor(r.columns * 0.58))
  const qw = r.x + r.columns - qx - (ask ? widthOf(ask) + 4 : 0)
  const lead = `查询 ${keys.query ?? "/"} `
  put(frame, qx, y, lead, widthOf(lead), st.muted)
  put(frame, qx + widthOf(lead), y, `${p.query ?? ""}${vm.editing ? "▏" : ""}`, qw - widthOf(lead), vm.editing ? st.bold : undefined)
  if (ask) put(frame, r.x + r.columns - widthOf(ask), y, ask, widthOf(ask), st.muted)
  // Worked out off the core's thread (b3-states 统计 · "正在算"): the last page stays meanwhile.
  if (p.computing && p.figures) put(frame, x + 2, y, "正在算……", Math.max(0, qx - x - 4), st.muted)
  y += 2
  if (!p.figures) {
    put(frame, r.x, y, "正在算……", r.columns, st.muted)
    return
  }
  // The four numbers, each as wide as what it says.
  let fx = r.x
  for (const f of p.figures as Json[]) {
    const fw = Math.max(widthOf(f.big), widthOf(f.label), widthOf(f.sub)) + 6
    put(frame, fx, y, f.big, r.x + r.columns - fx, st.bold)
    put(frame, fx, y + 1, f.label, r.x + r.columns - fx, undefined)
    put(frame, fx, y + 2, f.sub, r.x + r.columns - fx, st.muted)
    fx += Math.max(24, fw)
  }
  y += 4
  for (let c = r.x; c < r.x + r.columns; c++) text(frame, c, y, "─", st.kind.track)
  y += 2
  const LW = Math.floor(r.columns * 0.45)
  const RX = r.x + LW + 3
  const RW = r.x + r.columns - RX
  for (let yy = y - 1; yy < r.y + r.rows; yy++) text(frame, r.x + LW + 1, yy, "│", st.kind.track)
  // Left: 每天干活的时间, 每天的花费, 时间花在哪.
  const days: Json[] = p.days ?? []
  let ly = y
  put(frame, r.x, ly++, "每天干活的时间", LW, st.bold)
  ly = dayColumn(frame, r.x, ly, LW, days.map((d) => [d.label, d.work, d.work_text]), 7, st) + 1
  put(frame, r.x, ly++, "每天的花费", LW, st.bold)
  ly = dayColumn(frame, r.x, ly, LW, days.map((d) => [d.label, d.cost, d.cost_text]), 6, st) + 1
  put(frame, r.x, ly++, "时间花在哪", LW, st.bold)
  const segs: Json[] = p.split ?? []
  const total = Math.max(1, segs.reduce((a, s) => a + s.ms, 0))
  let bx = r.x
  // You away in the bars' grey.
  const kindOf = (k: string) => (k === "away" ? "track" : k)
  segs.forEach((s, i) => {
    const n = i === segs.length - 1 ? r.x + LW - bx : Math.round((s.ms / total) * LW)
    if (n > 0) block(frame, bx, ly, n, kindOf(s.kind), st)
    bx += n
  })
  ly++
  let gx = r.x
  for (const s of segs) {
    text(frame, gx, ly, "■", st.kind[kindOf(s.kind)] ?? st.kind.track)
    gx = put2(frame, gx + 1, ly, `${s.name} ${s.text}`, undefined, r.x + LW - gx - 1) + 3
  }
  // Right: 按项目, 花得最多的会话.
  let ry = y
  const ex = put2(frame, RX, ry, "按项目", st.bold)
  put(frame, ex + 2, ry++, "花费 · 用时 · 会话 · 没通过", RW - (ex + 2 - RX), st.muted)
  ry++
  const projects: Json[] = p.projects ?? []
  const most = Math.max(1e-9, ...projects.map((x) => x.cost))
  const nameW = Math.min(18, Math.max(10, ...projects.map((x) => widthOf(x.name) + 2)))
  const tailW = 12 + 14 + 6 + 6
  const barW = Math.max(6, RW - nameW - tailW - 2)
  for (const x of projects) {
    if (ry >= r.y + r.rows - 1) break
    put(frame, RX, ry, x.name, nameW - 1, undefined)
    const n = Math.max(x.cost > 0 ? 1 : 0, Math.round((x.cost / most) * barW))
    if (n) text(frame, RX + nameW, ry, "▆".repeat(n), st.kind.ink ?? st.bold)
    let cx = RX + nameW + barW + 2
    right(frame, cx, ry, x.cost_text, 9, undefined)
    if (x.plus) put(frame, cx + 10, ry, "+", 1, st.muted)
    cx += 12
    right(frame, cx, ry, x.work_text, 13, st.muted)
    cx += 14
    right(frame, cx, ry, `${x.sessions}个`, 5, st.muted)
    cx += 6
    if (x.fails) right(frame, cx, ry, `✗${x.fails}`, 5, st.bad)
    ry += 2
  }
  ry++
  put(frame, RX, ry, "花得最多的会话", RW, st.bold)
  ry += 2
  const top: Json[] = p.top ?? []
  if (!top.length) put(frame, RX, ry, "没有记了花费的会话", RW, st.muted)
  top.forEach((row, i) => {
    if (ry >= r.y + r.rows) return
    const sel = i === vm.cursor
    if (sel) {
      paint(frame, { x: RX - 1, y: ry, columns: RW + 1, rows: 1 }, st.sel)
      text(frame, RX - 1, ry, "▌", st.selBold)
    }
    // "6日 周日 09:05": the month left out to fit one line.
    const when = row.day ? `${String(row.day).replace(/^\d+月/, "")} ${row.clock}` : row.clock
    put(frame, RX, ry, when, 14, sel ? st.sel : st.muted)
    const tx = RX + 15
    const titleW = Math.max(10, Math.floor((RW - 15) * 0.45))
    const end = put2(frame, tx, ry, row.title, sel ? st.selBold : st.base, titleW - (row.corrected ? 8 : 0))
    if (row.corrected) put(frame, end + 2, ry, "你纠正", 6, sel ? st.sel : st.bad)
    const x1 = RX + RW
    const sx = tx + titleW + 2
    const sw = Math.max(4, x1 - 30 - sx)
    const len = Math.max(3, Math.round(Math.min(1, (row.track?.ms ?? 0) / (90 * 60_000)) * sw))
    const e = cells(frame, ry, sx, row.track ?? {}, len, !!row.live, st)
    if (row.long) put(frame, e, ry, "›", 1, st.muted)
    if (row.fails) right(frame, x1 - 28, ry, `✗${row.fails}`, 4, sel ? st.sel : st.bad)
    const d = row.active ?? ""
    put(frame, x1 - 9 - widthOf(d), ry, d, widthOf(d), sel ? st.sel : st.muted)
    const m = String(row.money ?? "")
    put(frame, x1 - widthOf(m), ry, m, widthOf(m), sel ? st.sel : st.base)
    ry += 2
  })
}

/** `n` cells of a bar: painted (a background fills the whole cell), or █ at 16 colours.
 *  `today` is the ink. */
function block(frame: Frame, x: number, y: number, n: number, kind: string, st: Styles) {
  const c = st.pal
  const color = c && (kind === "today" ? c.ink : kind === "track" ? c.line2 : c[kind])
  if (color) text(frame, x, y, " ".repeat(n), frame.styles.style({ bg: color }))
  else text(frame, x, y, "█".repeat(n), kind === "today" ? st.base : (st.kind[kind] ?? st.kind.track))
}

/** Bars of whole cells from `h` rows up, the value over each, the day under it; today white
 *  (ink). A month's 30 are one cell each, a day every 5. Returns the line after the days. */
function dayColumn(frame: Frame, x: number, y: number, w: number, days: [string, number, string][], h: number, st: Styles): number {
  const n = Math.max(1, days.length)
  const many = n > 10
  const bw = many ? Math.max(1, Math.floor(w / n) - 1) : Math.max(4, Math.min(8, Math.floor(w / n) - 3))
  const pitch = many ? bw + 1 : Math.floor(w / n)
  const max = Math.max(1e-9, ...days.map((d) => d[1]))
  const top = days.reduce((a, d, i) => (d[1] > days[a][1] ? i : a), 0)
  const base = y + h
  days.forEach(([label, v, t], i) => {
    const today = i === days.length - 1
    const cx = x + i * pitch
    const cellsUp = v > 0 ? Math.max(1, Math.round((v / max) * (h - 1))) : 0
    for (let k = 0; k < cellsUp; k++) block(frame, cx, base - 1 - k, bw, today ? "today" : "track", st)
    if (t && (!many || today || i === top)) put(frame, cx, base - 1 - cellsUp, t, Math.max(pitch - 1, widthOf(t)), st.muted)
    if (!many || today || i % 5 === 0) put(frame, cx, base, label, Math.max(pitch - 1, widthOf(label)), today ? st.bold : st.muted)
  })
  return base + 1
}

/** 审查队列: what a query picks that has no label yet; labelled ones drop off on the way back. */
/** 审查 (design/v4 b3-review): the query, how far through, what was just taken off (Ctrl+Z),
 *  the queue as two-line rows of 会话 with their small strips; the selected one's preview on
 *  the right. Capitals label the one under the cursor whole, M writes a note on it. */
function review(frame: Frame, r: Rect, vm: Json, st: Styles, ui: Ui) {
  const p = vm.page
  if (!p) return
  const k = p.keys ?? {}
  const PW = sessionsPreview(r.columns + 4)
  const L: Rect = { x: r.x, y: r.y, columns: PW ? r.columns - PW - 4 : r.columns, rows: r.rows }
  const x1 = L.x + L.columns
  let y = L.y
  const e = put2(frame, L.x, y, "审查", st.bold)
  put(frame, e + 2, y, p.lead ?? "", x1 - e - 2, st.muted)
  y += 2
  // The query, in a line of its own; / to change it, a to ask for one.
  const ask = vm.ask_tql ? `${k.ask ?? "a"} 用一句话问` : ""
  const qx = put2(frame, L.x, y, "查询", st.muted) + 2
  const room = x1 - qx - (ask ? widthOf(ask) + 3 : 0) - 3
  put(frame, qx, y, p.query + (vm.editing ? "▏" : ""), room, vm.editing ? st.base : st.muted)
  if (!vm.editing) put(frame, qx + room + 1, y, k.query ?? "/", 1, st.muted)
  if (ask) right(frame, L.x, y, ask, L.columns, st.muted)
  y += 2
  // 12 条看过了 · 还有 34 条, after a bar.
  const said = `${p.seen} 条看过了 · 还有 ${p.total - p.seen} 条`
  const bw = Math.max(10, L.columns - widthOf(said) - 2)
  const done = p.total ? Math.round((bw * p.seen) / p.total) : 0
  if (done) text(frame, L.x, y, "━".repeat(done), st.kind.ink)
  if (bw - done) text(frame, L.x + done, y, "━".repeat(bw - done), st.kind.track)
  put(frame, L.x + bw + 2, y, said, widthOf(said), st.base)
  y += 2
  if (p.failed) for (const l of wrap(p.failed, L.columns).slice(0, 2)) put(frame, L.x, y++, l, L.columns, st.bad)
  if (vm.notice) put(frame, L.x, y++, vm.notice, L.columns, st.bad)
  // 刚才, or the note box.
  if (p.note) {
    const c = put2(frame, L.x, y, "整条的笔记", st.bold)
    put(frame, c + 2, y++, p.note.title, x1 - c - 2, st.muted)
    put(frame, L.x, y++, "▏" + p.note.draft + "▏", L.columns, st.base)
    y++
  } else if (p.took) {
    const undo = `撤销 ${k.undo ?? "Ctrl+Z"}`
    put(frame, L.x, y, "刚才", 4, st.muted)
    put(frame, L.x + 6, y, `✓ ${p.took.text}：${p.took.title}`, L.columns - 8 - widthOf(undo), st.muted)
    right(frame, L.x, y, undo, L.columns, st.muted)
    y += 2
  }
  if (p.empty) {
    const m = L.y + Math.floor(L.rows / 2) - 2
    const mid = (s: string, yy: number, style?: any) => put(frame, L.x + Math.max(0, Math.floor((L.columns - widthOf(s)) / 2)), yy, s, L.columns, style)
    mid(p.empty.head, Math.max(y + 1, m), st.bold)
    if (p.empty.sub) mid(p.empty.sub, Math.max(y + 2, m + 1), st.muted)
    const go = (p.empty.again ? `再看跳过的 ${k.open ?? "Enter"}   ` : "") + `改查询 ${k.query ?? "/"}`
    mid(go, Math.max(y + 4, m + 3), st.muted)
  } else {
    // The queue: two lines a row, scrolled so the selected one shows.
    const rows: Json[] = p.rows ?? []
    const fit = Math.max(1, Math.floor((L.y + L.rows - y - (p.more ? 1 : 0)) / 2))
    let top = Math.min(ui.reviewTop ?? 0, Math.max(0, rows.length - 1))
    if (vm.cursor < top) top = vm.cursor
    if (vm.cursor >= top + fit) top = vm.cursor - fit + 1
    ui.reviewTop = top
    rows.slice(top, top + fit).forEach((row, j) => {
      const i = top + j
      const sel = i === vm.cursor
      if (sel) {
        paint(frame, { x: L.x - 1, y, columns: L.columns + 1, rows: 2 }, st.sel)
        text(frame, L.x - 1, y, "▌", st.selBold)
        text(frame, L.x - 1, y + 1, "▌", st.selBold)
      }
      const when = row.day ? `${String(row.day).replace(/^\d+月/, "")} ${row.clock}` : row.clock
      put(frame, L.x, y, when, 14, sel ? st.sel : st.muted)
      const tx = L.x + 15
      const titleW = Math.max(10, Math.floor((L.columns - 15) * 0.45))
      const end = put2(frame, tx, y, row.title, sel ? st.selBold : st.base, titleW - (row.corrected ? 8 : 0))
      if (row.corrected) put(frame, end + 2, y, "你纠正", 6, sel ? st.sel : st.bad)
      put(frame, tx, y + 1, row.meta ?? "", titleW, sel ? st.sel : st.muted)
      const sx = tx + titleW + 2
      const sw = Math.max(4, x1 - 30 - sx)
      const len = Math.max(3, Math.round(Math.min(1, (row.track?.ms ?? 0) / (90 * 60_000)) * sw))
      const ce = cells(frame, y, sx, row.track ?? {}, len, !!row.live, st)
      if (row.long) put(frame, ce, y, "›", 1, st.muted)
      if (row.fails) right(frame, x1 - 28, y, `✗${row.fails}`, 4, sel ? st.sel : st.bad)
      const d = row.active ?? ""
      put(frame, x1 - 9 - widthOf(d), y, d, widthOf(d), sel ? st.sel : st.muted)
      const m = String(row.money ?? "").replace(/ ([MK]) token$/, "$1 tok")
      put(frame, x1 - widthOf(m), y, m, widthOf(m), sel ? st.sel : row.has_cost ? st.base : st.muted)
      y += 2
    })
    if (p.more) put(frame, L.x, y, `另有 ${p.more} 条没列出`, L.columns, st.muted)
  }
  if (PW) {
    for (let yy = r.y; yy < r.y + r.rows; yy++) text(frame, L.x + L.columns + 1, yy, "│", st.kind.track)
    const pr: Rect = { x: L.x + L.columns + 3, y: r.y, columns: PW, rows: r.rows - 1 }
    // Seen through, nothing is selected: no preview and no keys for one.
    if (!p.empty && (p.preview || p.rows?.length)) preview(frame, pr, { preview: p.preview, list: { total: p.rows.length } }, k, st, ui)
  }
}

const TABS: [string, string][] = [
  ["overview", "概览"],
  ["convo", "对话"],
  ["changes", "改动"],
  ["raw", "原文"],
]

/** Text in parts with " · " between, the ones marked true in red; returns the width drawn. */
function said(frame: Frame, x: number, y: number, parts: [string, boolean][], width: number, st: Styles, style?: any): number {
  let at = 0
  parts.forEach(([t, bad], i) => {
    const piece = (i > 0 ? " · " : "") + t
    if (at >= width) return
    put(frame, x + at, y, piece, width - at, bad ? st.bad : (style ?? st.muted))
    at += widthOf(piece)
  })
  return Math.min(at, width)
}

/** Right-aligned text ending at `x + width`. */
function right(frame: Frame, x: number, y: number, s: string, width: number, style?: any) {
  const w = Math.min(widthOf(s), width)
  put(frame, x + width - w, y, s, w, style)
}

function reader(frame: Frame, area: Rect, ui: Ui, st: Styles) {
  const p = ui.vm.page
  if (!p) return
  // The top line: project, the title, harness and date; the pages on the right.
  let x = area.x + 1
  const tabsW = TABS.reduce((w, [, name]) => w + widthOf(name) + 4, 0)
  const room = area.columns - tabsW - 2
  // Inside a subagent: where Backspace goes, what it is, its steps and time.
  const trail: string[] = p.trail ?? []
  const up = trail.length >= 2 ? `‹ ${trail[trail.length - 2]}` : ""
  const head = p.sub && trail.length ? `子代理：${trail[trail.length - 1].replace(/^子代理 /, "")}` : p.title
  // Being written: following the latest turn, or how to catch up.
  const live = p.live ? (p.following ? "● 正在写入 · 跟着最新" : "● 正在写入  End 跟到最新") : ""
  const parts: [string, any][] = p.sub
    ? [[up, st.muted], [head, st.bold], [p.sub, st.muted], [live, st.accent]]
    : [[p.project ?? "", st.muted], [head, st.bold], [p.meta ?? "", st.muted], [live, st.accent]]
  // Labels on the whole session: a pill each (design/v4 B1).
  for (const m of (p.marks ?? []) as string[]) parts.push([` 整条：${m.startsWith("笔记：") ? "有笔记" : m} `, st.selBold])
  for (const [s, style] of parts) {
    if (!s || x >= area.x + room) continue
    const w = Math.min(widthOf(s), area.x + room - x)
    put(frame, x, area.y, s, w, style)
    x += w + 3
  }
  let tx = area.x + area.columns - tabsW
  for (const [id, name] of TABS) {
    const on = p.page === id
    put(frame, tx, area.y, ` ${name} `, widthOf(name) + 2, on ? st.selBold : st.muted)
    tx += widthOf(name) + 4
  }
  let y = area.y + 2
  // A dataset sample: how it was scored, above the strip.
  if (p.card) {
    const c = p.card
    if (st.panel) paint(frame, { x: area.x, y, columns: area.columns, rows: 1 }, st.panel)
    const which = c.sample ? `第 ${c.sample[0]} / ${c.sample[1]} 条采样` : c.head
    const verdict = `${c.passed === false ? "✗ " : c.passed === true ? "✓ " : ""}${c.verdict}`
    const keys = c.sample ? `${c.keys ?? "[ ]"} 换这道题的另一条采样` : ""
    let cx = area.x + 2
    put(frame, cx, y, which, widthOf(which), st.panelBold)
    cx += widthOf(which) + 3
    put(frame, cx, y, verdict, widthOf(verdict), c.passed === false ? st.panelBad : st.panelBold)
    cx += widthOf(verdict) + 3
    const room = Math.max(0, area.columns - (cx - area.x) - widthOf(keys) - 4)
    put(frame, cx, y, c.detail, Math.min(room, widthOf(c.detail)), st.panelMuted)
    if (keys) right(frame, area.x, y, keys, area.columns - 2, st.panelMuted)
    y += 2
  }
  // The session strip: three lines.
  if (ui.strip?.cells) {
    strip(frame, { x: area.x + 1, y, columns: area.columns - 2, rows: 3 }, ui.strip, st)
    y += 4
  }
  const body: Rect = { x: area.x + 2, y, columns: area.columns - 4, rows: area.y + area.rows - 1 - y }
  if (p.search?.on || p.search?.query) {
    const s = p.search
    put(frame, body.x, y++, `/ ${s.query}${s.on ? "▏" : ""}   ${s.hits ? `第 ${s.at ?? "-"} / ${s.hits} 处` : s.query ? "没有找到" : ""}`, body.columns, st.muted)
  }
  if (p.replay?.line) put(frame, body.x, y++, p.replay.line, body.columns, st.accent)
  if (y > body.y) y++
  // The ask panel on the right, the box shown before anything is sent at its foot.
  const a = p.ask
  const side = a ? Math.max(30, Math.floor(body.columns * 0.4)) : 0
  // The note bar (design/v4 B1): the body's last line while the box is open.
  const noteRows = p.note ? 2 : 0
  if (p.note) {
    const ny = area.y + area.rows - 2
    const k = p.keys ?? {}
    const keys = `${k.note_save ?? "Enter"} 记下   清空就删掉   ${k.note_cancel ?? "Esc"} 不改了`
    const label = `笔记 · ${p.note.what}`
    put(frame, body.x, ny, label, widthOf(label), st.bold)
    const dx = body.x + widthOf(label) + 3
    put(frame, dx, ny, `${p.note.draft}▏`, Math.max(0, body.columns - (dx - body.x) - widthOf(keys) - 3))
    right(frame, body.x, ny, keys, body.columns, st.muted)
  }
  const rest: Rect = {
    ...body,
    y,
    columns: body.columns - (side ? side + 3 : 0),
    rows: area.y + area.rows - 1 - y - noteRows,
  }
  page(frame, rest, ui, st, !!side)
  if (side) askPanel(frame, { x: rest.x + rest.columns + 3, y, columns: side, rows: rest.rows }, a, p.keys ?? {}, st)
  if (p.help_card) helpCard(frame, area, p.help_card, st)
}

const LEGEND: [string, string, string][] = [
  ["model", "▆", "模型在想"],
  ["tool", "▆", "跑工具"],
  ["subagent", "▚", "子代理"],
  ["fail", "▆", "没通过"],
]

/** The session strip (design/v4 §v4.1) in three lines: each turn's number and title, the track
 *  in colour with the absences cut out and written, then ✗ under what failed, clock times and
 *  what the colours mean. */
function strip(frame: Frame, r: Rect, s: Json, st: Styles) {
  const c = s.cells
  const on: number | null = s.on ?? null
  const dim = !!s.dim && on != null
  // 1: the turns.
  for (const t of c.turns) {
    if (!t.number) continue
    const w = t.x1 - t.x0
    const mine = t.index === on
    let x = r.x + t.x0
    const n = String(t.n)
    put(frame, x, r.y, n, w, mine ? st.bold : st.muted)
    x += widthOf(n) + 1
    if (t.tag && x < r.x + t.x1) {
      // 你纠正 in red; 回头重来 bold; 没接着走 faint like the route it names.
      const style = t.tag === "你纠正" ? st.bad : t.tag === "回头重来" ? st.bold : st.muted
      put(frame, x, r.y, t.tag, r.x + t.x1 - x, style)
      x += widthOf(t.tag) + 1
    }
    if (t.title && x < r.x + t.x1 - 2) put(frame, x, r.y, t.title, r.x + t.x1 - x - 1, mine ? st.bold : st.muted)
  }
  // 2: the track. Turns on a route left behind (回头重来) are grey and hatched; inside a
  // subagent everything outside its call's stretch is faded.
  const left = new Set((c.turns as Json[]).filter((t) => t.left).map((t) => t.index))
  const frameAt: [number, number] | null = s.frame ?? null
  for (const run of c.runs) {
    const k = run.kind ?? "track"
    if (left.has(run.turn)) {
      text(frame, r.x + run.x0, r.y + 1, "╱".repeat(run.x1 - run.x0), st.muted)
      continue
    }
    const glyph = k === "subagent" || k === "guess" ? "▚" : k === "track" ? "▁" : "▆"
    if (frameAt) {
      for (let x = run.x0; x < run.x1; x++) {
        const inside = x >= frameAt[0] && x < frameAt[1]
        text(frame, r.x + x, r.y + 1, glyph, (inside ? st.kind : st.faint)[k] ?? st.faint.track)
      }
      continue
    }
    const set = dim && run.turn !== on ? st.faint : st.kind
    text(frame, r.x + run.x0, r.y + 1, glyph.repeat(run.x1 - run.x0), set[k] ?? set.track)
  }
  for (const [x, w, t] of c.gaps as [number, number, string][]) {
    const tw = widthOf(t)
    if (tw <= w) put(frame, r.x + x + Math.floor((w - tw) / 2), r.y + 1, t, tw, st.muted)
  }
  if (s.playhead != null) text(frame, r.x + s.playhead, r.y + 1, "▆", st.sel)
  // 3: ✗, the marks (a file's changes, the line on the 原文 page), clock times, the legend —
  // which goes to the foot line when there are marks of a file's changes (legendBelow).
  const below = legendBelow(s)
  const legend = below ? 0 : legendItems(s.timed === false, hasGuess(s)).reduce((w, [, , name]) => w + widthOf(name) + 4, 0)
  const legendX = r.x + r.columns - legend
  const taken: [number, number][] = []
  // The subagent's stretch, framed from below: ╰──╯.
  if (frameAt) {
    const [a, b] = frameAt
    const w = Math.max(1, b - a)
    const line = w === 1 ? "▔" : "╰" + "─".repeat(Math.max(0, w - 2)) + "╯"
    put(frame, r.x + a, r.y + 2, line, w, st.bold)
    taken.push([a, a + w])
  }
  for (const x of c.fails as number[]) {
    text(frame, r.x + x, r.y + 2, "✗", st.bad)
    taken.push([x, x + 1])
  }
  for (const x of (s.marks ?? []) as number[]) {
    const at = taken.some(([a]) => a === x) ? x + 1 : x
    text(frame, r.x + at, r.y + 2, "▲", st.bold)
    taken.push([at, at + 1])
  }
  const ticks = [...(c.ticks as [number, string][])]
  for (const [x, t] of ticks) {
    const w = widthOf(t)
    if (r.x + x + w >= legendX - 1 || taken.some(([a, b]) => x < b + 1 && a < x + w + 1)) continue
    put(frame, r.x + x, r.y + 2, t, w, st.muted)
    taken.push([x, x + w])
  }
  if (!below) legendAt(frame, legendX, r.y + 2, st, undefined, s.timed === false, hasGuess(s))
}

/** On the 改动 page the strip's marks are the file's changes: the legend goes to the foot line,
 *  where it can say what ▲ is. */
function legendBelow(s: Json): boolean {
  return !!s?.marks?.length && !!s.changes
}

/** Without clock times each cell is a step (a dataset sample). */
const LEGEND_STEPS: [string, string, string][] = [
  ["model", "▆", "模型的一步"],
  ["tool", "▆", "工具的一步"],
  ["fail", "▆", "工具报错"],
]

/** A step that failed by what its output says, where the record says nothing (12-24 1C). */
const GUESS: [string, string, string] = ["guess", "▚", "按输出认出来的报错"]

/** Whether a strip in cells has a failure read off the output. */
function hasGuess(s: Json): boolean {
  return ((s?.cells?.runs ?? []) as Json[]).some((r) => r.kind === "guess")
}

/** What the strip's legend says: clock times, or steps (and a failure read off the output). */
function legendItems(steps: boolean, guess: boolean): [string, string, string][] {
  return steps ? [...LEGEND_STEPS, ...(guess ? [GUESS] : [])] : LEGEND
}

function legendAt(frame: Frame, x: number, y: number, st: Styles, extra?: string, steps = false, guess = false) {
  let lx = x
  for (const [k, glyph, name] of legendItems(steps, guess)) {
    text(frame, lx, y, glyph, st.kind[k])
    put(frame, lx + 1, y, name, widthOf(name), st.muted)
    lx += widthOf(name) + 4
  }
  if (extra) put(frame, lx, y, extra, widthOf(extra), st.muted)
}

function legendWidth(extra?: string): number {
  return LEGEND.reduce((w, [, , name]) => w + widthOf(name) + 4, 0) + (extra ? widthOf(extra) : 0)
}

function page(frame: Frame, rest: Rect, ui: Ui, st: Styles, asking = false) {
  const p = ui.vm.page
  switch (p.page) {
    case "convo":
      convo(frame, rest, ui, st, asking)
      break
    case "overview":
      overview(frame, rest, p.content, st, p.flags ?? [], p)
      break
    case "changes":
      changes(frame, rest, p.content ?? {}, st)
      break
    case "raw":
      raw(frame, rest, { ...(p.content ?? {}), turn: p.turn }, ui, st)
      break
  }
}

/** "+7 −10". */
function counts(a: number, r: number): string {
  return `+${a} −${r}`
}

/** The 改动 page (design/v4 B1): the files by folder, the picked file's changes with what came
 *  right after each, the diff. */
function changes(frame: Frame, r: Rect, c: Json, st: Styles) {
  const files: Json[] = c.files ?? []
  if (!files.length) {
    put(frame, r.x, r.y, "这条会话没有编辑文件的调用", r.columns, st.muted)
    return
  }
  // Narrower terminals drop the files column, then the changes column (the header still says
  // which file and which change; Tab and j k work the same).
  const narrow = r.columns < 150
  const leftW = r.columns < 110 ? 0 : narrow ? 28 : 38
  const midW = r.columns < 76 ? 0 : narrow ? 34 : 46
  const L: Rect = { x: r.x, y: r.y, columns: leftW, rows: r.rows }
  const M: Rect = { x: r.x + (leftW ? leftW + 2 : 0), y: r.y, columns: midW, rows: r.rows }
  const R: Rect = { x: M.x + (midW ? midW + 3 : 0), y: r.y, columns: r.columns - (M.x - r.x) - (midW ? midW + 3 : 0), rows: r.rows }
  const end = r.y + r.rows
  for (let k = r.y; k < end; k++) {
    if (leftW) text(frame, M.x - 2, k, "│", st.faint.track ?? st.muted)
    if (midW) text(frame, R.x - 2, k, "│", st.faint.track ?? st.muted)
  }
  // The files.
  let y = L.y
  if (leftW) {
  const head = `改了 ${files.length} 个文件`
  put(frame, L.x, y, head, L.columns, st.bold)
  put(frame, L.x + widthOf(head) + 2, y++, counts(c.added, c.removed), L.columns - widthOf(head) - 2, st.muted)
  const max = Math.max(1, ...files.map((f) => f.added + f.removed))
  const barW = narrow ? 6 : 10
  let dir = ""
  files.forEach((f, i) => {
    if (y >= end - 1) return
    if (f.dir !== dir) {
      dir = f.dir
      y++
      put(frame, L.x, y++, dir, L.columns, st.muted)
    }
    const on = i === c.file
    if (on) paint(frame, { x: L.x, y, columns: L.columns, rows: 1 }, c.col === 0 ? st.sel : st.sel)
    const style = on ? st.selBold : undefined
    if (on) text(frame, L.x, y, "▌", c.col === 0 ? st.selBold : st.sel)
    const tail = narrow ? 0 : 4
    const numW = 11
    const nameW = L.columns - 2 - barW - numW - tail - 2
    put(frame, L.x + 1, y, f.name, nameW, style)
    const w = Math.max(1, Math.round((barW * (f.added + f.removed)) / max))
    const wa = f.added + f.removed ? Math.round((w * f.added) / (f.added + f.removed)) : 0
    const bx = L.x + 2 + nameW + 1
    text(frame, bx, y, "━".repeat(wa), on ? st.selBold : st.bold)
    text(frame, bx + wa, y, "━".repeat(w - wa), on ? st.sel : st.muted)
    right(frame, bx + barW, y, f.undone ? "改回原样" : counts(f.added, f.removed), numW, on ? st.sel : st.muted)
    if (tail) right(frame, L.x + L.columns - tail, y, `${f.calls}次`, tail, on ? st.sel : st.muted)
    y++
  })
  if (y + 2 < end) {
    y++
    text(frame, L.x, y, "━", st.bold)
    put(frame, L.x + 1, y, "加", 2, st.muted)
    text(frame, L.x + 5, y, "━", st.muted)
    put(frame, L.x + 6, y, "删", 2, st.muted)
  }
  }
  // The picked file's changes.
  const f = files[c.file] ?? files[0]
  y = M.y
  if (midW) {
  put(frame, M.x, y++, `${f.name} 改了 ${f.calls} 次${leftW ? "" : ` · 第 ${(c.file ?? 0) + 1}/${files.length} 个文件`}`, M.columns, st.bold)
  y++
  const item = (i: number) => i === Math.min(c.item, (c.changes?.length ?? 0) + (c.net ? 1 : 0) - 1)
  const mark = (on: boolean, rows: number) => {
    if (!on) return
    paint(frame, { x: M.x, y, columns: M.columns, rows }, st.sel)
    for (let k = 0; k < rows; k++) text(frame, M.x, y + k, "▌", c.col === 1 ? st.selBold : st.sel)
  }
  if (c.net) {
    const on = item(0)
    mark(on, 2)
    line(frame, { ...M, x: M.x + 1, columns: M.columns - 2 }, y++, "合起来看", counts(c.net.added, c.net.removed), st, on ? st.selBold : st.bold, on ? st.sel : st.muted)
    put(frame, M.x + 1, y++, c.undone ? "最后改回了原样" : "这条会话对它的净改动", M.columns - 2, on ? st.sel : st.muted)
    y++
  }
  ;(c.changes ?? []).forEach((v: Json, k: number) => {
    if (y + 3 > end) return
    const on = item(k + (c.net ? 1 : 0))
    mark(on, 3)
    const inner: Rect = { ...M, x: M.x + 1, columns: M.columns - 2 }
    const when = v.clock ? `  ${v.clock}` : ""
    line(frame, inner, y++, `${v.place}${when}`, counts(v.added, v.removed), st, on ? st.selBold : undefined, on ? st.sel : st.muted)
    const a = v.after
    const said = a ? `${a.failed ? "✗" : "✓"} 之后：${a.what} · ${a.result}` : "· 之后：没有马上验证"
    put(frame, inner.x, y++, said, inner.columns, a?.failed ? st.bad : on ? st.sel : st.muted)
    // Where in the file: the file as a line, the changed parts heavy.
    const w = inner.columns - 4
    const cells = Array.from({ length: w }, () => "─")
    for (const [p0, p1] of (v.places ?? []) as [number, number][]) {
      const a0 = Math.min(w - 1, Math.floor(p0 * w))
      const a1 = Math.max(a0 + 1, Math.min(w, Math.ceil(p1 * w)))
      for (let x = a0; x < a1; x++) cells[x] = "━"
    }
    let x = inner.x
    for (const ch of cells) text(frame, x++, y, ch, ch === "━" ? (on ? st.selBold : st.bold) : on ? st.sel : st.muted)
    y += 2
  })
  }
  // The diff.
  const d = c.shown
  y = R.y
  if (!d) {
    put(frame, R.x, y, "记录里没有这次改动的内容", R.columns, st.muted)
    return
  }
  const what = d.what === "合起来看" ? "合起来看：会话开始前 → 结束后" : d.what
  const sum = c.change == null && c.net ? counts(c.net.added, c.net.removed) : (() => {
    const v = (c.changes ?? [])[c.change ?? 0]
    return v ? counts(v.added, v.removed) : ""
  })()
  const path = midW ? d.path : `${d.path} · 第 ${(c.file ?? 0) + 1}/${files.length} 个文件`
  put(frame, R.x, y, path, R.columns - 8, st.bold)
  put(frame, R.x + widthOf(path) + 2, y, `${sum}  ${what}`, R.columns - widthOf(path) - 10, st.muted)
  right(frame, R.x, y, "c 复制", R.columns, st.muted)
  y += 2
  const blocks: Json[] = d.blocks ?? []
  if (!blocks.length) {
    put(frame, R.x, y, c.undone ? "改回了原样：会话结束时和开始前一样" : "记录里没有这次改动的内容", R.columns, st.muted)
    return
  }
  const twoSided = blocks.some((b) => b.kind === "same" || (b.kind === "change" && b.removed.length))
  if (R.columns >= 100 && twoSided) diffSide(frame, { ...R, y, rows: end - y }, blocks, st)
  else diffOne(frame, { ...R, y, rows: end - y }, blocks, st)
}

/** A line of code in a diff: its number and text; `mark` true for added, false for removed. */
function codeLine(frame: Frame, x: number, y: number, w: number, n: number | null, t: string, mark: boolean | null, st: Styles) {
  const style = mark === true ? (st.added ?? st.panel) : mark === false ? (st.removed ?? st.panelMuted) : st.panel
  if (style) paint(frame, { x, y, columns: w, rows: 1 }, style)
  if (mark != null) text(frame, x, y, "▌", mark ? st.bold : st.muted)
  put(frame, x + 1, y, `${n == null ? "" : String(n)}`.padStart(4) + " " + t, w - 1, style)
}

function foldText(b: Json): string {
  if (b.kind === "fold") return b.n ? `… 没变的 ${b.n} 行` : "…"
  if (b.kind === "cut") return `还有 ${b.n} 行没显示`
  return ""
}

/** Before on the left, after on the right; a line one side does not have is ╱ there. */
function diffSide(frame: Frame, r: Rect, blocks: Json[], st: Styles) {
  const w = Math.floor((r.columns - 2) / 2)
  const rx = r.x + w + 2
  let y = r.y
  const end = r.y + r.rows
  put(frame, r.x + 5, y, "之前", w - 5, st.muted)
  put(frame, rx + 5, y++, "之后", w - 5, st.muted)
  const none = (x: number) => text(frame, x, y, "╱".repeat(w), st.faint?.track ?? st.muted)
  for (const b of blocks) {
    if (y >= end) return
    if (b.kind === "same") {
      for (let i = 0; i < b.lines.length && y < end; i++, y++) {
        codeLine(frame, r.x, y, w, b.old == null ? null : b.old + i, b.lines[i], null, st)
        codeLine(frame, rx, y, w, b.new == null ? null : b.new + i, b.lines[i], null, st)
      }
    } else if (b.kind === "change") {
      const n = Math.max(b.removed.length, b.added.length)
      for (let i = 0; i < n && y < end; i++, y++) {
        if (i < b.removed.length) codeLine(frame, r.x, y, w, b.old == null ? null : b.old + i, b.removed[i], false, st)
        else none(r.x)
        if (i < b.added.length) codeLine(frame, rx, y, w, b.new == null ? null : b.new + i, b.added[i], true, st)
        else none(rx)
      }
    } else {
      put(frame, r.x + 1, y, foldText(b), w - 1, st.muted)
      put(frame, rx + 1, y++, foldText(b), w - 1, st.muted)
    }
  }
}

/** Removed lines above the lines added in their place, in one column. */
function diffOne(frame: Frame, r: Rect, blocks: Json[], st: Styles) {
  let y = r.y
  const end = r.y + r.rows
  for (const b of blocks) {
    if (y >= end) return
    if (b.kind === "same") {
      for (let i = 0; i < b.lines.length && y < end; i++) codeLine(frame, r.x, y++, r.columns, b.new == null ? null : b.new + i, b.lines[i], null, st)
    } else if (b.kind === "change") {
      for (let i = 0; i < b.removed.length && y < end; i++) codeLine(frame, r.x, y++, r.columns, b.old == null ? null : b.old + i, b.removed[i], false, st)
      for (let i = 0; i < b.added.length && y < end; i++) codeLine(frame, r.x, y++, r.columns, b.new == null ? null : b.new + i, b.added[i], true, st)
    } else put(frame, r.x + 1, y++, foldText(b), r.columns - 1, st.muted)
  }
}

const RAW_KIND: Record<string, string> = { model: "model", tool: "tool", fail: "fail", you: "track", other: "track" }

/** The 原文 page: the whole file as a column, the lines around the picked one, its record. */
function raw(frame: Frame, r: Rect, c: Json, ui: Ui, st: Styles) {
  if (!c?.total) {
    put(frame, r.x, r.y, "这一回合没有可以打开的记录", r.columns, st.muted)
    return
  }
  const rows: Json | undefined = ui.raw
  const colW = 10
  // Wide: the list and the record side by side, rows two lines apart. Narrow: the record under
  // the list, rows one line apart.
  const stacked = r.columns < 150
  const listRows = stacked ? Math.max(3, Math.floor(r.rows * 0.5)) : r.rows
  const end = r.y + listRows
  const midW = stacked ? r.columns - colW - 1 : Math.max(50, Math.floor((r.columns - colW) * 0.5))
  const pitch = stacked ? 1 : 2
  const R: Rect = stacked
    ? { x: r.x + colW + 1, y: r.y + listRows + 1, columns: r.columns - colW - 1, rows: r.rows - listRows - 1 }
    : { x: r.x + colW + midW + 4, y: r.y, columns: r.columns - colW - midW - 4, rows: r.rows }
  ui.rawSize = [Math.max(1, Math.floor((listRows - 2 + pitch - 1) / pitch)), Math.max(3, r.rows - 1)]
  // The whole file, top to bottom; ◀ where the list is.
  put(frame, r.x, r.y, `${c.total} 行`, colW, st.muted)
  const column: [string, number | null][] = rows?.column ?? []
  const on = c.turn ?? null
  let last: number | null = null
  const from = rows?.from ?? 1
  const shownTo = from + (rows?.rows?.length ?? 0) - 1
  column.forEach(([kind, turn], i) => {
    const y = r.y + 1 + i
    if (y >= r.y + r.rows) return
    if (turn != null && turn !== last) {
      last = turn
      put(frame, r.x, y, String(turn), 2, turn === on ? st.bold : st.muted)
    }
    const k = RAW_KIND[kind] ?? "track"
    const set = turn === on ? st.kind : st.faint
    text(frame, r.x + 3, y, kind === "you" ? "██" : "██", kind === "other" || kind === "you" ? (st.faint.track ?? st.muted) : (set[k] ?? st.muted))
    if (kind === "fail") text(frame, r.x + 5, y, "✗", st.bad)
    const a = Math.floor((i * c.total) / column.length) + 1
    const b = Math.floor(((i + 1) * c.total) / column.length)
    if (c.line >= a && c.line <= Math.max(a, b)) text(frame, r.x + 6, y, "◀", st.bold)
    else if (a <= shownTo && b >= from) text(frame, r.x + 6, y, "│", st.muted)
  })
  // The lines.
  const M: Rect = { x: r.x + colW + 1, y: r.y, columns: midW, rows: r.rows }
  let y = M.y
  const list: Json[] = rows?.rows ?? []
  const turns = new Set(list.map((x) => x.turn))
  const where = list.length ? `第 ${list[0].line}–${list[list.length - 1].line} 行${turns.size === 1 && list[0].turn != null ? ` · 都在第 ${list[0].turn} 回合` : ""}` : ""
  put(frame, M.x + 2, y, c.file, M.columns, st.bold)
  put(frame, M.x + 2 + widthOf(c.file) + 2, y++, where, M.columns - widthOf(c.file) - 4, st.muted)
  y++
  for (const x of list) {
    if (y >= end) break
    const sel = x.line === c.line
    if (sel) {
      paint(frame, { x: M.x, y, columns: M.columns, rows: 1 }, st.sel)
      text(frame, M.x, y, "▌", st.selBold)
    }
    const style = sel ? st.selBold : undefined
    put(frame, M.x + 1, y, String(x.line).padStart(5), 5, sel ? st.sel : st.muted)
    const k = RAW_KIND[x.kind] ?? "track"
    text(frame, M.x + 7, y, "■", x.kind === "other" || x.kind === "you" ? (st.faint.track ?? st.muted) : st.kind[k])
    put(frame, M.x + 8, y, x.label, 8, x.kind === "fail" ? st.bad : sel ? st.sel : st.muted)
    const tail = `${x.clock}  ${String(x.size).padStart(7)}`
    put(frame, M.x + 18, y, x.text, M.columns - 18 - widthOf(tail) - 2, style)
    right(frame, M.x, y, tail, M.columns, sel ? st.sel : st.muted)
    y += pitch
  }
  // The record.
  y = R.y
  const recEnd = R.y + R.rows
  if (stacked) put(frame, R.x, R.y - 1, "─".repeat(R.columns), R.columns, st.faint.track ?? st.muted)
  const mode = c.source_mode ? "Tab 结构" : "Tab 源文本"
  const tools = `${mode}  c 复制`
  const headL = `第 ${c.line} 行`
  put(frame, R.x, y, headL, R.columns, st.bold)
  const facts = [c.status === "有效" ? "有效 JSON" : c.status, c.what].filter(Boolean).join(" · ")
  put(frame, R.x + widthOf(headL) + 2, y, facts, R.columns - widthOf(headL) - widthOf(tools) - 4, st.muted)
  right(frame, R.x, y++, tools, R.columns, st.muted)
  y++
  if (c.source_mode) {
    const lines = wrap(c.source ?? "", R.columns - 2)
    if (st.panel) paint(frame, { x: R.x, y, columns: R.columns, rows: Math.min(lines.length, recEnd - y) }, st.panel)
    for (const l of lines) if (y < recEnd) put(frame, R.x + 1, y++, l, R.columns - 2, st.panel)
    return
  }
  const tree: Json[] = (c.tree ?? []).slice(1)
  const keyW = Math.min(26, Math.max(10, ...tree.map((t) => (t.depth - 1) * 2 + widthOf(t.label) + 2)))
  for (const t of tree) {
    if (y >= recEnd - 3) break
    const label = `${"  ".repeat(Math.max(0, t.depth - 1))}${t.label}`
    if (t.focus) paint(frame, { x: R.x, y, columns: R.columns, rows: 1 }, st.sel)
    put(frame, R.x, y, label, keyW, t.bad ? st.bad : t.focus ? st.sel : undefined)
    put(frame, R.x + keyW, y++, t.value, R.columns - keyW, t.bad ? st.bad : st.muted)
  }
  if (y + 2 < recEnd) {
    y++
    put(frame, R.x, y++, "这一行原样", R.columns, st.muted)
    // A few lines of it; Tab shows all.
    const all = wrap(c.source ?? "", R.columns - 2)
    const lines = all.slice(0, Math.min(5, recEnd - y))
    if (lines.length < all.length && lines.length) lines[lines.length - 1] = lines[lines.length - 1].slice(0, -1) + "…"
    if (st.panel) paint(frame, { x: R.x, y, columns: R.columns, rows: lines.length }, st.panel)
    for (const l of lines) put(frame, R.x + 1, y++, l, R.columns - 2, st.panel)
  }
}

/** 对话 in three columns where there is room: what is worth a look and the turns; the turn's
 *  rounds with their place in it; the step on the right. */
function convo(frame: Frame, r: Rect, ui: Ui, st: Styles, asking: boolean) {
  const p = ui.vm.page
  const wide = r.columns >= 180
  const leftW = wide ? 38 : 0
  const paneW = asking || !p.pane ? 0 : r.columns >= 140 ? Math.floor(r.columns * 0.33) : r.columns >= 90 ? Math.floor(r.columns * 0.42) : 0
  const midX = r.x + (leftW ? leftW + 3 : 0)
  const midW = r.columns - (leftW ? leftW + 3 : 0) - (paneW ? paneW + 3 : 0)
  if (leftW) outlineCol(frame, { x: r.x, y: r.y, columns: leftW, rows: r.rows }, p, st)
  rowsCol(frame, { x: midX, y: r.y, columns: midW, rows: r.rows }, ui, st)
  if (paneW) paneCol(frame, { x: midX + midW + 3, y: r.y, columns: paneW, rows: r.rows }, p, ui.vm.page.keys ?? {}, st, ui.copiedNote)
}

/** 值得看的地方, then the turns, each with a bar as long as it took. */
function outlineCol(frame: Frame, r: Rect, p: Json, st: Styles) {
  let y = r.y
  const end = r.y + r.rows
  const moments: Json[] = p.moments ?? []
  if (moments.length) {
    put(frame, r.x + 1, y++, `值得看的地方  ${moments.length}`, r.columns, st.muted)
    for (const m of moments) {
      if (y >= end - 4) break
      if (m.on) paint(frame, { x: r.x, y, columns: r.columns, rows: 1 }, st.sel)
      const lw = widthOf(m.label) + 2
      const at = m.at ?? ""
      put(frame, r.x + 1, y, m.label, lw, m.on ? st.sel : st.bad)
      put(frame, r.x + 1 + lw, y, m.text, r.columns - lw - widthOf(at) - 3, m.on ? st.sel : undefined)
      right(frame, r.x, y, at, r.columns - 1, m.on ? st.sel : st.muted)
      y++
    }
    y++
  }
  if (y >= end) return
  put(frame, r.x + 1, y++, "回合", r.columns, st.muted)
  y++
  const turns: Json[] = (p.outline ?? []).filter((o: Json) => o.kind === "turn")
  const longest = Math.max(1, ...turns.map((t) => t.ms ?? 0))
  for (const t of turns) {
    if (y + 1 >= end) break
    if (t.on) paint(frame, { x: r.x, y, columns: r.columns, rows: 2 }, st.sel)
    const lead = String(t.lead).padEnd(3)
    put(frame, r.x + 1, y, lead, 3, t.on ? st.sel : st.muted)
    put(frame, r.x + 4, y, t.title, r.columns - 5, t.on ? st.selBold : undefined)
    // ━━━━ 14 分钟 ✗✗✗
    const bar = t.ms ? Math.max(1, Math.round((16 * t.ms) / longest)) : 0
    let x = r.x + 4
    if (bar) {
      put(frame, x, y + 1, (t.on ? "━" : "─").repeat(bar), bar, t.on ? st.selBold : st.muted)
      x += bar + 1
    }
    const dur = String(t.sub ?? "").split(" · ").find((s: string) => /分|秒|时/.test(s)) ?? ""
    if (dur) {
      put(frame, x, y + 1, dur, widthOf(dur), t.on ? st.sel : st.muted)
      x += widthOf(dur) + 1
    }
    if (t.fails) put(frame, x, y + 1, "✗".repeat(Math.min(t.fails, 6)), 6, st.bad)
    y += 3
  }
}

/** The lines a row takes, and how to draw them. */
/** The 回头重来 card (design/v4 B1 states): three lines in the conversation. */
function isRewind(row: Json): boolean {
  return row.kind === "note" && row.tag === "分支" && String(row.title ?? "").startsWith("回头重来")
}

function rowLines(row: Json, i: number): number {
  if (isRewind(row)) return 4
  switch (row.kind) {
    case "prompt":
      return 5
    case "reply":
      return 3
    case "round":
      return i > 0 ? 2 : 1
    default:
      return 1
  }
}

/** The turn's rows: one line each, with a blank line before each round; the prompt as the
 *  turn's header with its clock times over the rounds' tracks. */
function rowsCol(frame: Frame, r: Rect, ui: Ui, st: Styles) {
  const p = ui.vm.page
  const trackW = r.columns >= 90 ? Math.max(10, Math.min(30, Math.floor(r.columns * 0.2))) : 0
  const rightW = 10
  const textW = r.columns - trackW - rightW - 3
  const trackX = r.x + textW + 2
  // From the first row fetched, but the focus always on screen.
  let start = 0
  const focus = p.focus != null ? p.focus - ui.offset : -1
  const height = (from: number, to: number) => ui.rows.slice(from, to).reduce((h: number, row: Json, k: number) => h + rowLines(row, from + k + ui.offset), 0)
  while (focus >= start && height(start, focus + 1) > r.rows && start < focus) start++
  let y = r.y
  let drawn = 0
  for (let i = start; i < ui.rows.length; i++) {
    const row = ui.rows[i]
    const index = ui.offset + i
    const h = rowLines(row, index)
    if (y + h > r.y + r.rows) break
    drawn++
    const on = index === p.focus
    if (row.kind === "round" && index > 0) y++
    if (row.kind === "prompt") {
      const hd = p.header
      put(frame, r.x, y, hd?.facts ?? row.lead, r.columns, st.muted)
      put(frame, r.x, y + 1, row.title.split("\n")[0], r.columns, on ? st.selBold : st.bold)
      said(frame, r.x, y + 2, hd?.sub ?? [], r.columns, st)
      if (row.marks?.length) chips(frame, r.x, y + 3, row.marks, textW, st)
      const axis: [number, string][] = p.axis ?? []
      if (axis.length > 1 && trackW) {
        const [first, last] = [axis[0], axis[axis.length - 1]]
        put(frame, trackX, y + 4, first[1], widthOf(first[1]), st.muted)
        right(frame, trackX, y + 4, last[1], trackW, st.muted)
      }
      y += 5
      continue
    }
    if (isRewind(row)) {
      const [head, route, first] = String(row.title).split("\n")
      const box: Rect = { x: r.x + 1, y, columns: r.columns - 2, rows: 3 }
      if (st.panel) paint(frame, box, st.panel)
      if (on) for (let k = 0; k < 3; k++) text(frame, r.x, y + k, "▌", st.selBold)
      put(frame, box.x + 1, y, `↶ ${head ?? ""}`, box.columns - 2, st.panelBold)
      // The hint about the hatching goes first when the line is short of room.
      const routeLine = widthOf(route ?? "") > box.columns - 4 ? (route ?? "").replace(/(）。).*$/, "$1") : (route ?? "")
      put(frame, box.x + 3, y + 1, routeLine, widthOf(routeLine), st.panelMuted)
      put(frame, box.x + 3, y + 2, "看那条路线 Enter", 16, st.panelBold)
      put(frame, box.x + 21, y + 2, first ?? "", Math.min(widthOf(first ?? ""), box.columns - 22), st.panelMuted)
      y += 4
      continue
    }
    if (row.kind === "reply") {
      y++
      put(frame, r.x, y++, "回复", r.columns, st.muted)
      put(frame, r.x, y++, row.title.split("\n")[0], r.columns)
      continue
    }
    if (on || row.selected) paint(frame, { x: r.x, y, columns: r.columns, rows: 1 }, st.sel)
    const base = on || row.selected ? st.sel : undefined
    if (on) text(frame, r.x, y, "▌", st.selBold)
    const indent = r.x + 1 + 2 * (row.depth ?? 0)
    let x = indent
    // Labels go after the row's words, with their room kept: the title gives way, not them.
    const marks: string[] = row.marks ?? []
    const chipsW = marks.reduce((n, m) => n + widthOf(chipText(m, st)) + 1, 0)
    const w = textW - (x - r.x) - chipsW
    const piece = (s: string, style: any) => {
      const max = w - (x - indent)
      if (!s || max <= 0) return
      const n = Math.min(widthOf(s), max)
      put(frame, x, y, s, n, style)
      x += n + 2
    }
    const fold = row.open === true ? "▾ " : row.open === false ? "▸ " : ""
    switch (row.kind) {
      case "round": {
        piece(row.lead, base ?? st.muted)
        const [title, fail] = splitFail(row.title)
        piece(fold + title, on ? st.selBold : base)
        if (fail) piece(fail, st.bad)
        break
      }
      case "step":
      case "reads":
        piece(String(row.lead).padStart(3), base ?? st.muted)
        piece(row.tag, base ?? st.muted)
        piece(row.title, base)
        if (row.detail) piece(row.detail, base ?? st.muted)
        if (row.fact) piece(row.fact, row.failed ? st.bad : (base ?? st.muted))
        break
      case "segment":
        piece(fold + row.tag, base ?? st.muted)
        piece(row.title, base)
        if (row.fact) piece(row.fact, row.failed ? st.bad : (base ?? st.muted))
        break
      case "note":
      case "thinking": {
        // Not the body (design/v4 b3-states): a small tag, the line; Enter's target on the right.
        if (row.tag) {
          const chip = st.panel ? ` ${row.tag} ` : `[${row.tag}]`
          const cw = widthOf(chip)
          put(frame, x, y, chip, cw, row.failed ? (st.panelBad ?? st.bad) : (st.panel ?? st.muted))
          x += cw + 2
        }
        piece(String(row.title ?? "").split("\n")[0], base)
        break
      }
      default:
        piece(String(row.title ?? "").split("\n")[0], base ?? st.muted)
    }
    if (marks.length) chips(frame, x, y, marks, chipsW, st)
    if (row.track && trackW) track(frame, trackX, y, trackW, row, st, on || row.selected)
    // A row with no track (a note's "在原文里看 ▸", 离开's clock times) may use the track's room.
    const rw = row.track || !row.right ? rightW : Math.max(rightW, Math.min(widthOf(row.right), rightW + trackW))
    right(frame, r.x + r.columns - rw, y, row.right ?? "", rw, base ?? st.muted)
    y++
  }
  // Fetch as many rows as there are lines: each takes at least one.
  ui.height = Math.max(1, r.rows)
  void drawn
}

/** A label as a chip (design/v4 B1 标注): its name on the panel colour, or in brackets where
 *  the terminal keeps its own colours. A note shows as 笔记; the step's pane has it whole. */
function chipText(mark: string, st: Styles): string {
  const name = mark.startsWith("笔记：") ? "笔记" : mark
  return st.panel ? ` ${name} ` : `[${name}]`
}

function chips(frame: Frame, x: number, y: number, marks: string[], max: number, st: Styles): number {
  let used = 0
  for (const m of marks) {
    const s = chipText(m, st)
    const w = widthOf(s)
    if (used + w > max) break
    put(frame, x + used, y, s, w, st.panel ?? st.muted)
    used += w + 1
  }
  return used
}

/** "… → 运行测试 ✗ 1 项失败" as its two parts. */
function splitFail(s: string): [string, string] {
  const i = s.indexOf("✗")
  return i < 0 ? [s, ""] : [s.slice(0, i).trimEnd(), s.slice(i)]
}

/** Where a round or a step is in its turn: the turn as a faint line, the round in colour on
 *  it; a step as its mark alone. */
function track(frame: Frame, x: number, y: number, w: number, row: Json, st: Styles, onSel = false) {
  const t = row.track
  const round = row.kind === "round"
  // On the selection, the marks keep its background.
  const pal = onSel ? st.pal : undefined
  const style = (k: string, faint = false) =>
    pal ? frame.styles.style({ fg: pal[k === "subagent" ? "tool" : k === "track" ? "line2" : k], bg: pal.sel }) : (faint ? st.faint : st.kind)[k]
  if (round) text(frame, x, y, "─".repeat(w), style("track", true))
  const cells: string[] = Array(w).fill("")
  for (const [k, a, b] of t.parts as [string, number, number][]) {
    const c0 = Math.min(w - 1, Math.floor(a * w))
    const c1 = Math.max(c0 + 1, Math.min(w, Math.ceil(b * w)))
    for (let c = c0; c < c1; c++) if (cells[c] !== "fail") cells[c] = k
  }
  cells.forEach((k, c) => {
    if (!k) return
    const glyph = round ? (k === "subagent" ? "▚" : "━") : "•"
    text(frame, x + c, y, glyph, style(k))
  })
}

/** The step on the right: where it is, what ran, how it ended, its output with what failed
 *  in red, the change made last before it failed, and where it is in the file. */
function paneCol(frame: Frame, r: Rect, p: Json, keys: Json, st: Styles, copied?: string) {
  const d = p.pane
  let y = r.y
  const end = r.y + r.rows
  const nav = `${d.prev != null ? "‹ 上一步" : ""}${d.next != null ? "   下一步 ›" : ""}`
  put(frame, r.x, y, d.head, r.columns - widthOf(nav) - 2, st.muted)
  right(frame, r.x, y, nav, r.columns, st.muted)
  y++
  const tw = widthOf(d.tag) + 2
  put(frame, r.x, y, d.tag, tw, st.muted)
  put(frame, r.x + tw, y++, d.title, r.columns - tw, st.bold)
  said(frame, r.x, y++, d.facts ?? [], r.columns, st)
  if (d.note) {
    put(frame, r.x, y, "笔记", 4, st.muted)
    for (const l of wrap(d.note, r.columns - 6).slice(0, 2)) put(frame, r.x + 6, y++, l, r.columns - 6)
  }
  y++
  if (d.error) {
    put(frame, r.x, y++, `读不了这一步：${d.error}`, r.columns, st.bad)
    return
  }
  const copy = copied ?? (keys.copy ? `${keys.copy} 复制` : "")
  put(frame, r.x, y, `输出 · ${d.lines} 行`, r.columns - widthOf(copy) - 2, st.muted)
  right(frame, r.x, y++, copy, r.columns, copied ? st.accent : st.muted)
  const menuY = y
  // Room for the change and the 原文 line under the output.
  const edit = d.last_edit
  const below = 2 + (edit ? 2 + Math.min(edit.lines.length, 9) : 0)
  const out = String(d.output_head ?? "").split("\n")
  if (out.length && out[out.length - 1] === "") out.pop()
  const bad = new Set<number>(d.bad ?? [])
  const room = Math.max(3, end - y - below)
  const shown = out.slice(0, room)
  if (st.panel) paint(frame, { x: r.x, y, columns: r.columns, rows: shown.length + (d.hidden_lines ? 1 : 0) }, st.panel)
  shown.forEach((l, i) => put(frame, r.x + 1, y + i, l, r.columns - 2, bad.has(i) ? st.panelBad : st.panel))
  y += shown.length
  if (out.length > shown.length || d.hidden_lines) {
    const more = out.length - shown.length + (d.hidden_lines ?? 0)
    put(frame, r.x + 1, y++, `… 还有 ${more} 行`, r.columns - 2, st.panelMuted)
  }
  if (edit && y + 3 < end) {
    y++
    const go = keys.changes ? `${keys.changes} 去改动页` : ""
    put(frame, r.x, y, `失败前最后一次改这里 · 第 ${edit.step} 步 · ${edit.path} +${edit.added} −${edit.removed}`, r.columns - widthOf(go) - 2, st.muted)
    right(frame, r.x, y++, go, r.columns, st.muted)
    const lines = (edit.lines as [string, number | null, string][]).slice(0, Math.max(0, end - y - 2))
    if (st.panel) paint(frame, { x: r.x, y, columns: r.columns, rows: lines.length }, st.panel)
    for (const [mark, n, t] of lines) {
      const style = mark === "added" ? (st.added ?? st.panel) : mark === "removed" ? (st.removed ?? st.panelMuted) : st.panel
      if (style && mark !== "same") paint(frame, { x: r.x, y, columns: r.columns, rows: 1 }, style)
      const sign = mark === "added" ? "+" : mark === "removed" ? "−" : " "
      put(frame, r.x + 1, y, `${String(n ?? "").padStart(4)} ${sign} ${t}`, r.columns - 2, style)
      y++
    }
  }
  if (y + 1 < end) {
    y++
    const open = keys.raw ? `${keys.raw} 打开` : ""
    put(frame, r.x, y, `原文 · ${d.file ?? ""} 第 ${d.raw_line ?? "-"} 行   ${open}`, r.columns, st.muted)
  }
  // The 复制 menu (design/v4 B1), under 复制 at the pane's right, over the output.
  const items: string[] | null = p.copy_menu ?? null
  if (items) {
    const foot = `按数字复制 · ${keys.copy_close ?? "Esc"} 关掉`
    const inner = Math.max(widthOf(foot), ...items.map((l, i) => widthOf(`${i + 1}  ${l}`)))
    const w = Math.min(r.columns, inner + 4)
    const lines: [string, any][] = items.length
      ? items.map((l, i) => [`${i + 1}  ${l}`, i === 0 ? st.selBold : undefined] as [string, any])
      : [["这一步没有可以复制的内容", st.muted]]
    box(frame, { x: r.x + r.columns - w, y: menuY, columns: w, rows: lines.length + 4 }, st)
    lines.forEach(([l, style], i) => put(frame, r.x + r.columns - w + 2, menuY + 1 + i, l, w - 4, style))
    put(frame, r.x + r.columns - w + 2, menuY + lines.length + 2, foot, w - 4, st.muted)
  }
}

/** The 快捷键 card (design/v4 B1): 移动 beside 看, then 记 beside 回放; keys from the key table. */
function helpCard(frame: Frame, area: Rect, h: Json, st: Styles) {
  const groups: Json[] = h.groups ?? []
  const pairs: Json[][] = []
  for (let i = 0; i < groups.length; i += 2) pairs.push(groups.slice(i, i + 2))
  const tallest = (pr: Json[]): number => {
    let n = 0
    for (const g of pr) n = Math.max(n, (g.rows as Json[]).length)
    return n
  }
  let rows = 0
  for (const pr of pairs) rows += 2 + tallest(pr)
  const w = Math.min(area.columns - 4, 100)
  const hgt = Math.min(area.rows - 2, rows + 5)
  const x = area.x + Math.floor((area.columns - w) / 2)
  const y0 = area.y + Math.max(1, Math.floor((area.rows - hgt) / 2))
  box(frame, { x, y: y0, columns: w, rows: hgt }, st)
  put(frame, x + 3, y0 + 1, "快捷键", 6, st.bold)
  right(frame, x + 3, y0 + 1, h.close ?? "", w - 6, st.muted)
  const colW = Math.floor((w - 6 - 4) / 2)
  let y = y0 + 3
  for (const pr of pairs) {
    pr.forEach((g, gi) => {
      const gx = x + 3 + gi * (colW + 4)
      if (y < y0 + hgt - 1) put(frame, gx, y, g.name, colW, st.muted)
      g.rows.forEach(([k, what]: [string, string], ri: number) => {
        const ry = y + 1 + ri
        if (ry >= y0 + hgt - 1) return
        put(frame, gx, ry, k, 12, st.bold)
        put(frame, gx + 13, ry, what, colW - 13)
      })
    })
    y += 2 + tallest(pr)
  }
}

/** A box drawn over what is under it: a line round it, blank inside. */
/** 拖进来的东西 (design/v4 b3-dialogs): what kind, which file and what it is, what happens now;
 *  one line at the foot of the page until the next key. */
function dropNote(frame: Frame, area: Rect, n: Json, st: Styles) {
  const w = Math.min(area.columns - 6, 100)
  const x = area.x + Math.floor((area.columns - w) / 2)
  const y = area.y + area.rows - 4
  for (let i = 0; i < 3; i++) text(frame, x, y + i, " ".repeat(w))
  box(frame, { x, y, columns: w, rows: 3 }, st)
  const status = n.status ?? ""
  const sw = widthOf(status)
  put(frame, x + 3, y + 1, n.kind, 10, st.bold)
  put(frame, x + 15, y + 1, `${n.name} · ${n.about}`, w - 21 - sw, st.muted)
  if (status) right(frame, x + 3, y + 1, status, w - 6, n.kind === "打不开" ? st.bad : st.base)
}

function box(frame: Frame, b: Rect, st: Styles) {
  for (let i = 0; i < b.rows; i++) {
    const edge = i === 0 ? `┌${"─".repeat(b.columns - 2)}┐` : i === b.rows - 1 ? `└${"─".repeat(b.columns - 2)}┘` : `│${" ".repeat(b.columns - 2)}│`
    text(frame, b.x, b.y + i, edge, st.muted)
  }
}

/** Where a claim's grounds are, or that it has none. */
function cites(c: Json): string {
  return c.cites?.length ? c.cites.map((x: Json) => x.label).join(" · ") : "没有依据"
}

/** The ask panel (design/v4 B1 问这条会话): the question on the panel colour, the answer claim
 *  by claim, numbered (the number goes to its first cited step); before anything is sent, what
 *  goes, how much and to whom, in a box at its foot. */
function askPanel(frame: Frame, r: Rect, a: Json, keys: Json, st: Styles) {
  let y = r.y
  const end = r.y + r.rows
  const more = (n = 1) => y + n <= end
  const again = a.kind !== "summaries" && (a.stage === "answer" || a.stage === "failed")
  const hints = `${again ? `${keys.ask ?? "a"} 再问   ` : ""}${keys.close ?? "Esc"} 关掉`
  put(frame, r.x, y, a.kind === "summaries" ? "回合摘要" : "问这条会话", r.columns - widthOf(hints) - 2, st.bold)
  right(frame, r.x, y++, hints, r.columns, st.muted)
  y++
  // At the foot: the line being typed, or the box before sending.
  let foot = end
  if (a.stage === "typing") {
    foot = end - 2
    const hint = `${keys.send ?? "Enter"} 问`
    put(frame, r.x, end - 1, `问  ${a.draft}▏`, r.columns - widthOf(hint) - 2)
    right(frame, r.x, end - 1, hint, r.columns, st.muted)
  }
  if (a.stage === "confirm") {
    const s = a.send ?? { size: "", to: "", parts: [], ok: false }
    const what = (s.parts as string[]).map((part) => part.split("：")[0]).join("、")
    const info = wrap(`${what} · ${s.size} · 发给 ${s.to}`, r.columns - 4).slice(0, 3)
    const never = `[${a.never_again ? "x" : " "}] 这个项目以后不用再问 ${keys.never ?? "x"}`
    const go = s.ok ? `返回 ${keys.send_back ?? "Esc"}   发送 ${keys.send ?? "Enter"}` : `放不进，不能发送 · 返回 ${keys.send_back ?? "Esc"}`
    const lines: [string, any][] = [["发送给模型之前", st.bold], ...info.map((l) => [l, st.muted] as [string, any])]
    // The tick and the buttons on one line where they fit, else one under the other.
    const one = widthOf(never) + widthOf(go) + 3 <= r.columns - 4
    const h = lines.length + (one ? 4 : 5)
    foot = end - h
    box(frame, { x: r.x, y: foot, columns: r.columns, rows: h }, st)
    lines.forEach(([l, style], i) => put(frame, r.x + 2, foot + 1 + i, l, r.columns - 4, style))
    const ry = foot + 1 + lines.length + 1
    put(frame, r.x + 2, ry, never, r.columns - 4)
    right(frame, r.x + 2, one ? ry : ry + 1, go, r.columns - 4, s.ok ? st.bold : st.bad)
  }
  const fits = (n = 1) => y + n <= foot
  if (a.kind !== "summaries" && a.asked) {
    const q = wrap(a.asked, r.columns - 2).slice(0, 3)
    if (st.panel) paint(frame, { x: r.x, y, columns: r.columns, rows: q.length }, st.panel)
    for (const l of q) if (fits()) put(frame, r.x + 1, y++, l, r.columns - 2, st.panel)
    y++
  } else if (a.stage === "typing" && fits()) {
    put(frame, r.x, y++, "问这条会话里发生的事。发送之前，先给你看要发什么、多少钱。", r.columns, st.muted)
  }
  if (a.stage === "waiting") {
    if (fits()) put(frame, r.x, y++, "正在等模型回答……", r.columns, st.muted)
    return
  }
  if (a.stage === "failed") {
    for (const l of wrap(a.failed ?? "出错了", r.columns)) if (fits()) put(frame, r.x, y++, l, r.columns, st.bad)
    return
  }
  if (a.stage !== "answer") return
  if (a.by && fits()) put(frame, r.x, y++, a.by, r.columns, st.muted)
  a.claims.forEach((c: Json, i: number) => {
    const lines = wrap(c.text, r.columns - 3)
    lines.forEach((l, j) => {
      if (fits()) put(frame, r.x, y++, `${j === 0 ? `${i + 1}.` : "  "} ${l}`, r.columns)
    })
    if (fits()) put(frame, r.x + 3, y++, cites(c), r.columns - 3, c.cites?.length ? st.accent : st.muted)
  })
  if (a.cost && fits()) put(frame, r.x, y++, a.cost, r.columns, st.muted)
  if (fits(2)) {
    y++
    for (const l of wrap("按数字跳到引用的那一步 · 回答是模型写的，引用的步骤是原文", r.columns)) if (fits()) put(frame, r.x, y++, l, r.columns, st.muted)
  }
}

/** How long, as the core writes it. */
function dur(ms: number): string {
  const s = Math.floor(ms / 1000)
  if (s < 60) return `${s} 秒`
  if (s < 3600) return `${Math.floor((s + 30) / 60)} 分钟`
  return `${Math.floor(s / 3600)} 小时 ${Math.floor((s % 3600) / 60)} 分`
}

/** (+added, −removed) of "+96 −21" / "新文件 +22". */
function fileLines(change: string): [number, number] {
  const num = (sign: string) => Number(change.split(/\s+/).find((w) => w.startsWith(sign))?.slice(1) ?? 0) || 0
  return [num("+"), num("−")]
}

const TIME_KIND: Record<string, [string, string]> = {
  模型: ["model", "▆"],
  跑命令: ["tool", "▆"],
  读写文件: ["tool2", "▆"],
  子代理: ["subagent", "▚"],
  等后台任务: ["bgtask", "▆"],
  等你: ["wait", "▆"],
  你离开: ["away", "▆"],
}

/** 概览 (design/v4): what came of it in one sentence and four numbers; each turn on a strip at
 *  one scale and the files changed; on the right what is worth a look and where the time went. */
function overview(frame: Frame, r: Rect, o: Json, st: Styles, flags: Json[], p: Json) {
  if (!o) return
  const end = r.y + r.rows
  const nums: Json[] = o.numbers ?? []
  const numW = 21
  const numsW = r.columns >= 120 ? nums.length * numW : 0
  put(frame, r.x, r.y, o.result, r.columns - numsW - 2, st.bold)
  put(frame, r.x, r.y + 1, o.source ?? "", r.columns - numsW - 2, st.muted)
  if (numsW) {
    nums.forEach((n, i) => {
      const x = r.x + r.columns - numsW + i * numW
      put(frame, x, r.y, n.value, numW, st.bold)
      if (n.light) put(frame, x + widthOf(n.value), r.y, n.light, numW - widthOf(n.value), st.muted)
      put(frame, x, r.y + 1, n.sub, numW - 2, st.muted)
    })
  }
  const top = r.y + 3
  const rightW = r.columns >= 150 ? Math.floor(r.columns * 0.34) : 0
  const L: Rect = { x: r.x, y: top, columns: r.columns - (rightW ? rightW + 5 : 0), rows: end - top }
  let y = top
  // 每个回合做了什么; with the model on, its summaries go under their turns.
  put(frame, L.x, y, "每个回合做了什么", L.columns, st.muted)
  if (p.llm) {
    const note = "回合摘要放在这一行下面；没生成的不占地方"
    put(frame, L.x + 18, y, note, L.columns - 36, st.muted)
    right(frame, L.x, y, "让模型写摘要 s", L.columns, st.muted)
  }
  y += 2
  const sizeW = 16
  const trackW = Math.max(10, Math.min(48, Math.floor(L.columns * 0.34)))
  const titleW = L.columns - trackW - sizeW - 7
  for (const t of o.turns ?? []) {
    if (y + 2 > end - 3) break
    put(frame, L.x, y, String(t.turn).padEnd(3), 3, st.muted)
    put(frame, L.x + 4, y, t.title, titleW, undefined)
    const parts: [string, number, number][] = o.tracks?.[String(t.turn)] ?? []
    const tx = L.x + 4 + titleW + 2
    const cells: string[] = Array(trackW).fill("")
    for (const [k, a, b] of parts) {
      const c0 = Math.min(trackW - 1, Math.floor(a * trackW))
      const c1 = Math.max(c0 + 1, Math.min(trackW, Math.ceil(b * trackW)))
      for (let c = c0; c < c1; c++) if (cells[c] !== "fail") cells[c] = k
    }
    cells.forEach((k, c) => k && text(frame, tx + c, y, k === "subagent" ? "▚" : "▆", st.kind[k]))
    right(frame, L.x + L.columns - sizeW, y, t.size, sizeW, st.muted)
    let x = L.x + 4
    if (t.tag) {
      put(frame, x, y + 1, t.tag, titleW, st.bad)
      x += widthOf(t.tag) + 2
    }
    put(frame, x, y + 1, t.outcome, titleW - (x - L.x - 4), st.muted)
    if (t.summary && y + 3 < end - 3) {
      // Two lines at most; the step numbers go with the last.
      put(frame, L.x + 4, y + 2, "模型写的 ·", 10, st.muted)
      const lines = wrap(`${t.summary.text}${t.summary.cites}`, L.columns - 15).slice(0, y + 4 < end - 3 ? 2 : 1)
      for (const line of lines) put(frame, L.x + 15, y++ + 2, line, L.columns - 15, undefined)
    }
    y += 3
  }
  // 改了哪些文件.
  if (o.files?.length && y + 2 < end) {
    put(frame, L.x, y++, `改了哪些文件 · +${o.lines_added} −${o.lines_removed}`, L.columns, st.muted)
    y++
    const two = L.columns >= 100
    const colW = two ? Math.floor((L.columns - 4) / 2) : L.columns
    const most = Math.max(1, ...o.files.map((f: Json) => fileLines(f.change).reduce((a, b) => a + b, 0)))
    const barW = 14
    const per = two ? Math.ceil(o.files.length / 2) : o.files.length
    o.files.forEach((f: Json, i: number) => {
      const col = two ? Math.floor(i / per) : 0
      const fy = y + (i % per)
      if (fy >= end) return
      const x = L.x + col * (colW + 4)
      const [add, del] = fileLines(f.change)
      const na = Math.round((barW * add) / most)
      const nd = Math.round((barW * del) / most)
      put(frame, x, fy, f.path, colW - barW - 14, undefined)
      const bx = x + colW - barW - 12
      if (na) text(frame, bx, fy, "━".repeat(na), st.kind.ink)
      if (nd) text(frame, bx + na, fy, "━".repeat(nd), st.kind.light)
      right(frame, x, fy, f.change, colW, st.muted)
    })
    y += per + 1
  }
  // On the right, or under it on a narrow terminal: 值得看的地方, 规则检测到的, 模型写的摘要,
  // 时间花在哪.
  const R: Rect = rightW ? { x: r.x + r.columns - rightW, y: top, columns: rightW, rows: end - top } : { ...L, y, rows: end - y }
  y = R.y
  if (o.moments?.length) {
    put(frame, R.x, y++, "值得看的地方", R.columns, st.muted)
    y++
    for (const m of o.moments) {
      if (y >= end - 6) break
      const lw = widthOf(m.label) + 2
      put(frame, R.x, y, m.label, lw, m.minor ? st.muted : st.bad)
      put(frame, R.x + lw, y, m.detail, R.columns - lw - widthOf(m.at) - 2, undefined)
      right(frame, R.x, y++, m.at, R.columns, st.muted)
    }
    y++
  }
  if (flags.length && y + 3 < end) {
    put(frame, R.x, y++, "规则检测到的", R.columns, st.muted)
    y++
    for (const f of flags) {
      if (y >= end - 6) break
      put(frame, R.x, y, f.detail ? `${f.title}：${f.detail}` : f.title, R.columns - widthOf(f.at ?? "") - 2, undefined)
      right(frame, R.x, y++, f.at ?? "", R.columns, st.muted)
    }
    y++
  }
  const sum = p.summaries
  if (sum?.claims?.length && y + 3 < end) {
    put(frame, R.x, y, "模型写的摘要", R.columns, st.muted)
    right(frame, R.x, y++, sum.by, R.columns, st.muted)
    for (const c of sum.claims) {
      if (y >= end - 6) break
      put(frame, R.x, y, c.text, R.columns - 12, undefined)
      right(frame, R.x, y++, cites(c), R.columns, c.cites?.length ? st.accent : st.muted)
    }
    y++
  }
  // In the strip's order: the model, the tools, then waiting and away.
  const order = ["模型", "跑命令", "读写文件", "子代理", "其他", "等后台任务", "等你", "你离开"]
  const rank = (l: string) => (order.indexOf(l) + 10) % 10
  const time: Json[] = [...(o.time ?? [])].sort((a: Json, b: Json) => rank(a.label) - rank(b.label))
  const total = o.time_total_ms ?? 0
  if (time.length && total > 0 && y + 3 < end) {
    put(frame, R.x, y, "时间花在哪", R.columns, st.muted)
    put(frame, R.x + 12, y++, `共 ${dur(total)}`, R.columns - 12, st.muted)
    y++
    let x = 0
    for (const t of time) {
      const n = Math.round((R.columns * t.ms) / total)
      const [k, glyph] = TIME_KIND[t.label] ?? ["wait", "▆"]
      if (n > 0) text(frame, R.x + x, y, glyph.repeat(Math.min(n, R.columns - x)), st.kind[k])
      x += n
    }
    y += 2
    for (const t of time) {
      if (y >= end) break
      const [k, glyph] = TIME_KIND[t.label] ?? ["wait", "▆"]
      text(frame, R.x, y, glyph, st.kind[k])
      put(frame, R.x + 2, y, t.label, 12, undefined)
      right(frame, R.x, y++, `${dur(t.ms)}   ${String(Math.round((100 * t.ms) / total)).padStart(3)}%`, R.columns, st.muted)
    }
  }
}
