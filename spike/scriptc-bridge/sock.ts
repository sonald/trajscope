import { createConnection } from "node:net"
const path = process.argv[2]
const s = createConnection(path)
s.on("connect", () => { s.write("ping\n") })
s.on("data", (d: any) => { console.log("socket ok:", d.toString().trim()); s.end() })
s.on("error", (e: any) => console.log("socket error", String(e)))
