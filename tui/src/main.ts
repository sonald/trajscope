// `tscope-tui [--data DIR]`: TrajScope in the terminal. Starts `tscope serve --stdio` (the
// binary from TSCOPE_BIN, else `tscope` on the PATH) and draws what it says.
import { runApp } from "tui"
import { createApp } from "./app.ts"
import { binary, Rpc } from "./rpc.ts"

const args = process.argv.slice(2)
const core = new Rpc(binary(), args)
let redraw = () => {}
const { app } = createApp(core, () => redraw())
const running = runApp(app)
redraw = running.redraw
running.done().then((code) => {
  core.close()
  process.exit(code)
})
