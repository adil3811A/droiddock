// Turns clicks and keys in the window into clicks and keys on the device.
import type { Control, Point } from "../api";

/** Android's numbers for keys that do not write a letter. */
const KEYS: Record<string, number> = {
  Enter: 66,
  Backspace: 67,
  Delete: 112,
  ArrowUp: 19,
  ArrowDown: 20,
  ArrowLeft: 21,
  ArrowRight: 22,
  Home: 122,
  End: 123,
  PageUp: 92,
  PageDown: 93,
  // Escape goes back, as the Back gesture does.
  Escape: 4,
};

const KEY_A = 29;
const SHIFT = 0x41;
const CTRL = 0x3000;

interface KeyLike {
  key: string;
  repeat?: boolean;
  shiftKey: boolean;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
}

/** The message for a key, or null if the key writes a letter or is unknown. */
export function keyMessage(event: KeyLike, down: boolean, repeat = 0): Control | null {
  const command = event.ctrlKey || event.metaKey;
  const meta = (event.shiftKey ? SHIFT : 0) | (command ? CTRL : 0);
  const code = KEYS[event.key];
  if (code !== undefined) return { type: "key", down, code, repeat, meta };
  if (command && !event.altKey && /^[a-z]$/i.test(event.key)) {
    return { type: "key", down, code: KEY_A + event.key.toLowerCase().charCodeAt(0) - 97, repeat, meta };
  }
  return null;
}

export const isPaste = (event: KeyLike) => (event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "v";

/** Where on the device's picture the mouse is. Outside counts as the edge. */
export function pointIn(
  box: { left: number; top: number; width: number; height: number },
  picture: { width: number; height: number },
  mouse: { clientX: number; clientY: number },
): Point {
  const place = (value: number, start: number, length: number, most: number) =>
    Math.min(most - 1, Math.max(0, Math.floor(((value - start) / length) * most)));
  return {
    x: place(mouse.clientX, box.left, box.width, picture.width),
    y: place(mouse.clientY, box.top, box.height, picture.height),
    width: picture.width,
    height: picture.height,
  };
}

/** One notch of a mouse wheel moves the device one step. */
export function scrollSteps(event: { deltaX: number; deltaY: number; deltaMode: number }) {
  const unit = event.deltaMode === 1 ? 3 : event.deltaMode === 2 ? 1 : 100;
  const step = (delta: number) => {
    const steps = -delta / unit;
    return steps === 0 ? 0 : Math.max(-8, Math.min(8, steps));
  };
  return { x: step(event.deltaX), y: step(event.deltaY) };
}
