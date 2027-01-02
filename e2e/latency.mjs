// Measures DroidDock's own share of the delay between a click and the screen:
// from the click, through the app, to a changed picture. The pretend phone
// answers at once, so a real phone's own delay comes on top.
// Usage: node e2e/latency.mjs <video with two full pictures>
import { open, sleep } from "./driver.mjs";

const video = process.argv[2];
const app = await open({ video, still: true, ports: Number(process.argv[3] ?? 3), phones: [] });
try {
  await app.click("Office phone");
  await app.until(`!document.querySelector(".phone-note")`, 20);
  await sleep(500);
  const delays = await app.run(`
    const canvas = document.querySelector("canvas");
    const context = canvas.getContext("2d");
    const look = () => context.getImageData(0, 0, canvas.width, canvas.height).data.reduce((a, b, i) => i % 401 ? a : a + b, 0);
    const box = canvas.getBoundingClientRect();
    const send = (type) => canvas.dispatchEvent(new PointerEvent(type, { bubbles: true, pointerId: 1, button: 0, clientX: box.left + 50, clientY: box.top + 50 }));
    canvas.setPointerCapture = () => {};
    return (async () => {
      const delays = [];
      for (let i = 0; i < 30; i += 1) {
        const before = look();
        const start = performance.now();
        send("pointerdown");
        send("pointerup");
        while (look() === before && performance.now() - start < 1000) await new Promise((r) => setTimeout(r, 1));
        delays.push(Math.round(performance.now() - start));
        await new Promise((r) => setTimeout(r, 120));
      }
      return delays.sort((a, b) => a - b);
    })();
  `);
  console.log(`Click to changed picture, in ms: middle ${delays[15]}, slowest ${delays[29]}`);
  console.log(delays.join(" "));
} finally {
  await app.close();
}
process.exit(0);
