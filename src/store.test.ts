import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Device, HubEvent, LogLine, Notification, State } from "./api";

vi.mock("./api", () => ({ api: { showDevice: vi.fn(() => Promise.resolve()) } }));
const store = await import("./store");

const device = (id: string, extra: Partial<Device> = {}): Device => ({
  id,
  kind: "phone",
  name: id,
  model: "",
  android: "14",
  status: "usb",
  ready: true,
  quickStart: false,
  savedState: 0,
  recording: false,
  location: null,
  app: null,
  ...extra,
});

const stateWith = (...devices: Device[]): HubEvent & State => ({
  type: "state",
  devices,
  notifications: [],
  settings: { theme: "system", frameRate: "auto", toolsFolder: null, toolsSeen: true, recentPlaces: [] },
  hasTools: true,
  hasEmulator: false,
  toolsFolder: "/sdk",
  problem: null,
});

const line = (id: number): LogLine => ({ id, time: "00:00:00", level: "info", tag: "t", text: String(id) });
const crash: Notification = {
  id: 1,
  kind: "crash",
  device: "A",
  title: "List stopped",
  text: "why",
  at: 0,
  details: "all of it",
  file: null,
};

beforeEach(() => {
  store.showTab(store.DEVICES);
  store.state.value = null;
  store.toasts.value = [];
  store.unseen.value = 0;
  store.dialog.value = null;
  store.showNotifications.value = false;
});

describe("tabs", () => {
  it("opens a device that becomes ready while the start screen shows", () => {
    store.handle(stateWith(device("A", { ready: false, status: "notConnected" })));
    store.handle(stateWith(device("A")));
    expect(store.tab.value).toBe("A");
  });

  it("opens nothing by itself at the start, over a dialog or over another device", () => {
    store.handle(stateWith(device("A")));
    expect(store.tab.value).toBe(store.DEVICES);
    store.dialog.value = { name: "create" };
    store.handle(stateWith(device("A"), device("B")));
    expect(store.tab.value).toBe(store.DEVICES);
    store.dialog.value = null;
    store.showTab("A");
    store.handle(stateWith(device("A"), device("B"), device("C")));
    expect(store.tab.value).toBe("A");
  });

  it("keeps the open tab when its phone disconnects, and closes it when removed", () => {
    store.handle(stateWith(device("A"), device("B")));
    store.showTab("A");
    store.handle(stateWith(device("A", { ready: false, status: "notConnected" }), device("B")));
    expect(store.tabs.value.map((d) => d.id)).toEqual(["A", "B"]);
    expect(store.current.value?.ready).toBe(false);
    store.handle(stateWith(device("B")));
    expect(store.tab.value).toBe(store.DEVICES);
  });
});

describe("logs and stats", () => {
  it("adds lines, starts again when told, and never grows without end", () => {
    store.handle(stateWith(device("A")));
    store.showTab("A");
    store.handle({ type: "logs", device: "A", lines: [line(1)], restart: true });
    store.handle({ type: "logs", device: "A", lines: [line(2)], restart: false });
    store.handle({ type: "logs", device: "B", lines: [line(3)], restart: false });
    expect(store.logs.value.map((l) => l.id)).toEqual([1, 2]);
    const many = Array.from({ length: 6000 }, (_, i) => line(i));
    store.handle({ type: "logs", device: "A", lines: many, restart: false });
    expect(store.logs.value).toHaveLength(5000);
    store.handle({ type: "logs", device: "A", lines: [], restart: true });
    expect(store.logs.value).toHaveLength(0);
  });

  it("starts the charts again when another app opens", () => {
    const app = (name: string) => ({ package: name, name, pinned: false, running: true });
    store.handle(stateWith(device("A", { app: app("one") })));
    store.showTab("A");
    store.handle({ type: "stats", device: "A", stats: { memoryMb: 100, cpu: null } });
    store.handle({ type: "stats", device: "A", stats: { memoryMb: 110, cpu: 5 } });
    expect(store.memory.value).toEqual([100, 110]);
    expect(store.cpu.value).toEqual([5]);
    store.handle(stateWith(device("A", { app: app("two") })));
    expect(store.memory.value).toEqual([]);
  });
});

describe("notifications", () => {
  it("shows a crash in the corner with the error to copy, and counts it", () => {
    store.handle({ type: "notification", ...crash });
    expect(store.toasts.value[0]).toMatchObject({ title: "List stopped", details: "all of it" });
    expect(store.unseen.value).toBe(1);
  });

  it("shows at most three at once", () => {
    for (let i = 0; i < 5; i += 1) store.handle({ type: "notification", ...crash, title: `${i}` });
    expect(store.toasts.value.map((t) => t.title)).toEqual(["2", "3", "4"]);
  });

  it("keeps quiet about a phone that connects", () => {
    store.handle({ type: "notification", ...crash, kind: "phone" });
    expect(store.toasts.value).toEqual([]);
  });

  it("says what went wrong", async () => {
    await store.attempt(Promise.reject("Plug it in"), "Not connected");
    expect(store.toasts.value[0]).toMatchObject({ title: "Not connected", text: "Plug it in" });
  });
});
