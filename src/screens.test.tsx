// Uses the screens and dialogs the way a person does, without the Rust side.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/preact";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Device, type Notification, type State } from "./api";
import { Dialogs } from "./dialogs/dialogs";
import { NotificationPanel } from "./notifications";
import { Logs, PinButton } from "./screens/logs";
import { StartScreen } from "./screens/start";
import { dialog, handle, logs, newVersion, state, toasts } from "./store";
import { Toasts } from "./toasts";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(async () => null), Channel: class {} }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));

const phone: Device = {
  id: "PHONE",
  kind: "phone",
  name: "Office phone",
  model: "A phone",
  android: "14",
  status: "usb",
  ready: true,
  quickStart: false,
  savedState: 0,
  recording: false,
  location: null,
  app: { package: "a.b", name: "Shop", pinned: false, running: true },
};
const emulator: Device = {
  ...phone,
  id: "EMU",
  kind: "emulator",
  name: "Test phone",
  status: "off",
  ready: false,
  savedState: 2_100_000_000,
  app: null,
};
const usual: State = {
  devices: [emulator, phone],
  notifications: [],
  settings: { theme: "system", frameRate: "auto", toolsFolder: null, toolsSeen: true, recentPlaces: [] },
  hasTools: true,
  hasEmulator: true,
  toolsFolder: "/home/me/Android/Sdk",
  problem: null,
};
const crash: Notification = {
  id: 1,
  kind: "crash",
  device: "PHONE",
  title: "Shop stopped",
  text: "NullPointerException",
  at: 0,
  details: "java.lang.NullPointerException\n\tat a.b.Main",
  file: null,
};

const answer = <K extends keyof typeof api>(name: K, value: unknown) =>
  vi.spyOn(api, name).mockImplementation((async () => value) as never);
const button = (name: string | RegExp) => screen.getByRole("button", { name }) as HTMLButtonElement;

