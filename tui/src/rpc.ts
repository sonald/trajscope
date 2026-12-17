// The core in a child process: `tscope serve --stdio`, JSON-RPC 2.0, one message per line
// (02 §7.2). Requests go one at a time; each answer resolves its request.
import { type ChildProcess, spawn } from "node:child_process"

export type Json = any

export interface Backend {
  call(method: string, params?: Json): Promise<Json>
  close(): void
}

/** The tscope binary: `TSCOPE_BIN`, else `tscope` on the PATH. */
export function binary(): string {
  return process.env.TSCOPE_BIN || "tscope"
}

export class Rpc implements Backend {
  private child: ChildProcess
  private buf = ""
  private next = 1
  private waiting = new Map<number, { ok: (v: Json) => void; fail: (e: Error) => void }>()

  constructor(bin: string, args: string[], env?: Record<string, string | undefined>) {
    this.child = spawn(bin, ["serve", "--stdio", ...args], { stdio: ["pipe", "pipe", "inherit"], env: env ?? process.env })
    this.child.stdout!.setEncoding("utf8")
    this.child.stdout!.on("data", (chunk: string) => {
      this.buf += chunk
      let i: number
      while ((i = this.buf.indexOf("\n")) >= 0) {
        const line = this.buf.slice(0, i)
        this.buf = this.buf.slice(i + 1)
        if (!line.trim()) continue
        const msg = JSON.parse(line)
        const w = this.waiting.get(msg.id)
        if (!w) continue
        this.waiting.delete(msg.id)
        if (msg.error) w.fail(new Error(msg.error.message))
        else w.ok(msg.result)
      }
    })
    this.child.on("exit", () => {
      for (const w of this.waiting.values()) w.fail(new Error("tscope serve 退出了"))
      this.waiting.clear()
    })
  }

  call(method: string, params?: Json): Promise<Json> {
    const id = this.next++
    return new Promise((ok, fail) => {
      this.waiting.set(id, { ok, fail })
      this.child.stdin!.write(JSON.stringify({ jsonrpc: "2.0", id, method, params: params ?? null }) + "\n")
    })
  }

  close() {
    this.child.stdin!.end()
  }
}
