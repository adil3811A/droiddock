import { describe, expect, it } from "vitest";
import { isPaste, keyMessage, pointIn, scrollSteps } from "./input";

const key = (name: string, extra = {}) => ({
  key: name,
  shiftKey: false,
  ctrlKey: false,
  metaKey: false,
  altKey: false,
  ...extra,
});

describe("clicks", () => {
  const box = { left: 100, top: 50, width: 270, height: 600 };
  const picture = { width: 1080, height: 2400 };

  it("finds the same place on the device", () => {
    expect(pointIn(box, picture, { clientX: 235, clientY: 350 })).toEqual({
      x: 540,
      y: 1200,
      width: 1080,
      height: 2400,
    });
  });

  it("keeps a drag that leaves the picture at its edge", () => {
    expect(pointIn(box, picture, { clientX: 0, clientY: 9999 })).toMatchObject({ x: 0, y: 2399 });
  });
});

describe("keys", () => {
  it("sends keys that write no letter", () => {
    expect(keyMessage(key("Enter"), true)).toEqual({ type: "key", down: true, code: 66, repeat: 0, meta: 0 });
    expect(keyMessage(key("Escape"), false)).toMatchObject({ code: 4, down: false });
  });

  it("leaves letters to the text field", () => {
    expect(keyMessage(key("a"), true)).toBeNull();
    expect(keyMessage(key("न"), true)).toBeNull();
  });

  it("sends shortcuts, with Cmd as Ctrl on a Mac", () => {
    expect(keyMessage(key("a", { ctrlKey: true }), true)).toMatchObject({ code: 29, meta: 0x3000 });
    expect(keyMessage(key("C", { metaKey: true }), true)).toMatchObject({ code: 31, meta: 0x3000 });
    expect(keyMessage(key("ArrowLeft", { shiftKey: true }), true)).toMatchObject({ code: 21, meta: 0x41 });
    expect(isPaste(key("v", { ctrlKey: true }))).toBe(true);
    expect(isPaste(key("v"))).toBe(false);
  });
});

describe("the mouse wheel", () => {
  it("moves one step for each notch", () => {
    expect(scrollSteps({ deltaX: 0, deltaY: 100, deltaMode: 0 })).toEqual({ x: 0, y: -1 });
    expect(scrollSteps({ deltaX: 0, deltaY: -3, deltaMode: 1 })).toEqual({ x: 0, y: 1 });
    expect(scrollSteps({ deltaX: 0, deltaY: 99999, deltaMode: 0 }).y).toBe(-8);
  });
});
