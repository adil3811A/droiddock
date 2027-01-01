// What the window shows, kept in one place. The Rust side sends changes.
import { computed, signal } from "@preact/signals";
import {
  api,
  type HubEvent,
  type LogLine,
  type NewVersion,
  type Notification,
  type Pairing,
  type Progress,
  type State,
} from "./api";
import { errorText } from "./format";

export const DEVICES = "devices";
/** One minute of memory and CPU, at one look each 1.5 seconds. */
const HISTORY = 40;
const LOG_LIMIT = 5000;

export type Dialog =
  | { name: "pair" }
  | { name: "create" }
  | { name: "delete" | "wipe" | "remove" | "rename"; device: string }
  | { name: "tools" }
  | { name: "usb" }
  | { name: "settings" }
  | { name: "update" };

export const state = signal<State | null>(null);
/** The tab on display: the list of devices, or one device. */
export const tab = signal<string>(DEVICES);
export const dialog = signal<Dialog | null>(null);
export const showNotifications = signal(false);
export const pairing = signal<Pairing | null>(null);
export const download = signal<Progress | null>(null);
export const memory = signal<number[]>([]);
export const cpu = signal<number[]>([]);
export const logs = signal<LogLine[]>([]);
/** Messages in the corner: crashes, and things that went wrong. */
export const toasts = signal<Toast[]>([]);
/** Crashes that came since the list was last opened. */
export const unseen = signal(0);

/** A newer DroidDock, if there is one. */
export const newVersion = signal<NewVersion | null>(null);

export interface Toast {
  id: number;
  title: string;
  text: string;
  /** Set for a crash: clicking copies it. */
  details?: string;
}

export const devices = computed(() => state.value?.devices ?? []);
export const current = computed(() => devices.value.find((d) => d.id === tab.value) ?? null);
/** Connected devices each have a tab. The open one stays if it disconnects. */
export const tabs = computed(() => devices.value.filter((d) => d.ready || d.id === tab.value));

let lastToast = 0;

export function addToast(toast: Omit<Toast, "id">, seconds: number) {
  lastToast += 1;
  const id = lastToast;
  toasts.value = [...toasts.value.slice(-2), { ...toast, id }];
  setTimeout(() => closeToast(id), seconds * 1000);
}

export function closeToast(id: number) {
  toasts.value = toasts.value.filter((t) => t.id !== id);
}

export function showTab(id: string) {
  if (id === tab.value) return;
  tab.value = id;
  memory.value = [];
  cpu.value = [];
  logs.value = [];
  api.showDevice(id === DEVICES ? null : id).catch(() => {});
}

/** Runs something the user asked for, and says so if it fails. */
export async function attempt<T>(work: Promise<T>, title = "That did not work"): Promise<T | undefined> {
  try {
    return await work;
  } catch (error) {
    addToast({ title, text: errorText(error) }, 10);
    return undefined;
  }
}

export function handle(event: HubEvent) {
  switch (event.type) {
    case "state":
      useState(event);
      break;
    case "notification":
      useNotification(event);
      break;
    case "stats":
      if (event.device !== tab.value) break;
      memory.value = [...memory.value, event.stats.memoryMb ?? 0].slice(-HISTORY);
      if (event.stats.cpu !== null) cpu.value = [...cpu.value, event.stats.cpu].slice(-HISTORY);
      break;
    case "logs":
      if (event.device !== tab.value) break;
      logs.value = (event.restart ? event.lines : [...logs.value, ...event.lines]).slice(-LOG_LIMIT);
      break;
    case "download":
      download.value = event;
      break;
    case "pairing":
      pairing.value = event;
      break;
  }
}

function useState(next: State) {
  const before = state.value;
  const openApp = (s: State | null) => s?.devices.find((d) => d.id === tab.value)?.app?.package;
  if (before && openApp(before) !== openApp(next)) {
    memory.value = [];
    cpu.value = [];
  }
  state.value = next;
  if (tab.value !== DEVICES && !next.devices.some((d) => d.id === tab.value)) showTab(DEVICES);
  // A device that just became ready opens, if nothing else is going on.
  const isNew = next.devices.find((d) => d.ready && before && !before.devices.some((b) => b.id === d.id && b.ready));
  if (isNew && tab.value === DEVICES && dialog.value === null) showTab(isNew.id);
}

function useNotification(notification: Notification) {
  if (notification.kind === "crash") {
    addToast({ title: notification.title, text: notification.text, details: notification.details ?? "" }, 15);
    if (!showNotifications.value) unseen.value += 1;
  } else if (notification.kind === "problem") {
    addToast({ title: notification.title, text: notification.text }, 15);
  } else if (notification.kind === "screenshot" || notification.kind === "recording") {
    addToast({ title: notification.title, text: notification.text }, 5);
  }
}

export async function start() {
  await api.listen(handle);
  useState(await api.ready());
  if (!state.value?.hasTools) dialog.value = { name: "tools" };
  // Without internet there is simply no news.
  setTimeout(() => {
    api.newVersion().then(
      (found) => {
        newVersion.value = found;
      },
      () => {},
    );
  }, 5000);
}
