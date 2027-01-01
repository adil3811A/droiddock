// Measures the start time, memory and processor use of the finished app on
// Linux, with the pretend phone. A real laptop and phone give other numbers.
// Usage: node e2e/measure.mjs <video> [program]
import { execFileSync, spawn } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import { open, sleep } from "./driver.mjs";

const [video] = process.argv.slice(2);

/** Every process of the app, the web view's own ones included. */
function family(root) {
  const parents = new Map();
  for (const pid of readdirSync("/proc").filter((n) => /^\d+$/.test(n))) {
    try {
      const fields = readFileSync(`/proc/${pid}/stat`, "utf8")
        .replace(/^.*\) /, "")
        .split(" ");
      parents.set(Number(pid), Number(fields[1]));
    } catch {}
  }
  const list = [root];
  for (const pid of list) for (const [child, parent] of parents) if (parent === pid) list.push(child);
  return list;
}

const memory = (pids) =>
  pids.reduce((sum, pid) => {
    try {
      return sum + Number(/^Pss:\s+(\d+)/m.exec(readFileSync(`/proc/${pid}/smaps_rollup`, "utf8"))[1]) / 1024;
    } catch {
      return sum;
    }
  }, 0);

const ticks = (pids) =>
  pids.reduce((sum, pid) => {
    try {
      const fields = readFileSync(`/proc/${pid}/stat`, "utf8")
        .replace(/^.*\) /, "")
        .split(" ");
      return sum + Number(fields[11]) + Number(fields[12]);
    } catch {
      return sum;
    }
  }, 0);

async function processor(pids, seconds) {
  const before = ticks(pids);
  await sleep(seconds * 1000);
  return (ticks(pids) - before) / seconds; // 100 ticks a second is one whole core
}

const appPid = () => Number(execFileSync("pgrep", ["-nx", "droiddock"]).toString());

// ---- start time, without the test driver around it ----
const program = new URL(`../target/${process.env.DROIDDOCK_BUILD ?? "release"}/droiddock`, import.meta.url).pathname;
const times = [];
for (let i = 0; i < 4; i += 1) {
  const home = `/tmp/droiddock-start-${i}`;
  const start = performance.now();
  const child = spawn(program, [], {
    stdio: "ignore",
    env: { ...process.env, HOME: home, XDG_CONFIG_HOME: home, ANDROID_ADB_SERVER_PORT: "5699", ANDROID_HOME: "" },
  });
  for (;;) {
    try {
      execFileSync("xdotool", ["search", "--onlyvisible", "--name", "^DroidDock$"], { stdio: "pipe" });
      break;
    } catch {
      await sleep(10);
    }
  }
  times.push(Math.round(performance.now() - start));
  child.kill("SIGKILL");
  await sleep(500);
}
console.log(`Start until the window shows: first ${times[0]} ms, then ${times.slice(1).join(", ")} ms`);

// ---- memory and processor ----
process.env.DROIDDOCK_BUILD ??= "release";
const app = await open({ video, ports: 9 });
try {
  await app.until(`document.body.innerText.includes("2 connected")`);
  await sleep(4000);
  const pids = family(appPid());
  console.log(
    `Nothing happening: ${Math.round(memory(pids))} MB, ${(await processor(pids, 8)).toFixed(1)}% of one core`,
  );
  await app.click("Office phone");
  await app.until(`!document.querySelector(".phone-note")`, 30);
  await sleep(6000);
  const now = family(appPid());
  const use = await processor(now, 8);
  console.log(`One phone on screen: ${Math.round(memory(now))} MB, ${use.toFixed(1)}% of one core, video all the time`);
} finally {
  await app.close();
}
process.exit(0);
