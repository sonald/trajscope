// P0-5 (moved to M4): a 6000-item list whose items are 1–4 rows high, drawn a window at a
// time in a ScrollArea: the reader's long turn in a terminal.
import { type AppOptions, type Frame, type Key, matchesShortcut, ScrollArea, split, text, truncate } from "tui"

export const N = 6000

// Heights from a fixed sequence, so a test knows them.
export const heights = Array.from({ length: N }, (_, i) => 1 + ((i * 7919) % 4))
// starts[i]: the row item i begins on; starts[N]: all rows.
export const starts = new Int32Array(N + 1)
for (let i = 0; i < N; i++) starts[i + 1] = starts[i] + heights[i]

/** The item on row `row`: the last start at or before it. */
export function itemAt(row: number): number {
  let lo = 0
  let hi = N - 1
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1
    if (starts[mid] <= row) lo = mid
    else hi = mid - 1
  }
  return lo
}

export function app(): AppOptions & { state: { selected: number; offset: number } } {
  const state = { selected: 0, offset: 0 }
  let rows = 20
  const keep = () => {
    // Keep the selected item in view.
    const top = starts[state.selected]
    const bottom = starts[state.selected + 1]
    if (top < state.offset) state.offset = top
    else if (bottom > state.offset + rows) state.offset = bottom - rows
  }
  return {
    state,
    view(frame: Frame) {
      const [body, footer] = split(frame.rect, "rows", [-1, 1])
      rows = body.rows
      const sel = frame.styles.style({ inverse: true })
      ScrollArea.Root(
        frame,
        { id: "turn", label: "Turn", focusable: false, total: starts[N], offset: state.offset, onOffsetChange: (o) => (state.offset = o) },
        (area) => {
          ScrollArea.Viewport(area, body, (viewport) => {
            const { x, y, rows: h, columns } = viewport.rect
            const offset = viewport.api.offset()
            let i = itemAt(offset)
            for (let row = 0; row < h && i < N; i++) {
              for (let k = starts[i] < offset ? offset - starts[i] : 0; k < heights[i] && row < h; k++, row++) {
                const line = k === 0 ? `${i + 1}. step ${i + 1} (${heights[i]} rows)` : `   detail ${k} of step ${i + 1}`
                text(frame, x, y + row, truncate(line, columns), i === state.selected ? sel : undefined)
              }
            }
          })
        },
      )
      text(frame, 0, footer.y, `item ${state.selected + 1} / ${N} · row ${state.offset} / ${starts[N]}`, frame.theme.muted)
    },
    keys(key: Key) {
      const is = (...s: string[]) => s.some((x) => matchesShortcut(key, x))
      if (is("j", "down")) state.selected = Math.min(N - 1, state.selected + 1)
      else if (is("k", "up")) state.selected = Math.max(0, state.selected - 1)
      else if (is("end")) state.selected = N - 1
      else if (is("home")) state.selected = 0
      else return false
      keep()
      return true
    },
  }
}
