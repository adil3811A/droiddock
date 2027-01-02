// Takes a picture of every screen of the design from the real app, in light
// and in dark. Usage: node e2e/pictures.mjs <light|dark> <folder> <video.h264>
import { closeSync, ftruncateSync, mkdirSync, openSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { addSomeTools, open, sleep } from "./driver.mjs";

const [theme = "light", folder = "pictures", video] = process.argv.slice(2);

const PHONES = [
  { id: "OLD", name: "Old test phone", android: "11", wirelessName: "adb-OLD" },
  { id: "HOME", name: "Home phone", android: "16", wirelessName: "adb-HOME" },
];

/** Emulators as files, as DroidDock itself writes them. */
function addEmulators(home) {
  const list = [
    ["Test_phone_15", "Test phone 15", "medium_phone", 35, 2.1e9],
    ["Small_phone_12", "Small phone 12", "small_phone", 31, 0],
    ["Tablet_14", "Tablet 14", "medium_tablet", 34, 0],
  ];
  const avds = join(home, ".android/avd");
  for (const [id, name, model, api, saved] of list) {
    const dir = join(avds, `${id}.avd`);
    mkdirSync(join(dir, "snapshots"), { recursive: true });
    const image = `system-images/android-${api}/google_apis/x86_64/`;
    writeFileSync(join(avds, `${id}.ini`), `path=${dir}\ntarget=android-${api}\n`);
    writeFileSync(
      join(dir, "config.ini"),
      `avd.ini.displayname=${name}\nhw.device.name=${model}\nimage.sysdir.1=${image}\nfastboot.forceColdBoot=${saved ? "no" : "yes"}\n`,
    );
    if (saved) writeSparse(join(dir, "snapshots/ram.bin"), saved);
  }
}

function writeSparse(file, size) {
  const handle = openSync(file, "w");
  ftruncateSync(handle, size);
  closeSync(handle);
}

async function take(theme, ports) {
  const app = await open({
    video,
    ports,
    settings: { theme },
    phones: PHONES,
    prepare: (home) => {
      addEmulators(home);
      addSomeTools(home);
    },
    env: { ANDROID_HOME: "", ANDROID_SDK_ROOT: "" },
  });
  const picture = (name) => app.picture(join(folder, `${name}-${theme}.png`));
  try {
    await app.resize(1200, 760);
    await app.until(
      `document.querySelectorAll(".device").length === 6 && document.body.innerText.includes("2 connected")`,
    );
    await app.until(`document.querySelector(".notice")`);
    await sleep(300);
    await picture("tools-found");
    await app.click("See the list");
    await app.until(`document.querySelectorAll(".parts li").length === 3`);
    await sleep(1500);
    await picture("tools");
    await app.click("Close");
    await sleep(300);
    await picture("start");
    await app.click("More for Test phone 15");
    await picture("emulator-menu");
    await app.click("Delete emulator");
    await picture("delete");
    await app.click("Keep it");
    await app.click("Pair a phone");
    await app.until(`document.querySelector("img.qr")`);
    await picture("pair");
    await app.click("Close");
    await app.click("Settings");
    await app.until(`document.body.innerText.includes("Terminal command")`);
    await picture("settings");
    await app.click("Close");
    await app.click("Office phone");
    await app.until(
      `!document.querySelector(".phone-note") && document.querySelector(".chart-line").points.length > 11`,
      40,
    );
    await sleep(300);
    await picture("device");
    await app.click("Location");
    await picture("location");
    await app.click("Close");
    await app.mouse([
      { type: "pointerMove", duration: 0, x: 150, y: 600 },
      { type: "pointerDown", button: 0 },
      { type: "pointerUp", button: 0 },
    ]);
    await app.until(`document.querySelector(".toast-crash")`);
    await app.click("Crashes");
    await picture("crash");
    await app.click("Notifications");
    await sleep(200);
    await picture("notifications");
  } finally {
    await app.close();
  }
}

// One app at a time for each desktop session, so run the two modes apart.
try {
  await take(theme, theme === "dark" ? 2 : 1);
} catch (error) {
  console.error(error);
  process.exit(1);
}
process.exit(0);
