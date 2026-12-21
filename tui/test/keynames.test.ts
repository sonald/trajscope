// The desktop app and the terminal app name every key the same (shared/keys.toml): the table
// in tests/keys/names.json is checked here from the bytes a terminal sends, and in
// crates/tscope-gpui/tests/keynames.rs from GPUI's keystrokes.
import assert from "node:assert/strict"
import { readFileSync } from "node:fs"
import { join } from "node:path"
import { test } from "node:test"
import { createKeyReader } from "tui"
import { keyName } from "../src/app.ts"

const table = JSON.parse(readFileSync(join(import.meta.dirname, "..", "..", "tests", "keys", "names.json"), "utf8"))

test("the terminal names keys as the desktop app does", () => {
  for (const row of table) {
    const r = createKeyReader()
    const keys = [...r.read(row.bytes), ...r.flush()]
    assert.ok(keys.length >= 1, `${JSON.stringify(row.bytes)} gave no key`)
    assert.equal(keyName(keys[0]) ?? null, row.name, JSON.stringify(row))
  }
})
