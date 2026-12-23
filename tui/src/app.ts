// The terminal app (05 M4-2/M4-3): it keeps nothing of its own but the view model the core
// last sent and, in the reader, the rows on screen. Keys and typed text go to the core; each
// answer is drawn.
import { type AppOptions, type ColorDepth, colorDepthOf, type Frame, type Key } from "tui"
import { draw, homeLeft, sessionsPreview } from "./pages.ts"
import type { Backend, Json } from "./rpc.ts"

export interface Ui {
  /** The last state: `{screen, cursor, notice, editing, page}`. */
  vm: Json
  /** The reader's rows on screen: the first one's index, and the rows. */
  offset: number
  rows: Json[]
  total: number
  /** Rows the reader's body had when last drawn. */
  height: number
  /** The reader's session strip, laid out for `stripCols` columns; the width last drawn. */
  strip?: Json
  stripCols?: number
  /** 会话's list: the row at its top, kept between frames so it scrolls only when it must. */
  listTop?: number
  /** The search results' first line shown. */
  foundTop?: number
  /** 审查's first row shown. */
  reviewTop?: number
  /** The 原文 page's lines on screen, `{from, rows, column}`. */
  raw?: Json
  /** The 原文 page's list rows and column cells, as last drawn. */
  rawSize?: [number, number]
  columns?: number
  error?: string
  /** How many colours the terminal shows: a theme is used at 256 and true colour only. */
  colors: ColorDepth
  /** The 复制 menu's last pick put on the clipboard (its number), and what to say until the next key. */
  copiedN?: number
  copiedNote?: string
}

/** A key as the core names it: `j`, `G`, `enter`, `shift+tab`, `space`, `ctrl+e` — the same
 *  names the desktop app gives (shared/keys.toml). Chords the desktop app leaves to the system
 *  (Alt with anything, Ctrl with a key that is not a letter) are not keys here either. */
export function keyName(key: Key): string | undefined {
  if (key.alt) return undefined
  if (key.name === "char" && key.ctrl) return `ctrl+${key.base}`
  if (key.ctrl) return undefined
  if (key.name === "char" && key.text === " ") return "space"
  if (key.name === "char") return key.text
  if (key.name === "tab" && key.shift) return "shift+tab"
  return key.name
}

/** Whether typed text goes to a text box now: the search page, the stats query, the reader's
 *  search, its note box, the 用一句话问 box. */
function typing(vm: Json): boolean {
  if (!vm || vm.export) return false
  if (vm.tql_ask) return vm.tql_ask.stage === "typing"
  if (vm.hub_open) return !!vm.hub_open.typing
  // On 会话 letters are the search, except in a filter's open menu (j/k, space).
  if (vm.screen === "sessions") return vm.page?.filters?.menu == null && !vm.help_card
  if (vm.screen === "stats") return !!vm.editing
  if (vm.screen === "review") return !!vm.editing || !!vm.page?.note
  if (vm.screen === "reader") return !!vm.page?.search?.on || !!vm.page?.note || vm.page?.ask?.stage === "typing"
  if (vm.screen === "judges") return vm.page?.new?.step === "question"
  if (vm.screen === "settings") return !!vm.page?.edit || vm.page?.center?.stage === "search"
  if (vm.screen === "first") return vm.page?.path != null
  return false
}

/** How often the state is asked for while the core is waiting on a model. */
const POLL_MS = 250

