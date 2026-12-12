import { spawn } from "node:child_process"
import { createTestApp, text, type Frame } from "tui"
let reply = "waiting"
const child = spawn("python3", ["-I", "-u", "-c", "import sys\nfor l in sys.stdin: print('rows:'+l.strip(), flush=True)"], { stdio: ["pipe", "pipe", "inherit"] })
child.stdout!.on("data", (c: Buffer) => { reply = c.toString().trim(); child.stdin!.end() })
child.stdin!.write("42\n")
child.on("exit", () => {
  const app = createTestApp({ view: (frame: Frame) => { text(frame, 0, 0, `daemon said ${reply}`) } })
  app.settle()
  console.log(app.screen()[0].trimEnd())
})
