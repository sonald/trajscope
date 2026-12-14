import assert from "node:assert/strict"
import { createTestApp } from "tui"
import { app, itemAt, N, starts } from "./view.ts"

// Rows to items.
assert.equal(itemAt(0), 0)
assert.equal(itemAt(starts[100]), 100)
assert.equal(itemAt(starts[100] + 1), starts[101] - starts[100] > 1 ? 100 : 101)
assert.equal(itemAt(starts[N] - 1), N - 1)

const a = app()
const t = createTestApp({ ...a, columns: 60, rows: 12 })
t.settle()
assert.match(t.screen()[0], /^1\. step 1/)
for (let i = 0; i < 30; i++) t.press("j")
t.settle()
assert.equal(a.state.selected, 30)
// The selected item is on screen.
assert.ok(t.screen().some((l) => l.startsWith("31. step 31")), t.screen().join("\n"))
t.press("end")
t.settle()
assert.equal(a.state.selected, N - 1)
assert.ok(t.screen().some((l) => l.startsWith(`${N}. step ${N}`)))
assert.match(t.screen().at(-1) ?? "", new RegExp(`item ${N} / ${N}`))
// Time to draw a frame at the end of the list, the slowest part to look up.
const t0 = performance.now()
for (let i = 0; i < 200; i++) {
  t.press(i % 2 ? "k" : "j")
  t.settle()
}
const per = (performance.now() - t0) / 200
console.log(`ok: ${N} items, ${starts[N]} rows; a key and its frame ${per.toFixed(2)} ms`)
