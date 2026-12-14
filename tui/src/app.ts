// The terminal app (05 M4-2/M4-3): it keeps nothing of its own but the view model the core
// last sent and, in the reader, the rows on screen. Keys and typed text go to the core; each
// answer is drawn.
import { type AppOptions, type Frame, type Key } from "tui"
import { draw } from "./pages.ts"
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
  error?: string
}

/** A key as the core names it: `j`, `G`, `enter`, `shift+tab`. */
export function keyName(key: Key): string | undefined {
  if (key.name === "char") return key.text
  if (key.name === "tab" && key.shift) return "shift+tab"
  return key.name
}

/** Whether typed text goes to a text box now: the search page, the stats query, the reader's
 *  search. */
function typing(vm: Json): boolean {
  if (!vm) return false
  if (vm.screen === "sessions") return true
  if (vm.screen === "stats") return !!vm.editing
  if (vm.screen === "reader") return !!vm.page?.search?.on
  return false
}

export function createApp(core: Backend, redraw: () => void = () => {}) {
  const ui: Ui = { vm: null, offset: 0, rows: [], total: 0, height: 20 }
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

  const settle = async (vm: Json) => {
    const was = ui.vm
    ui.vm = vm
    ui.error = undefined
    if (was?.screen !== vm.screen || was?.page?.title !== vm.page?.title || was?.page?.turn !== vm.page?.turn) {
      ui.offset = 0
    }
    await fetchRows()
  }

  run(async () => settle(await core.call("state")))

  const app: AppOptions = {
    view(frame: Frame) {
      draw(frame, ui)
    },
    keys(key: Key) {
      const name = keyName(key)
      if (!name) return false
      if (key.ctrl && name === "c") return false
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
    /** Settles when every request sent so far has its answer (tests). */
    idle: async () => {
      while (pending > 0) await queue
    },
    open: (path: string) => run(async () => settle((await core.call("open", { path })).state)),
  }
}
