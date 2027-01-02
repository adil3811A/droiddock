// Everything the window asks of the Rust side, with its types.
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type Status =
  | "off"
  | "starting"
  | "running"
  | "stopping"
  | "usb"
  | "wifi"
  | "connecting"
  | "notConnected"
  | "needsPermission"
  | "blocked"
  | "tooOld";

export interface WatchedApp {
  package: string;
  name: string;
  pinned: boolean;
  running: boolean;
}

export interface Device {
  id: string;
  kind: "emulator" | "phone";
  name: string;
  model: string;
  android: string;
  status: Status;
  ready: boolean;
  quickStart: boolean;
  savedState: number;
  recording: boolean;
  location: string | null;
  app: WatchedApp | null;
}

export interface Notification {
  id: number;
  kind: "crash" | "screenshot" | "recording" | "phone" | "emulator" | "problem";
  device: string | null;
  title: string;
  text: string;
  at: number;
  details: string | null;
  file: string | null;
}

export type Theme = "system" | "light" | "dark";
export type FrameRate = "auto" | "30" | "60";

export interface Place {
  name: string;
  position: string;
}

export interface Settings {
  theme: Theme;
  frameRate: FrameRate;
  toolsFolder: string | null;
  toolsSeen: boolean;
  recentPlaces: Place[];
}

export interface State {
  devices: Device[];
  notifications: Notification[];
  settings: Settings;
  hasTools: boolean;
  hasEmulator: boolean;
  toolsFolder: string;
  problem: string | null;
}

export interface LogLine {
  id: number;
  time: string;
  level: "verbose" | "debug" | "info" | "warn" | "error";
  tag: string;
  text: string;
}

export interface Stats {
  memoryMb: number | null;
  cpu: number | null;
}

export interface Progress {
  title: string;
  done: number;
  total: number;
  unpacking: boolean;
}

export type Pairing =
  | { step: "waiting"; svg: string; content: string }
  | { step: "connecting" }
  | { step: "done"; device: string }
  | { step: "failed"; reason: string };

export type HubEvent =
  | ({ type: "state" } & State)
  | ({ type: "notification" } & Notification)
  | { type: "stats"; device: string; stats: Stats }
  | { type: "logs"; device: string; lines: LogLine[]; restart: boolean }
  | ({ type: "download" } & Progress)
  | ({ type: "pairing" } & Pairing);

/** One of Google's Android tools, or an Android version for emulators. */
export interface Part {
  id: string;
  name: string;
  installed: boolean;
  version: string | null;
  /** Of a missing part, once Google said so. */
  size: number | null;
}

export interface Tools {
  folder: string;
  found: boolean;
  parts: Part[];
}

export interface Offer {
  packages: string[];
  size: number;
  terms: string;
  parts: Part[];
}

export interface Model {
  id: string;
  name: string;
}

export interface AndroidVersion {
  image: string;
  name: string;
  installed: boolean;
}

export interface NewEmulator {
  name: string;
  model: string;
  image: string;
  ramGb: number;
  storageGb: number;
  quickStart: boolean;
}

export interface TerminalCommand {
  file: string;
  added: boolean;
  foundByTerminal: boolean;
}

export interface NewVersion {
  version: string;
  notes: string;
  page: string;
  /** Empty when this installation is updated by hand. */
  url: string;
  size: number;
  checksum: string;
}

export type Codec = "h264" | "vp8";

export interface Point {
  x: number;
  y: number;
  width: number;
  height: number;
}

export type Control =
  | { type: "touch"; touch: "down" | "up" | "move"; at: Point }
  | { type: "scroll"; at: Point; x: number; y: number }
  | { type: "key"; down: boolean; code: number; repeat?: number; meta?: number }
  | { type: "text"; text: string }
  | { type: "paste"; text: string }
  | { type: "back" };

