// Uses the real app against a pretend phone, the way a person would.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { addSomeTools, makeVideo, open, sleep } from "./driver.mjs";

let app;
const results = "test-results";

before(async () => {
  mkdirSync(results, { recursive: true });
  const video = makeVideo(results);
  app = await open({
    video,
    ports: 7,
    settings: { theme: "light" },
    prepare: addSomeTools,
    env: { ANDROID_HOME: "", ANDROID_SDK_ROOT: "" },
  });
  await app.resize(1200, 760);
});
after(() => app.close());

const says = (text) => app.until(`document.body.innerText.includes(${JSON.stringify(text)})`);

test("lists the phone and the emulator that are connected", async () => {
  await says("2 connected");
  await says("Connected by USB");
  await app.picture(join(results, "start.png"));
});

test("shows which Android tools are here already, and which need installing", async () => {
  const note = `document.querySelector(".notice")?.innerText`;
  await app.until(`${note}?.includes("Already here: Platform tools.")`);
  assert.match(await app.run(`return ${note}`), /Needs installing for emulators: Android Emulator, Android version/);
  await app.click("See the list");
  await app.until(`document.querySelectorAll(".parts li").length === 3`);
  const rows = await app.run(`return [...document.querySelectorAll(".parts li")].map((row) => row.innerText)`);
  assert.match(rows[0], /Platform tools 36\.0\.0\s+Already here/);
  assert.match(rows[1], /Android Emulator\s+Needs installing/);
  await app.picture(join(results, "tools.png"));
  await app.click("OK");
  await app.until(`!${note}`);
});

test("makes a new QR code each time", async () => {
  await app.click("Pair a phone");
  const first = await app.until(`document.querySelector("img.qr")?.src`);
  await app.click("New code");
  await app.until(
    `document.querySelector("img.qr") && document.querySelector("img.qr").src !== ${JSON.stringify(first)}`,
  );
  await app.click("Close");
});

test("renames a phone", async () => {
  await app.click("More for Office phone");
  await app.click("Rename");
  await app.run(`const field = document.querySelector("#phone-name"); field.value = "My phone";
    field.dispatchEvent(new Event("input", { bubbles: true }));`);
  await sleep(50);
  await app.click("Save");
  await app.until(`[...document.querySelectorAll(".device strong")].some((e) => e.innerText === "My phone")`);
});

test("plays the live screen", async () => {
  await app.click("My phone");
  await app.until(`!document.querySelector(".phone-note")`, 30);
  // The pretend phone shows a green picture with a moving white square.
  const [red, green] = await app.run(`const c = document.querySelector("canvas");
    return [...c.getContext("2d").getImageData(c.width / 2, 4, 1, 1).data]`);
  assert.ok(green > 90 && red < 60, `the picture has the right colour: ${red} ${green}`);
  await app.picture(join(results, "device.png"));
});

test("shows memory, CPU and only this app's logs", async () => {
  await app.until(`/\\d+ MB/.test(document.querySelector(".chart-now")?.innerText.replace("\\n", " "))`);
  await says("App started in 412 ms");
  assert.ok(!(await app.text()).includes("signal update"));
  await app.run(`const list = document.querySelector(".log-tools select"); list.value = "phone";
    list.dispatchEvent(new Event("change", { bubbles: true }));`);
  await says("signal update");
});

test("a click makes the pretend app crash, and the error can be copied", async () => {
  await app.mouse([
    { type: "pointerMove", duration: 0, x: 150, y: 500 },
    { type: "pointerDown", button: 0 },
    { type: "pointerUp", button: 0 },
  ]);
  await app.until(`document.querySelector(".toast-crash")`);
  await says("Shopping list stopped");
  await app.run(`document.querySelector(".toast").click()`);
  await says("Error copied");
  await app.click("Crashes");
  await says("AddItem.kt:48");
  await app.picture(join(results, "crash.png"));
});

test("takes a screenshot and a recording", async () => {
  await app.click("Screenshot");
  await says("Screenshot saved");
  await app.click("Record");
  await app.until(`document.querySelector(".control.on")?.innerText.includes("Stop")`);
  await sleep(1500);
  await app.click("Stop");
  await says("Recording saved");
  const folders = ["Videos", "", "Movies"].map((f) => join(app.home, f, "DroidDock")).filter(existsSync);
  const video = folders.flatMap((f) => readdirSync(f).map((n) => join(f, n))).find((f) => f.endsWith(".mp4"));
  const seconds = execFileSync("ffprobe", ["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", video]);
  assert.ok(Number(seconds) > 1, `the recording plays for ${seconds} seconds`);
});

test("sets a location and gives the real one back", async () => {
  await app.click("Location");
  await app.click("Pune");
  await app.click("Set location");
  await app.until(`!document.querySelector(".location") && document.querySelector(".control.on")`);
  await app.click("Location");
  await app.click("Use real location");
  await app.until(`!document.querySelector(".control.on")`);
});

test("only the tab on display streams its screen", async () => {
  assert.ok(await app.streams(1), "the open phone");
  await app.click("Test phone 15");
  await app.until(`!document.querySelector(".phone-note")`, 30);
  assert.ok(await app.streams(1), "the emulator instead of the phone");
  await app.click("Devices");
  assert.ok(await app.streams(0), "none on the start screen");
});

test("switches to dark at once and keeps it", async () => {
  await app.click("Settings");
  await app.click("Dark");
  await app.until(`getComputedStyle(document.body).backgroundColor === "rgb(18, 24, 29)"`);
  await app.click("Close");
});
