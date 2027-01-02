import type { Device, Status } from "./api";

/** "1.5 GB", "8 MB": short, because people only want an idea of the size. */
export function size(bytes: number): string {
  const units = ["bytes", "KB", "MB", "GB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1000;
    unit += 1;
  }
  const text = value < 10 && unit > 1 ? value.toFixed(1).replace(/\.0$/, "") : Math.round(value).toString();
  return `${text} ${units[unit]}`;
}

const STATUS: Record<Status, string> = {
  off: "Off",
  starting: "Starting",
  running: "Running",
  stopping: "Shutting down",
  usb: "Connected by USB",
  wifi: "Connected by Wi-Fi",
  connecting: "Looking for it on the Wi-Fi",
  notConnected: "Not connected",
  needsPermission: "Unlock the phone and tap Allow",
  blocked: "This computer does not allow it yet",
  tooOld: "Needs Android 11 or newer",
};

export const statusText = (status: Status) => STATUS[status];

export function description(device: Device): string {
  const android = device.android ? `Android ${device.android}` : "";
  return [device.model, android].filter(Boolean).join(", ") || "Connected by USB";
}

/** The time of day, the way the computer writes it. */
export function clock(at: number): string {
  return new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

export function seconds(at: number): string {
  const date = new Date(at);
  const today = date.toDateString() === new Date().toDateString();
  const time = date.toLocaleTimeString();
  return today ? `Today at ${time}` : `${date.toLocaleDateString()} at ${time}`;
}

/** The line at the top of a chart: a round number above everything shown. */
export function chartTop(values: number[], smallest: number): number {
  const most = Math.max(smallest, ...values);
  let top = smallest;
  while (top < most) top *= 2;
  return top;
}

export const errorText = (error: unknown) =>
  typeof error === "string" ? error : error instanceof Error ? error.message : "Something went wrong. Try again";
