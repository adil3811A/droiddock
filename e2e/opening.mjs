// Opening DroidDock has to show a window every time: from the menu with the
// terminal command in the way, when the page never loads, and when the web view
// keeps crashing. Needs Linux with xdotool, ImageMagick and Tesseract.
// Usage: node e2e/opening.mjs <program> <the same program without its page>
import { execFileSync, spawn } from "node:child_process";
import { chmodSync, mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const [program, withoutPage] = process.argv.slice(2).map((p) => resolve(p));
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const home = mkdtempSync(join(tmpdir(), "droiddock-"));
const bin = join(home, ".local/bin");
const results = resolve("test-results");
mkdirSync(bin, { recursive: true });
mkdirSync(results, { recursive: true });
const env = { ...process.env, HOME: home, XDG_CONFIG_HOME: join(home, ".config"), ANDROID_ADB_SERVER_PORT: "5793" };
const ask = (tool, ...words) => {
  try {
    return execFileSync(tool, words, { env, stdio: ["ignore", "pipe", "ignore"] }).toString();
  } catch {
    return "";
  }
};
const windows = () =>
  ask("xdotool", "search", "--onlyvisible", "--name", "^DroidDock$").trim().split("\n").filter(Boolean);
/** What the screen says, read from a picture of it. */
const screen = (name) => {
  const file = join(results, `opening-${name}.png`);
  ask("import", "-window", "root", file);
  return ask("tesseract", file, "-").replace(/\s+/g, " ");
};
const until = async (seconds, check) => {
  for (const end = Date.now() + seconds * 1000; Date.now() < end; await sleep(250)) if (check()) return true;
  return false;
};
const end = async () => {
  for (const name of ["droiddock", "without-page"]) ask("pkill", "-TERM", "-x", name);
  await sleep(1500);
  for (const name of ["droiddock", "without-page"]) ask("pkill", "-KILL", "-x", name);
  await until(5, () => windows().length === 0);
};

let bad = 0;
const check = (name, ok, more = "") => {
  console.log(`${ok ? "ok" : "NOT OK"}: ${name}${ok ? "" : ` ${more}`}`);
  if (!ok) bad += 1;
};

// The file that "Turn on" writes in the settings, as version 1.0.0-2 wrote it.
const command = join(bin, "droiddock");
writeFileSync(command, `#!/bin/sh\n# Added by DroidDock\nexec '${program}' command "$@"\n`);
chmodSync(command, 0o755);
const help = execFileSync("sh", ["-c", "droiddock"], { env: { ...env, PATH: `${bin}:${env.PATH}` }, timeout: 5000 });
check("the word alone gives the terminal back, with the list of commands", help.includes("droiddock devices"));
check("the word alone opens the window too", await until(10, () => windows().length === 1));
await until(5, () => screen("icon").includes("Devices"));
check("with DroidDock in it", screen("icon").includes("Devices"), screen("icon"));
execFileSync("sh", ["-c", "droiddock"], { env: { ...env, PATH: `${bin}:${env.PATH}` }, timeout: 5000 });
await sleep(1500);
check("a second time shows the same window", windows().length === 1, `${windows().length} windows`);
await end();

spawn(withoutPage, [], { env, stdio: "inherit" });
check("a window shows when the page does not load", await until(8, () => windows().length > 0));
check(
  "and says that DroidDock could not start",
  await until(25, () => screen("no-page").includes("could not start")),
  screen("no-page"),
);
await end();

spawn(program, [], { env, stdio: "inherit" });
for (let i = 0; i < 40; i += 1) {
  ask("pkill", "-KILL", "-f", "WebKitWebProces");
  await sleep(200);
}
check("a window shows when the web view keeps crashing", await until(8, () => windows().length > 0));
check(
  "and a message says why",
  await until(12, () => screen("crashing").includes("stopped again and again")),
  screen("crashing"),
);
await end();
process.exit(bad ? 1 : 0);
