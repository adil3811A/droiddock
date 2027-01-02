// A first evening with DroidDock, on a computer without any Android tools:
// Google's real downloads, a new emulator, its live screen, a crash, the
// terminal commands, and closing the window. Needs Linux with KVM, openbox and
// wmctrl, and about 10 GB of disk, so it runs only in the automatic checks.
// Usage: node --test e2e/google.test.mjs, with SAMPLE_APP set to its apk
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { after, before, test } from "node:test";
import { open, sleep } from "./driver.mjs";

const results = "test-results";
const build = process.env.DROIDDOCK_BUILD ?? "debug";
const program = resolve(`target/${build}/droiddock`);
let app;
let windows;

before(async () => {
  mkdirSync(results, { recursive: true });
  windows = spawn("openbox", [], { stdio: "ignore" });
  app = await open({
    fake: false,
    ports: 3,
    settings: { theme: "light" },
    env: { ANDROID_HOME: "", ANDROID_SDK_ROOT: "" },
  });
  await app.resize(1200, 760);
});
after(async () => {
  await app.close();
  windows.kill();
});

const says = (text, seconds) => app.until(`document.body.innerText.includes(${JSON.stringify(text)})`, seconds);
const picture = (name) => app.picture(join(results, `real-${name}.png`));
/** Runs a terminal command, the way Claude does. */
const command = (...words) =>
  execFileSync(program, words, {
    env: {
      ...process.env,
      HOME: app.home,
      XDG_CONFIG_HOME: join(app.home, ".config"),
      ANDROID_HOME: "",
      ANDROID_SDK_ROOT: "",
      ANDROID_ADB_SERVER_PORT: "5603",
    },
  }).toString();
const sdk = () => join(app.home, "Android/Sdk");
const adb = (...words) =>
  execFileSync(join(sdk(), "platform-tools/adb"), words, {
    env: { ...process.env, HOME: app.home, ANDROID_ADB_SERVER_PORT: "5603" },
  }).toString();

/** Waits until a new Android is done with its first start. On a small computer
 * it is so busy then that its own home screen stops responding, and a click
 * ends up in the message about that. */
async function settled() {
  adb("shell", "settings put global hide_error_dialogs 1");
  let calm = 0;
  for (const end = Date.now() + 240_000; calm < 3 && Date.now() < end; ) {
    const lines = adb("shell", "top -b -n 2 -d 3 -m 1").match(/\d+%cpu.*\d+%idle/g);
    const [, all, idle] = lines.at(-1).match(/(\d+)%cpu.* (\d+)%idle/);
    calm = idle / all > 0.25 ? calm + 1 : 0;
    console.log(`idle: ${idle} of ${all}`);
  }
}

test("offers the missing Android tools, with the size, and gets them after a yes", async () => {
  await says("Set up the Android tools");
  await says("MB download from Google", 60);
  assert.ok(!existsSync(join(sdk(), "platform-tools")), "nothing is downloaded before the yes");
  await picture("tools");
  await app.click("Accept and download");
  await app.until(`!document.querySelector("[role=dialog]")`, 120);
  assert.ok(existsSync(join(sdk(), "platform-tools/adb")));
});

test("creates an emulator with the values that are filled in", async () => {
  await app.click("Create emulator");
  await says("What needs installing is a", 60);
  const rows = await app.run(`return [...document.querySelectorAll(".parts li")].map((row) => row.innerText)`);
  assert.match(rows[0], /Platform tools [\d.]+\s+Already here/);
  assert.match(rows[1], /Android Emulator\s+Needs installing, \d+ MB/);
  assert.match(rows[2], /Android \d+\s+Needs installing, [\d.]+ [MG]B/);
  await picture("create");
  await app.click("Accept, download and create");
  await sleep(4000);
  await picture("download");
  await app.until(`!document.querySelector("[role=dialog]")`, 900);
  assert.equal(await app.run(`return document.querySelectorAll(".device").length`), 1);
  assert.match(command("devices"), /emulator .*off/);
  await app.click("Create emulator");
  await app.until(`document.querySelector("#version")?.selectedOptions[0]?.text.includes("already here")`, 60);
  await app.until(`[...document.querySelectorAll("button")].some((b) => b.innerText === "Create" && !b.disabled)`);
  await app.click("Cancel");
});

test("starts it and shows its live screen", async () => {
  await app.click("Start");
  await app.until(`document.querySelector("canvas")`, 600);
  await app.until(`!document.querySelector(".phone-note")`, 90);
  await settled();
  adb("install", "-r", process.env.SAMPLE_APP);
  adb("shell", "input keyevent 82; am start -W -n dev.droiddock.sample/.Main");
  await says("DroidDock sample", 60);
  await app.until(`document.querySelector(".chart-line")?.points.length > 8`, 60);
  await says("Ready");
  await picture("device");
});

test("a click on the live screen reaches the app, and its crash shows up", async () => {
  const box = await app.run(
    `const r = document.querySelector("canvas").getBoundingClientRect(); return [r.x, r.y, r.width, r.height]`,
  );
  const at = { x: Math.round(box[0] + box[2] / 2), y: Math.round(box[1] + box[3] * 0.75) };
  await app.mouse([
    { type: "pointerMove", duration: 0, ...at },
    { type: "pointerDown", button: 0 },
    { type: "pointerUp", button: 0 },
  ]);
  try {
    await app.until(
      `[...document.querySelectorAll(".toast")].some((t) => t.innerText.includes("DroidDock sample stopped"))`,
      10,
    );
  } catch (error) {
    console.log(adb("shell", "dumpsys window | grep -E 'mCurrentFocus|mFocusedApp'; uiautomator dump /dev/tty"));
    throw error;
  }
  await says("DroidDock sample stopped");
  await app.click("Crashes");
  await says("The button was pressed");
  await picture("crash");
});

test("the terminal commands use the same emulator", async () => {
  const name = command("devices").match(/^(.*?)\s{2,}emulator/m)[1];
  assert.match(command("devices"), /running/);
  assert.match(command("crashes", "--device", name), /The button was pressed/);
  adb("shell", "am start -W -n dev.droiddock.sample/.Main");
  const look = command("look", "--device", name);
  assert.match(look, /Crash/i);
  const [x, y] = look
    .split("\n")
    .find((l) => l.includes("Type here"))
    .match(/\d+/g);
  command("tap", x, y, "--device", name);
  await sleep(1500);
  command("type", "Rice 2 kg", "--device", name);
  await sleep(1000);
  assert.match(command("logs", "--device", name), /Typed: Rice 2 kg/);
  const file = join(app.home, "screen.png");
  command("screenshot", file, "--device", name);
  assert.ok(existsSync(file));
});

test("closing the window shuts the emulator down", async () => {
  const running = () => {
    try {
      return execFileSync("pgrep", ["-f", "qemu-system"]).toString().trim() !== "";
    } catch {
      return false;
    }
  };
  assert.ok(running());
  execFileSync("wmctrl", ["-c", "DroidDock"]);
  for (let i = 0; i < 60 && running(); i += 1) await sleep(1000);
  assert.ok(!running(), "the emulator is off");
});