beforeEach(() => {
  state.value = usual;
  dialog.value = null;
  newVersion.value = null;
  toasts.value = [];
  logs.value = [];
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

// ---- the start screen ----

test("the list says how many are connected, and each name and status", () => {
  render(<StartScreen />);
  expect(screen.getByText("1 connected")).toBeTruthy();
  const phones = within(screen.getByRole("region", { name: "Phones" }));
  expect(phones.getByText("Office phone")).toBeTruthy();
  expect(phones.getByText("Connected by USB")).toBeTruthy();
  expect(document.body.textContent).not.toMatch(/battery/i);
});

test("an emulator that is off can be started", () => {
  const start = answer("startEmulator", null);
  render(<StartScreen />);
  fireEvent.click(button("Start"));
  expect(start).toHaveBeenCalledWith("EMU");
});

test("quick start is a switch, and the saved state shows its size and can be cleared", () => {
  const quick = answer("setQuickStart", null);
  const clear = answer("clearSavedState", null);
  render(<StartScreen />);
  fireEvent.click(button("More for Test phone"));
  const choice = screen.getByLabelText("Quick start") as HTMLInputElement;
  expect(choice.checked).toBe(false);
  fireEvent.click(choice);
  expect(quick).toHaveBeenCalledWith("EMU", true);
  fireEvent.click(button("Clear saved state (2.1 GB)"));
  expect(clear).toHaveBeenCalledWith("EMU");
});

test.each([
  ["Delete emulator…", "Delete emulator", "Keep it", "deleteEmulator"],
  ["Wipe all data…", "Wipe all data", "Keep the data", "wipeEmulator"],
] as const)("%s asks first", async (entry, yes, no, call) => {
  const act = answer(call, null);
  render(
    <>
      <StartScreen />
      <Dialogs />
    </>,
  );
  fireEvent.click(button("More for Test phone"));
  fireEvent.click(button(entry));
  const first = within(await screen.findByRole("dialog"));
  expect(first.getByText(/cannot be undone/)).toBeTruthy();
  fireEvent.click(first.getByRole("button", { name: no }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(act).not.toHaveBeenCalled();

  fireEvent.click(button("More for Test phone"));
  fireEvent.click(button(entry));
  fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: yes }));
  await waitFor(() => expect(act).toHaveBeenCalledWith("EMU"));
});

test("a phone can get another name and leave the list", async () => {
  const rename = answer("renamePhone", null);
  const remove = answer("removePhone", null);
  render(
    <>
      <StartScreen />
      <Dialogs />
    </>,
  );
  fireEvent.click(button("More for Office phone"));
  fireEvent.click(button("Rename…"));
  fireEvent.input(await screen.findByLabelText("Name"), { target: { value: "Mine" } });
  fireEvent.click(button("Save"));
  await waitFor(() => expect(rename).toHaveBeenCalledWith("PHONE", "Mine"));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  fireEvent.click(button("More for Office phone"));
  fireEvent.click(button("Remove from the list…"));
  fireEvent.click(await screen.findByRole("button", { name: "Remove phone" }));
  await waitFor(() => expect(remove).toHaveBeenCalledWith("PHONE"));
});

test("a phone that Linux does not allow can be allowed after a yes", async () => {
  state.value = { ...usual, devices: [{ ...phone, name: "New phone", status: "blocked", ready: false }] };
  answer("usbCommand", "echo 'rule' | sudo tee file");
  const allow = answer("allowUsb", null);
  render(
    <>
      <StartScreen />
      <Dialogs />
    </>,
  );
  expect(screen.getByText("This computer does not allow it yet")).toBeTruthy();
  fireEvent.click(button("Fix"));
  expect(await screen.findByText("echo 'rule' | sudo tee file")).toBeTruthy();
  expect(allow).not.toHaveBeenCalled();
  fireEvent.click(button("Add the rule"));
  await waitFor(() => expect(allow).toHaveBeenCalled());
  await waitFor(() => expect(dialog.value).toBeNull());
});

// ---- downloads ----

const part = (id: string, name: string, installed: boolean, size: number | null = null) => ({
  id,
  name,
  installed,
  version: installed ? "36.0.0" : null,
  size,
});
const adb = part("platform-tools", "Platform tools", false, 9_400_000);
const needed = { packages: ["platform-tools"], size: 9_400_000, terms: "", parts: [adb] };
const nothing = { packages: [], size: 0, terms: "", parts: [] };
const folder = "/home/me/Android/Sdk";

/** What the list says, row by row. */
const rows = () => screen.getAllByRole("listitem").map((row) => row.textContent);

beforeEach(() => {
  answer("tools", {
    folder,
    found: false,
    parts: [adb, part("emulator", "Android Emulator", false), part("", "Android version for an emulator", false)],
  });
  answer("toolsSeen", null);
});

test("shows at the start which Android tools are here already, until that was seen", async () => {
  answer("tools", {
    folder,
    found: true,
    parts: [part("platform-tools", "Platform tools", true), part("emulator", "Android Emulator", false)],
  });
  const seen = answer("toolsSeen", null);
  handle({ type: "state", ...usual, settings: { ...usual.settings, toolsSeen: false } });
  const { container } = render(<StartScreen />);
  await screen.findByText(/found in \/home\/me\/Android\/Sdk/);
  const note = container.querySelector(".notice")?.textContent;
  expect(note).toContain("Already here: Platform tools.");
  expect(note).toContain("Needs installing for emulators: Android Emulator.");
  fireEvent.click(button("OK"));
  expect(seen).toHaveBeenCalled();
  act(() => handle({ type: "state", ...usual }));
  expect(container.querySelector(".notice")).toBeNull();
});

test("a computer with some of the Android tools shows what is here and what is missing", async () => {
  const list = (size: number | null) => ({
    folder,
    found: true,
    parts: [
      part("platform-tools", "Platform tools", true),
      part("emulator", "Android Emulator", false, size),
      part("", "Android version for an emulator", false, size),
    ],
  });
  vi.spyOn(api, "tools").mockImplementation(async (sizes) => list(sizes ? 400_000_000 : null));
  answer("offer", nothing);
  const install = answer("install", null);
  const seen = answer("toolsSeen", null);
  answer("models", []);
  answer("androidVersions", []);
  dialog.value = { name: "tools" };
  render(<Dialogs />);
  expect(
    await screen.findByText(/Found in \/home\/me\/Android\/Sdk.*does not download it again or change it/),
  ).toBeTruthy();
  await waitFor(() =>
    expect(rows()).toEqual([
      "Platform tools 36.0.0Already here",
      "Android EmulatorNeeds installing, 400 MB",
      "Android version for an emulatorNeeds installing, about 400 MB",
    ]),
  );
  expect(seen).toHaveBeenCalled();
  expect(screen.queryByRole("button", { name: "Accept and download" })).toBeNull();
  fireEvent.click(button("Create an emulator"));
  expect(dialog.value).toEqual({ name: "create" });
  expect(install).not.toHaveBeenCalled();
});

test("a computer with all the Android tools has nothing to install", async () => {
  answer("tools", {
    folder,
    found: true,
    parts: [part("platform-tools", "Platform tools", true), part("emulator", "Android Emulator", true)],
  });
  answer("offer", nothing);
  dialog.value = { name: "tools" };
  render(<Dialogs />);
  fireEvent.click(await screen.findByRole("button", { name: "Done" }));
  expect(dialog.value).toBeNull();
});

test("a computer without the Android tools lists what needs installing", async () => {
  answer("offer", needed);
  dialog.value = { name: "tools" };
  render(<Dialogs />);
  expect(await screen.findByText(/They are not on this computer yet/)).toBeTruthy();
  expect(rows()).toEqual([
    "Platform toolsNeeds installing, 9.4 MB",
    "Android EmulatorNeeds installing",
    "Android version for an emulatorNeeds installing",
  ]);
});

test("the Android tools are downloaded only after showing the size and a yes", async () => {
  answer("offer", { ...needed, terms: "Google's terms" });
  const install = answer("install", null);
  dialog.value = { name: "tools" };
  render(<Dialogs />);
  expect(await screen.findByText(/9\.4 MB download from Google.*\/home\/me\/Android\/Sdk/)).toBeTruthy();
  expect(install).not.toHaveBeenCalled();
  fireEvent.click(button("Accept and download"));
  await waitFor(() => expect(install).toHaveBeenCalledWith(["platform-tools"]));
  await waitFor(() => expect(dialog.value).toBeNull());
});

test("Android tools in an unusual place can be used instead of a download", async () => {
  answer("offer", { ...needed });
  const choose = vi.spyOn(api, "chooseToolsFolder").mockRejectedValueOnce("There are no Android tools in that folder");
  dialog.value = { name: "tools" };
  render(<Dialogs />);
  fireEvent.input(await screen.findByLabelText("Folder with the Android tools"), { target: { value: "/data/sdk" } });
  fireEvent.click(button("Use it"));
  expect((await screen.findByRole("alert")).textContent).toContain("no Android tools");
  choose.mockResolvedValueOnce(undefined);
  fireEvent.click(button("Use it"));
  await waitFor(() => expect(dialog.value).toBeNull());
  expect(choose).toHaveBeenLastCalledWith("/data/sdk");
});

test("a failed download says why and can be tried again", async () => {
  answer("offer", { ...needed });
  vi.spyOn(api, "install").mockRejectedValue("The internet connection was lost. Try again to go on from there");
  dialog.value = { name: "tools" };
  render(<Dialogs />);
  fireEvent.click(await screen.findByRole("button", { name: "Accept and download" }));
  expect((await screen.findByRole("alert")).textContent).toContain("Try again");
  expect(button("Accept and download").disabled).toBe(false);
});

const versions = [
  { image: "system-images;android-36;google_apis;x86_64", name: "Android 16", installed: false },
  { image: "system-images;android-34;google_apis;x86_64", name: "Android 14", installed: false },
];

test("a new emulator has sensible values filled in, and asks before its download", async () => {
  answer("models", [
    { id: "small_phone", name: "Small phone" },
    { id: "medium_phone", name: "Medium phone" },
  ]);
  answer("androidVersions", versions);
  const offer = answer("offer", {
    packages: ["emulator", versions[0]?.image],
    size: 2_255_000_000,
    terms: "Terms",
    parts: [part("platform-tools", "Platform tools", true), part("emulator", "Android Emulator", false, 400_000_000)],
  });
  const install = answer("install", null);
  const create = answer("createEmulator", "Medium_phone_16");
  dialog.value = { name: "create" };
  render(<Dialogs />);
  expect(await screen.findByText(/What needs installing is a 2\.\d+ GB download/)).toBeTruthy();
  expect(rows()).toEqual(["Platform tools 36.0.0Already here", "Android EmulatorNeeds installing, 400 MB"]);
  const value = (label: string) => (screen.getByLabelText(label) as HTMLInputElement).value;
  expect(value("Name")).toBe("Medium phone 16");
  expect([value("Phone model"), value("RAM"), value("Storage")]).toEqual(["medium_phone", "2", "6"]);
  expect(install).not.toHaveBeenCalled();

  fireEvent.change(screen.getByLabelText("Android version"), { target: { value: versions[1]?.image } });
  await waitFor(() => expect(offer).toHaveBeenLastCalledWith(true, versions[1]?.image));
  expect(value("Name")).toBe("Medium phone 14");
  fireEvent.change(screen.getByLabelText("RAM"), { target: { value: "4" } });
  fireEvent.click(await screen.findByRole("button", { name: "Accept, download and create" }));
  await waitFor(() => expect(create).toHaveBeenCalled());
  expect(install).toHaveBeenCalled();
  expect(create.mock.calls[0]?.[0]).toMatchObject({
    name: "Medium phone 14",
    image: versions[1]?.image,
    ramGb: 4,
    storageGb: 6,
    quickStart: false,
  });
});

test("a newer version is installed only after a yes", async () => {
  newVersion.value = {
    version: "1.1.0",
    notes: "- Faster",
    page: "https://p",
    url: "https://f",
    size: 5e6,
    checksum: "",
  };
  const update = answer("update", "reopen");
  render(
    <>
      <StartScreen />
      <Dialogs />
    </>,
  );
  expect(screen.getByText(/DroidDock 1\.1\.0 is ready/)).toBeTruthy();
  fireEvent.click(button("See what is new"));
  expect(await screen.findByText("- Faster")).toBeTruthy();
  expect(update).not.toHaveBeenCalled();
  fireEvent.click(button(/^Download and install/));
  expect(await screen.findByText(/is in place/)).toBeTruthy();
  expect(update).toHaveBeenCalledTimes(1);
});

// ---- the device screen ----

const line = (id: number, level: "info" | "error", text: string) => ({
  id,
  time: "00:54:02",
  level,
  tag: "flutter",
  text,
});

test("logs can be searched, and can show only errors", () => {
  const all = answer("showAllLogs", null);
  logs.value = [line(1, "info", "Loaded list"), line(2, "error", "No internet"), line(3, "info", "Saved")];
  render(<Logs device={phone} />);
  expect(all).toHaveBeenLastCalledWith("PHONE", false);
  const shown = () => screen.getByRole("log").querySelectorAll(".log").length;
  expect(shown()).toBe(3);
  fireEvent.input(screen.getByLabelText("Search logs"), { target: { value: "LOADED" } });
  expect(shown()).toBe(1);
  fireEvent.input(screen.getByLabelText("Search logs"), { target: { value: "" } });
  fireEvent.click(screen.getByLabelText("Errors only"));
  expect(screen.getByRole("log").textContent).toContain("No internet");
  expect(shown()).toBe(1);
  fireEvent.change(screen.getByLabelText("Whose logs to show"), { target: { value: "phone" } });
  expect(all).toHaveBeenLastCalledWith("PHONE", true);
});

test("copies every log line that the search and the filter leave, not only those drawn", async () => {
  answer("showAllLogs", null);
  const copy = answer("copy", null);
  logs.value = [
    line(0, "error", "No internet"),
    ...Array.from({ length: 1000 }, (_, i) => line(i + 1, "info", `Item ${i}`)),
  ];
  render(<Logs device={phone} />);
  fireEvent.click(button("Copy all logs"));
  await waitFor(() => expect(button("Copied")).toBeTruthy());
  const text = copy.mock.calls[0]?.[0] as string;
  expect(text.split("\n")).toHaveLength(1001);
  expect(text.startsWith("00:54:02 Error flutter: No internet\n00:54:02 Info flutter: Item 0\n")).toBe(true);
  fireEvent.click(screen.getByLabelText("Errors only"));
  fireEvent.click(button("Copied"));
  expect(copy).toHaveBeenLastCalledWith("00:54:02 Error flutter: No internet");
  fireEvent.input(screen.getByLabelText("Search logs"), { target: { value: "nothing like this" } });
  expect(screen.getByText("No line matches.")).toBeTruthy();
});

test("an app can be pinned", () => {
  const pin = answer("pinApp", null);
  render(<PinButton device={phone} />);
  fireEvent.click(button("Pin this app"));
  expect(pin).toHaveBeenCalledWith("PHONE", true);
});

test("a tap on a crash copies the error, and the list keeps it", async () => {
  const copy = answer("copy", null);
  state.value = { ...usual, notifications: [crash] };
  handle({ type: "notification", ...crash });
  render(
    <>
      <Toasts />
      <NotificationPanel />
    </>,
  );
  fireEvent.click(document.querySelector(".toast-crash") as HTMLElement);
  await waitFor(() => expect(copy).toHaveBeenCalledWith(crash.details));
  const panel = within(screen.getByRole("region", { name: "Notifications" }));
  expect(panel.getByText("Shop stopped")).toBeTruthy();
  expect(panel.getByText(/Office phone/)).toBeTruthy();
});
