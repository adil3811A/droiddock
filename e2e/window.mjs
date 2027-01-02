// Opens the finished app on any system, plugs in a pretend phone, and checks
// that its screen plays. If the web view could not show the page or play the
// video, DroidDock would not open the phone's screen, or would close it again.
// Usage: node e2e/window.mjs <program>
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const program = resolve(process.argv[2]);
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const streams = join(mkdtempSync(join(tmpdir(), "droiddock-")), "streams");
const port = "5788";
const ending = process.platform === "win32" ? ".exe" : "";
const env = { ...process.env, ANDROID_ADB_SERVER_PORT: port, FAKE_STREAMS_FILE: streams };
/** For a moment two are open, when the number of pictures a second changes. */
const isOpen = () => ["1", "2"].includes(count());
const count = () => (existsSync(streams) ? readFileSync(streams, "utf8") : "");

const phone = spawn(
  resolve(`target/debug/droiddock-fake-device${ending}`),
  [port, resolve("e2e/demo-screen.h264"), "540x1200", "30", "later"],
  { stdio: "inherit", env },
);
await sleep(1000);
const app = spawn(program, [], { stdio: "inherit", env });
let ended = false;
app.on("exit", () => {
  ended = true;
});

let plays = false;
for (let i = 0; i < 90 && !plays && !ended; i += 1) {
  await sleep(1000);
  plays = isOpen();
}
for (let i = 0; i < 10 && plays; i += 1) {
  await sleep(1000);
  plays = isOpen() && !ended;
}
// On Linux the page can be stopped from outside. It has to come back, and
// then it says that it shows no screen any more.
let comesBack = true;
if (plays && process.platform === "linux") {
  const pages = () => execFileSync("pgrep", ["WebKitWebProces"]).toString().trim();
  const before = pages();
  execFileSync("kill", ["-9", ...before.split("\n")]);
  await sleep(6000);
  comesBack = count() === "0" && pages() !== before && !ended;
  console.log(comesBack ? "The page came back after a crash" : "The page did not come back after a crash");
}
// Asked to end, it does so by itself: that is where emulators are shut down.
app.kill("SIGTERM");
for (let i = 0; i < 10 && !ended; i += 1) await sleep(500);
if (!ended) app.kill("SIGKILL");
console.log(ended ? "It ended when asked to" : "It did not end when asked to");
phone.kill();
console.log(plays ? "The phone's screen played for 10 seconds" : `It did not play. Open screens: "${count()}"`);
process.exit(plays && comesBack && ended ? 0 : 1);