export const api = {
  listen: (handle: (event: HubEvent) => void) => listen<HubEvent>("hub", (e) => handle(e.payload)),
  ready: () => invoke<State>("ready"),
  showDevice: (id: string | null) => invoke<void>("show_device", { id }),
  showAllLogs: (id: string, everything: boolean) => invoke<void>("show_all_logs", { id, everything }),
  pinApp: (id: string, pin: boolean) => invoke<void>("pin_app", { id, pin }),
  models: () => invoke<Model[]>("models"),
  androidVersions: () => invoke<AndroidVersion[]>("android_versions"),
  createEmulator: (emulator: NewEmulator) => invoke<string>("create_emulator", { emulator }),
  startEmulator: (id: string) => invoke<void>("start_emulator", { id }),
  stopEmulator: (id: string) => invoke<void>("stop_emulator", { id }),
  deleteEmulator: (id: string) => invoke<void>("delete_emulator", { id }),
  wipeEmulator: (id: string) => invoke<void>("wipe_emulator", { id }),
  clearSavedState: (id: string) => invoke<void>("clear_saved_state", { id }),
  setQuickStart: (id: string, on: boolean) => invoke<void>("set_quick_start", { id, on }),
  startPairing: () => invoke<void>("start_pairing"),
  stopPairing: () => invoke<void>("stop_pairing"),
  connectPhone: (id: string) => invoke<void>("connect_phone", { id }),
  renamePhone: (id: string, name: string) => invoke<void>("rename_phone", { id, name }),
  removePhone: (id: string) => invoke<void>("remove_phone", { id }),
  openScreen: (id: string, size: number, fps: number, codec: Codec, onData: (data: ArrayBuffer) => void) => {
    const video = new Channel<ArrayBuffer | number[]>();
    // Small messages can come as plain numbers.
    video.onmessage = (data) => onData(data instanceof ArrayBuffer ? data : new Uint8Array(data).buffer);
    return invoke<number>("open_screen", { id, size, fps, codec, video });
  },
  closeScreen: (screen: number) => invoke<void>("close_screen", { screen }),
  control: (screen: number, message: Control) => invoke<void>("control", { screen, message }),
  rotate: (id: string) => invoke<void>("rotate", { id }),
  screenshot: (id: string) => invoke<void>("screenshot", { id }),
  record: (id: string, on: boolean) => invoke<void>("record", { id, on }),
  setLocation: (id: string, position: string, name: string) => invoke<void>("set_location", { id, position, name }),
  useRealLocation: (id: string) => invoke<void>("use_real_location", { id }),
  tools: (sizes: boolean) => invoke<Tools>("tools", { sizes }),
  toolsSeen: () => invoke<void>("tools_seen"),
  offer: (forEmulator: boolean, image: string | null) => invoke<Offer>("offer", { forEmulator, image }),
  install: (packages: string[]) => invoke<void>("install", { packages }),
  stopDownload: () => invoke<void>("stop_download"),
  setTheme: (theme: Theme) => invoke<void>("set_theme", { theme }),
  setFrameRate: (rate: FrameRate) => invoke<void>("set_frame_rate", { rate }),
  copy: (text: string) => invoke<void>("copy", { text }),
  videoHelp: () => invoke<string>("video_help"),
  chooseToolsFolder: (folder: string) => invoke<void>("choose_tools_folder", { folder }),
  usbCommand: () => invoke<string>("usb_command"),
  allowUsb: () => invoke<void>("allow_usb"),
  paste: () => invoke<string>("paste"),
  terminalCommand: () => invoke<TerminalCommand>("terminal_command"),
  version: () => invoke<string>("version"),
  newVersion: () => invoke<NewVersion | null>("new_version"),
  update: (version: NewVersion) => invoke<"reopen" | "installer">("update", { version }),
  openPage: (url: string) => invoke<void>("open_page", { url }),
  addTerminalCommand: () => invoke<TerminalCommand>("add_terminal_command"),
};
