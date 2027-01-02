// Opens the real app against a pretend phone and lets a script use it.
// Needs Linux with WebKitWebDriver. Used by the screenshots and app tests.
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
export const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

/** Some of Google's Android tools, as on a computer with Android Studio that
 * never had an emulator. */
export function addSomeTools(home) {
  const tools = join(home, "Android/Sdk/platform-tools");
  mkdirSync(tools, { recursive: true });
  writeFileSync(join(tools, "source.properties"), "Pkg.Revision=36.0.0\n");
  writeFileSync(join(tools, "adb"), "");
}

export async function open({
  video,
  size = "540x1200",
  fps = "30",
  settings = {},
  phones = [],
  fake = true,
  env = {},
  ports = 0,
  prepare,
  still = false,
} = {}) {
  const build = process.env.DROIDDOCK_BUILD ?? "debug";
  const home = mkdtempSync(join(tmpdir(), "droiddock-"));
  const config = join(home, ".config/droiddock");
  mkdirSync(config, { recursive: true });
  mkdirSync(join(home, "run"), { mode: 0o700 });
  writeFileSync(join(config, "droiddock.json"), JSON.stringify({ settings, phones }));
  prepare?.(home);
  const adbPort = String(5600 + ports);
  const driverPort = 4600 + ports;
  const children = [];
  const start = (program, args, extra = {}) => {
    const child = spawn(program, args, {
      stdio: process.env.VERBOSE ? "inherit" : "ignore",
      detached: true,
      env: { ...process.env, ...extra },
    });
    children.push(child);
    return child;
  };
  if (fake) {
    start(
      join(root, "target/debug/droiddock-fake-device"),
      [adbPort, ...(video ? [video, size, fps] : []), ...(still ? ["still"] : [])],
      { FAKE_STREAMS_FILE: join(home, "streams") },
    );
    await sleep(300);
  }
  start("WebKitWebDriver", [`--port=${driverPort}`], {
    HOME: home,
    XDG_CONFIG_HOME: join(home, ".config"),
    XDG_RUNTIME_DIR: join(home, "run"),
    ANDROID_ADB_SERVER_PORT: adbPort,
    TAURI_AUTOMATION: "true",
    TAURI_WEBVIEW_AUTOMATION: "true",
    NO_AT_BRIDGE: "1",
    ...env,
  });
  await sleep(500);
  const call = async (method, path, body) => {
    const answer = await fetch(`http://127.0.0.1:${driverPort}${path}`, {
      method,
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const { value } = await answer.json();
    if (!answer.ok) throw new Error(`${value.error}: ${value.message}`);
    return value;
  };
  const session = await call("POST", "/session", {
    capabilities: {
      alwaysMatch: { "webkitgtk:browserOptions": { binary: join(root, `target/${build}/droiddock`), args: [] } },
    },
  });
  const at = `/session/${session.sessionId}`;
  const run = (script, ...args) => call("POST", `${at}/execute/sync`, { script, args });
  const app = {
    home,
    run,
    /** Waits until a script returns something true. */
    async until(script, seconds = 15) {
      for (const end = Date.now() + seconds * 1000; Date.now() < end; await sleep(100)) {
        const value = await run(`return ${script}`);
        if (value) return value;
      }
      throw new Error(`Not true in time: ${script}\n${await run("return document.body.innerText")}`);
    },
    text: () => run("return document.body.innerText"),
    /** Clicks the button or tab with this text or label. */
    async click(name) {
      const found = `[...document.querySelectorAll("button, summary, label")].find((b) => !b.disabled && ((b.getAttribute("aria-label") ?? b.innerText).trim().startsWith(${JSON.stringify(name)})))`;
      await app.until(`!!(${found})`);
      await run(`${found}.click()`);
      await sleep(150);
    },
    /** How many screens the pretend devices are sending right now. */
    async streams(wanted) {
      const file = join(home, "streams");
      for (const end = Date.now() + 15000; Date.now() < end; await sleep(200)) {
        if (existsSync(file) && readFileSync(file, "utf8") === String(wanted)) return true;
      }
      return false;
    },
    async picture(file) {
      const data = await call("GET", `${at}/screenshot`);
      mkdirSync(resolve(file, ".."), { recursive: true });
      writeFileSync(file, Buffer.from(data, "base64"));
    },
    resize: (width, height) => call("POST", `${at}/window/rect`, { width, height }),
    async mouse(actions) {
      await call("POST", `${at}/actions`, {
        actions: [{ type: "pointer", id: "mouse", parameters: { pointerType: "mouse" }, actions }],
      });
    },
    async close() {
      await call("DELETE", at).catch(() => {});
      for (const child of children) {
        try {
          process.kill(-child.pid);
        } catch {}
      }
    },
  };
  return app;
}

/** A simple video for the pretend phone: green, with a moving white square. */
export function makeVideo(folder) {
  const file = resolve(folder, "screen.h264");
  const picture =
    "color=c=0x0B9464:s=540x1200:r=30:d=4[a];color=c=white:s=80x80:r=30:d=4[b];[a][b]overlay=x='100*t':y=300";
  const video = [
    "-c:v",
    "libx264",
    "-profile:v",
    "baseline",
    "-pix_fmt",
    "yuv420p",
    "-g",
    "60",
    "-bf",
    "0",
    "-f",
    "h264",
  ];
  execFileSync("ffmpeg", ["-loglevel", "error", "-y", "-filter_complex", picture, ...video, file]);
  return file;
}
