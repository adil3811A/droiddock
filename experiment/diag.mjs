// Which kinds of video does the web view of this system really play?
import { spawn, execSync } from "node:child_process";
import { createServer } from "node:http";
import { readFileSync, readdirSync } from "node:fs";
const sleep = (ms) => new Promise((d) => setTimeout(d, ms));
const clips = readdirSync("/clips").filter((f) => !f.endsWith(".json"));
createServer((q, a) => {
  if (q.url === "/") { a.setHeader("content-type", "text/html"); return a.end("<title>x</title>"); }
  a.end(readFileSync("/clips" + q.url));
}).listen(8123, "127.0.0.1");
const binary = execSync("ls /usr/libexec/webkit2gtk-4.1/MiniBrowser /usr/lib*/webkit2gtk-4.1/MiniBrowser /usr/libexec/webkitgtk-6.0/MiniBrowser 2>/dev/null | head -1").toString().trim();
console.log("browser", binary);
const d = spawn("WebKitWebDriver", ["--port=4777"], { stdio: "inherit" });
await sleep(1000);
const call = async (m, p, b) => { const r = await fetch("http://127.0.0.1:4777" + p, { method: m, body: b && JSON.stringify(b) }); const { value } = await r.json(); if (!r.ok) throw new Error(JSON.stringify(value)); return value; };
const s = await call("POST", "/session", { capabilities: { alwaysMatch: { "webkitgtk:browserOptions": { binary, args: ["--automation"] } } } });
const at = `/session/${s.sessionId}`;
await call("POST", `${at}/url`, { url: "http://127.0.0.1:8123/" });
await call("POST", `${at}/timeouts`, { script: 60000 });
console.log(await call("POST", `${at}/execute/sync`, { script: "return navigator.userAgent + ' ' + typeof VideoDecoder", args: [] }));
const script = `
const [file, hw, done] = arguments;
(async () => {
  const out = { file, hw };
  const data = new Uint8Array(await (await fetch("/" + file)).arrayBuffer());
  const view = new DataView(data.buffer);
  let chunks = [], codec;
  if (file.endsWith(".ivf")) {
    codec = "vp8";
    for (let p = 32; p < data.length;) { const n = view.getUint32(p, true); const f = data.slice(p + 12, p + 12 + n); chunks.push([!(f[0] & 1), f]); p += 12 + n; }
  } else {
    const starts = []; for (let i = 0; i + 3 < data.length; i++) if (!data[i] && !data[i+1] && data[i+2] === 1) { starts.push(i); i += 2; }
    let head = [], cur = null;
    const at = (i) => data.slice(starts[i], starts[i+1] ?? data.length);
    for (let i = 0; i < starts.length; i++) { const u = at(i), k = u[3] & 31;
      const b = [0, ...u];
      if (k === 7) { head = b; codec = "avc1." + [...u.slice(4, 7)].map((x) => x.toString(16).padStart(2, "0")).join(""); }
      else if (k === 8) head = [...head, ...b];
      else if (k === 5) chunks.push([true, new Uint8Array([...head, ...b])]);
      else if (k === 1) chunks.push([false, new Uint8Array(b)]); }
  }
  out.codec = codec; out.sent = chunks.length;
  const config = { codec, optimizeForLatency: true, ...(hw ? { hardwareAcceleration: hw } : {}) };
  try { out.supported = (await VideoDecoder.isConfigSupported(config)).supported; } catch (e) { out.supported = String(e); }
  let frames = 0, error = "", first, t = performance.now();
  try {
    const d = new VideoDecoder({ output: (f) => { frames++; first ??= Math.round(performance.now() - t) + "ms " + f.displayWidth + "x" + f.displayHeight + " " + f.format;
      if (frames === 1) { try { const c = new OffscreenCanvas(8, 8), x = c.getContext("2d"); x.drawImage(f, 0, 0, 8, 8); out.pixel = [...x.getImageData(4, 4, 1, 1).data].join(","); } catch (e) { out.pixel = String(e); } } f.close(); }, error: (e) => { error ||= e.name + ": " + e.message; } });
    d.configure(config);
    chunks.forEach(([key, b], i) => { if (d.state === "configured") d.decode(new EncodedVideoChunk({ type: key ? "key" : "delta", timestamp: i * 33333, data: b })); });
    await Promise.race([new Promise((r) => setTimeout(r, 4000)), (async () => { while (frames < chunks.length && !error) await new Promise((r) => setTimeout(r, 30)); })()]);
    out.beforeFlush = frames;
    if (d.state === "configured") await Promise.race([d.flush().catch((e) => { error ||= "flush " + e; }), new Promise((r) => setTimeout(r, 4000))]);
  } catch (e) { error ||= "thrown " + e; }
  Object.assign(out, { frames, first, error });
  done(out);
})().catch((e) => done({ file, broke: String(e) }));`;
for (const file of clips) for (const hw of ["", "prefer-software"]) {
  try { console.log(JSON.stringify(await call("POST", `${at}/execute/async`, { script, args: [file, hw] }))); }
  catch (e) { console.log(file, hw, "BROKE", String(e).slice(0, 300)); }
}
d.kill(); process.exit(0);
