// The live screen, with a player that plays when the test says so.
import { act, cleanup, fireEvent, render, waitFor } from "@testing-library/preact";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Device } from "../api";
import { LiveScreen } from "./live-screen";
import type { PlayerEvents } from "./player";

const players = vi.hoisted(() => [] as PlayerEvents[]);
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(async () => null), Channel: class {} }));
vi.mock("./player", async (original) => ({
  ...(await original<object>()),
  playable: async () => ["h264", "vp8"],
  Player: class {
    constructor(_: unknown, events: PlayerEvents) {
      players.push(events);
    }
    push() {}
    close() {}
    takeSecond() {
      return { arrived: 30, dropped: 0, delay: 1 };
    }
  },
}));

afterEach(() => {
  cleanup();
  players.length = 0;
  vi.restoreAllMocks();
});

const device = { id: "PHONE", kind: "phone", name: "Phone", android: "14", ready: true } as Device;

test("a click goes to the picture that shows, in that picture's size, while another stream starts", async () => {
  let opened = 0;
  vi.spyOn(api, "openScreen").mockImplementation((async () => ++opened) as never);
  const control = vi.spyOn(api, "control").mockImplementation((async () => {}) as never);
  const props = { device, frameRate: "60" as const, send: { current: () => {} } };
  const view = render(<LiveScreen {...props} room={{ width: 400, height: 800 }} />);
  await waitFor(() => expect(players).toHaveLength(1));
  players[0]?.onSize(360, 800);
  players[0]?.onStart();
  // A larger window asks for a larger picture.
  view.rerender(<LiveScreen {...props} room={{ width: 900, height: 2000 }} />);
  await waitFor(() => expect(players).toHaveLength(2), { timeout: 3000 });
  await act(() => players[1]?.onSize(900, 2000));

  const canvas = view.container.querySelector("canvas") as HTMLCanvasElement;
  canvas.setPointerCapture = () => {};
  const press = () => {
    fireEvent.pointerDown(canvas, { button: 0, pointerId: 1 });
    fireEvent.pointerUp(canvas, { button: 0, pointerId: 1 });
  };
  press();
  await waitFor(() => expect(control).toHaveBeenCalledTimes(2));
  await act(() => players[1]?.onStart());
  press();
  await waitFor(() => expect(control).toHaveBeenCalledTimes(4));
  const seen = control.mock.calls.map(([id, message]) => [id, "at" in message ? message.at.width : null]);
  expect(seen).toEqual([
    [1, 360],
    [1, 360],
    [2, 900],
    [2, 900],
  ]);
});

test("tries the other kind of video when one fails, and says why when none works", async () => {
  const open = vi.spyOn(api, "openScreen").mockImplementation((async () => 1) as never);
  const view = render(
    <LiveScreen device={device} frameRate="60" send={{ current: () => {} }} room={{ width: 400, height: 800 }} />,
  );
  await waitFor(() => expect(players).toHaveLength(1));
  await act(() => players[0]?.onFail("Decode error"));
  await waitFor(() => expect(players).toHaveLength(2));
  expect(open.mock.calls.map((call) => call[3])).toEqual(["h264", "vp8"]);
  expect(view.container.textContent).not.toContain("could not play");
  await act(() => players[1]?.onFail("no picture came out"));
  expect(view.container.textContent).toContain(
    "This computer could not play the video from the device.\nH.264: Decode error\nVP8: no picture came out",
  );
});
