// The player, with a decoder that behaves as some computers' decoders do.
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { Player } from "./player";

interface Callbacks {
  output(frame: unknown): void;
  error(error: Error): void;
}

const made: FakeDecoder[] = [];
let onDecode: (decoder: FakeDecoder) => void = () => {};

class FakeDecoder {
  state = "unconfigured";
  config: VideoDecoderConfig | undefined;
  chunks: { type: string; data: Uint8Array }[] = [];
  constructor(readonly callbacks: Callbacks) {
    made.push(this);
  }
  configure(config: VideoDecoderConfig) {
    this.state = "configured";
    this.config = config;
  }
  decode(chunk: { type: string; data: Uint8Array }) {
    this.chunks.push(chunk);
    onDecode(this);
  }
  close() {
    this.state = "closed";
  }
}

const message = (...parts: (number | string | number[])[]) =>
  new Uint8Array(parts.flatMap((p) => (typeof p === "string" ? [...new TextEncoder().encode(p)] : p))).buffer;
const size = message(0, [0, 0, 2, 0x50], [0, 0, 5, 0]);
const picture = (kind: number) => message(kind, [0, 0, 0, 0, 0, 0, 0, 7], [0, 0, 0, 1, 0x65]);

beforeEach(() => {
  made.length = 0;
  onDecode = () => {};
  vi.useFakeTimers();
  vi.stubGlobal("VideoDecoder", FakeDecoder);
  vi.stubGlobal(
    "EncodedVideoChunk",
    class {
      constructor(init: object) {
        Object.assign(this, init);
      }
    },
  );
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

const play = () => {
  const events = { onSize: vi.fn(), onStart: vi.fn(), onEnd: vi.fn(), onFail: vi.fn() };
  return { events, player: new Player(document.createElement("canvas"), events) };
};

test("tells the decoder the size and, for H.264, the description", () => {
  const { player } = play();
  player.push(size);
  player.push(message(1, "avc1.640028", 0, [1, 0x64, 0, 0x28]));
  const { description, ...config } = made[0]?.config ?? {};
  expect(config).toEqual({ codec: "avc1.640028", codedWidth: 592, codedHeight: 1280, optimizeForLatency: true });
  expect([...new Uint8Array(description as ArrayBuffer)]).toEqual([1, 0x64, 0, 0x28]);
  player.push(picture(2));
  expect(made[0]?.chunks[0]).toMatchObject({ type: "key", timestamp: 7, data: new Uint8Array([0, 0, 0, 1, 0x65]) });
});

test("a turned phone gives the decoder its new size", () => {
  const { player } = play();
  player.push(size);
  player.push(message(1, "vp8", 0));
  player.push(message(0, [0, 0, 5, 0], [0, 0, 2, 0x50]));
  player.push(message(1, "vp8", 0));
  expect(made).toHaveLength(1);
  expect(made[0]?.config).toEqual({ codec: "vp8", codedWidth: 1280, codedHeight: 592, optimizeForLatency: true });
});

test("passes on the reason when a decoder that said it works then fails", () => {
  onDecode = (decoder) => decoder.callbacks.error(new Error("Decode error"));
  const { player, events } = play();
  player.push(size);
  player.push(message(1, "vp8", 0));
  player.push(picture(2));
  expect(events.onFail).toHaveBeenCalledExactlyOnceWith("Decode error");
});

test("gives up on a decoder that takes pictures and never gives one back", () => {
  const { player, events } = play();
  player.push(size);
  player.push(message(1, "vp8", 0));
  player.push(picture(2));
  for (let i = 0; i < 30; i += 1) {
    vi.advanceTimersByTime(100);
    player.push(picture(3));
  }
  expect(events.onFail).not.toHaveBeenCalled();
  for (let i = 0; i < 15; i += 1) {
    vi.advanceTimersByTime(100);
    player.push(picture(3));
  }
  expect(events.onFail).toHaveBeenCalledExactlyOnceWith("no picture came out");
});
