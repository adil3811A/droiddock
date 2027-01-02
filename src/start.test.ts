// What the window shows while DroidDock starts, and when it cannot.
import { readFileSync } from "node:fs";
import { beforeAll, beforeEach, expect, test } from "vitest";

beforeAll(() => {
  new Function(readFileSync("public/start.js", "utf8"))();
});
beforeEach(() => {
  document.body.innerHTML = '<div id="app"><div id="starting">DroidDock is starting…</div></div>';
});

test("an error in the page puts its reason in the window", () => {
  window.dispatchEvent(new ErrorEvent("error", { message: "x is not a function" }));
  expect(document.body.textContent).toContain("DroidDock could not start: x is not a function");
  expect(document.body.textContent).toContain("open it again");
});

test("a part of the page that is missing is named", () => {
  const script = document.createElement("script");
  script.src = "http://localhost/assets/main.js";
  script.type = "text/plain";
  document.body.append(script);
  script.dispatchEvent(new Event("error"));
  expect(document.body.textContent).toContain("a part of the page is missing (http://localhost/assets/main.js)");
});

test("an error after the start leaves the screens alone", () => {
  document.body.innerHTML = '<div id="app">Devices</div>';
  window.dispatchEvent(new ErrorEvent("error", { message: "later" }));
  expect(document.body.textContent).toBe("Devices");
});