export function createApp(core: Backend, redraw: () => void = () => {}, colors: ColorDepth = colorDepthOf(process.env)) {
  const ui: Ui = { vm: null, offset: 0, rows: [], total: 0, height: 20, colors }
  let queue: Promise<void> = Promise.resolve()
  let pending = 0

  // One request after another, in the order the keys came.
  const run = (f: () => Promise<void>) => {
    pending++
    queue = queue
      .then(f)
      .catch((e: Error) => {
        ui.error = e.message
      })
      .finally(() => {
        pending--
        redraw()
      })
  }

  // The reader's rows around the focus.
  const fetchRows = async () => {
    if (ui.vm?.screen !== "reader" || ui.vm.page?.page !== "convo") return
    const focus: number | null = ui.vm.page.focus
    const h = Math.max(1, ui.height)
    if (focus != null) {
      if (focus < ui.offset) ui.offset = focus
      else if (focus >= ui.offset + h) ui.offset = focus - h + 1
    }
    const total: number = ui.vm.page.rows ?? 0
    ui.offset = Math.max(0, Math.min(ui.offset, Math.max(0, total - h)))
    const r = await core.call("rows", { from: ui.offset, count: Math.min(100, h) })
    ui.rows = r.rows
    ui.total = r.total
  }

  // The 原文 page's lines around the picked one, and the whole file as a column.
  const fetchRaw = async () => {
    const c = ui.vm?.page?.content
    if (ui.vm?.screen !== "reader" || ui.vm.page?.page !== "raw" || !c?.total) {
      ui.raw = undefined
      return
    }
    // As many as the page last drew; before that, a guess from the conversation's height.
    const [h, cells] = ui.rawSize ?? [Math.max(1, Math.floor((ui.height - 2) / 2)), Math.max(3, ui.height - 1)]
    rawAsked = `${h}x${cells}`
    const line: number = c.line ?? 1
    let from: number = ui.raw?.from ?? 1
    if (line < from || line >= from + h) from = Math.max(1, line - Math.floor(h / 2))
    from = Math.max(1, Math.min(from, c.total - h + 1))
    ui.raw = await core.call("raw_rows", { from, count: h, cells })
  }
  let rawAsked = ""

  // The session strip at the terminal's width (design/v4): asked for again when it changes.
  const fetchStrip = async () => {
    const screen = ui.vm?.screen
    const columns = ui.columns ?? 120
    const page = ui.vm?.page
    const preview = (screen === "sessions" || screen === "review") && !!(page?.preview || page?.hit) && sessionsPreview(columns) > 0
    if (screen !== "reader" && !(screen === "home" && ui.vm?.page?.resume) && !preview) {
      // Nothing to ask for: noted as asked at this width, or view() would ask again forever.
      ui.strip = undefined
      ui.stripCols = columns
      return
    }
    // 主页: 接着看's strip, as wide as the left column.
    // 会话: the preview's, as wide as its column.
    const width = screen === "home" ? homeLeft(columns - 4) : screen === "sessions" || screen === "review" ? sessionsPreview(columns) : columns - 2
    ui.strip = await core.call("strip", { columns: Math.max(10, width) })
    ui.stripCols = columns
  }
  let stripAsked = false

  // While a model request runs in the core, ask for the state now and then until it is done.
  let polling: ReturnType<typeof setTimeout> | undefined
  // A playing 回放 is moved on by the core between these asks too.
  // A session being written is asked about once a second: the core reads what was appended.
  const poll = (vm: Json) => {
    const live = vm?.screen === "reader" && !!vm?.page?.live
    if (!(vm?.busy || vm?.page?.replay?.playing || live) || polling) return
    polling = setTimeout(
      () => {
        polling = undefined
        run(async () => settle(await core.call("state")))
      },
      vm?.busy || vm?.page?.replay?.playing ? POLL_MS : 1000,
    )
  }

  const settle = async (vm: Json) => {
    const was = ui.vm
    ui.vm = vm
    ui.error = undefined
    if (was?.screen !== vm.screen || was?.page?.title !== vm.page?.title || was?.page?.turn !== vm.page?.turn) {
      ui.offset = 0
    }
    await fetchRows()
    await fetchRaw()
    await fetchStrip()
    poll(vm)
  }

  run(async () => settle(await core.call("state")))

  const app: AppOptions = {
    view(frame: Frame) {
      ui.columns = frame.rect.columns
      const strips = ui.vm?.screen === "reader" || ui.vm?.screen === "home" || ui.vm?.screen === "sessions" || ui.vm?.screen === "review"
      if (strips && ui.stripCols !== ui.columns && !stripAsked) {
        stripAsked = true
        run(async () => {
          await fetchStrip()
          stripAsked = false
        })
      }
      // What the 复制 menu picked goes on the clipboard through the terminal (OSC 52), once.
      const c = ui.vm?.page?.copied
      if (c && c.n !== ui.copiedN) {
        ui.copiedN = c.n
        frame.copy(c.text)
        ui.copiedNote = `已复制：${c.label}`
      }
      draw(frame, ui)
      // The 原文 page drawn at another size than its lines were asked for: ask again.
      if (ui.vm?.page?.page === "raw" && ui.rawSize && `${ui.rawSize[0]}x${ui.rawSize[1]}` !== rawAsked) {
        rawAsked = `${ui.rawSize[0]}x${ui.rawSize[1]}`
        run(fetchRaw)
      }
    },
    keys(key: Key) {
      // A file dropped on the terminal arrives as its path, pasted (06 M6-10): opened by what is
      // in it. Pasted while typing, it is typed.
      if (key.name === "paste") {
        const text = key.text ?? ""
        if (!text.trim()) return true
        run(async () => {
          const r = typing(ui.vm) ? await core.call("type", { text: text.replace(/\r?\n/g, " ") }) : await core.call("drop", { text })
          await settle(r.state)
        })
        return true
      }
      const name = keyName(key)
      if (!name) return false
      if (name === "ctrl+c") return false
      ui.copiedNote = undefined
      const text = typing(ui.vm) && key.name === "char" && !key.ctrl
      run(async () => {
        const r = text ? await core.call("type", { text: key.text }) : await core.call("key", { key: name })
        await settle(r.state)
      })
      return true
    },
  }
  return {
    app,
    ui,
    /** Settles when every request sent so far has its answer, and no model request is still
     *  running in the core (tests). A playing replay does not hold it. */
    idle: async () => {
      while (pending > 0 || (polling && ui.vm?.busy)) {
        if (pending > 0) await queue
        else await new Promise((r) => setTimeout(r, POLL_MS))
      }
    },
    /** Stop asking for the state (when closing). */
    stop: () => {
      if (polling) clearTimeout(polling)
      polling = undefined
    },
    open: (path: string) => run(async () => settle((await core.call("open", { path })).state)),
  }
}
