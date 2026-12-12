import { spawn } from "node:child_process"
// Simulates a TUI talking to a sidecar daemon via newline-delimited JSON-RPC over stdio.
const child = spawn("python3", ["-I", "-u", "-c", "import sys,json\nfor l in sys.stdin:\n  d=json.loads(l); print(json.dumps({'id':d['id'],'result':d['n']*2}), flush=True)"], { stdio: ["pipe", "pipe", "inherit"] })
let buf = ""
let got = 0
const t0 = Date.now()
child.stdout!.on("data", (chunk: any) => {
  buf += chunk.toString()
  let i: number
  while ((i = buf.indexOf("\n")) >= 0) {
    const line = buf.slice(0, i); buf = buf.slice(i + 1)
    const msg = JSON.parse(line)
    got++
    if (got === 1000) {
      console.log("spawn ok: 1000 round-trips in", Date.now() - t0, "ms, last=", msg.result)
      child.stdin!.end()
    }
  }
})
for (let k = 0; k < 1000; k++) child.stdin!.write(JSON.stringify({ id: k, n: k }) + "\n")
child.on("exit", (code: number | null) => console.log("child exit", code))
