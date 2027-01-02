// Plays the video that a device sends, on a canvas.
import type { Codec } from "../api";

const SIZE = 0;
const CODEC = 1;
const FULL = 2;
const CHANGE = 3;
const ENDED = 4;

/** A decoder that took this many pictures, for this long, and gave none back
 * does not work, even if it reports no error. */
const ENOUGH = 10;
const PATIENCE = 4000;

export interface PlayerEvents {
  onSize(width: number, height: number): void;
  /** The first picture is on the canvas. */
  onStart(): void;
  onEnd(): void;
  /** This computer cannot play this kind of video. */
  onFail(reason: string): void;
}

export class Player {
  /** Counters for one second, read and emptied by `takeSecond`. */
  private arrived = 0;
  private dropped = 0;
  private delays: number[] = [];

  private decoder: VideoDecoder | null = null;
  private waiting: VideoFrame | null = null;
  private drawing = 0;
  private sentAt = new Map<number, number>();
  private needsFull = true;
  private started = false;
  private closed = false;
  private size = { width: 0, height: 0 };
  private firstAt = 0;
  private taken = 0;
  private works = false;

  constructor(
    private canvas: HTMLCanvasElement,
    private events: PlayerEvents,
  ) {}

  push(data: ArrayBuffer) {
    if (this.closed) return;
    const view = new DataView(data);
    switch (view.getUint8(0)) {
      case SIZE:
        this.size = { width: view.getUint32(1), height: view.getUint32(5) };
        this.events.onSize(this.size.width, this.size.height);
        break;
      case CODEC: {
        const end = new Uint8Array(data).indexOf(0, 1);
        this.configure(new TextDecoder().decode(new Uint8Array(data, 1, end - 1)), data.slice(end + 1));
        break;
      }
      case FULL:
      case CHANGE:
        this.decode(view.getUint8(0) === FULL, Number(view.getBigUint64(1)), new Uint8Array(data, 9));
        break;
      case ENDED:
        this.events.onEnd();
        break;
    }
  }

  private configure(codec: string, description: ArrayBuffer) {
    this.needsFull = true;
    if (!this.decoder || this.decoder.state === "closed") {
      this.decoder = new VideoDecoder({
        output: (frame) => this.show(frame),
        error: (error) => this.fail(error.message),
      });
    }
    try {
      // Some decoders refuse a video without its size or its description:
      // Intel's for VP8, and OpenH264 for H.264.
      this.decoder.configure({
        codec,
        codedWidth: this.size.width,
        codedHeight: this.size.height,
        ...(description.byteLength > 0 && { description }),
        optimizeForLatency: true,
      });
    } catch (error) {
      this.fail(String(error));
    }
  }

  private decode(full: boolean, timestamp: number, data: Uint8Array<ArrayBuffer>) {
    if (this.decoder?.state !== "configured") return;
    if (this.needsFull && !full) return;
    this.needsFull = false;
    this.arrived += 1;
    const now = performance.now();
    this.sentAt.set(timestamp, now);
    if (!this.works) {
      this.firstAt ||= now;
      this.taken += 1;
      if (this.taken > ENOUGH && now - this.firstAt > PATIENCE) return this.fail("no picture came out");
    }
    try {
      this.decoder.decode(new EncodedVideoChunk({ type: full ? "key" : "delta", timestamp, data }));
    } catch (error) {
      this.fail(String(error));
    }
  }

  private show(frame: VideoFrame) {
    if (this.closed) return frame.close();
    this.works = true;
    // Only the newest picture matters. An older one that is still waiting
    // would just add delay.
    if (this.waiting) {
      this.waiting.close();
      this.dropped += 1;
    }
    this.waiting = frame;
    if (!this.drawing) this.drawing = requestAnimationFrame(() => this.draw());
  }

  private draw() {
    this.drawing = 0;
    const frame = this.waiting;
    this.waiting = null;
    if (!frame || this.closed) return;
    const { displayWidth, displayHeight } = frame;
    if (this.canvas.width !== displayWidth || this.canvas.height !== displayHeight) {
      this.canvas.width = displayWidth;
      this.canvas.height = displayHeight;
    }
    this.canvas.getContext("2d", { alpha: false, desynchronized: true })?.drawImage(frame, 0, 0);
    const sent = this.sentAt.get(frame.timestamp);
    if (sent !== undefined) this.delays.push(performance.now() - sent);
    for (const time of this.sentAt.keys()) if (time <= frame.timestamp) this.sentAt.delete(time);
    frame.close();
    if (!this.started) {
      this.started = true;
      this.events.onStart();
    }
  }

  takeSecond() {
    const delay = this.delays.length ? this.delays.reduce((a, b) => a + b, 0) / this.delays.length : 0;
    const second = { arrived: this.arrived, dropped: this.dropped, delay };
    this.arrived = 0;
    this.dropped = 0;
    this.delays = [];
    return second;
  }

  private fail(reason: string) {
    if (this.closed) return;
    this.close();
    this.events.onFail(reason);
  }

  close() {
    this.closed = true;
    cancelAnimationFrame(this.drawing);
    this.waiting?.close();
    this.waiting = null;
    if (this.decoder && this.decoder.state !== "closed") this.decoder.close();
    this.decoder = null;
  }
}

/** Which kinds of video this computer can play, best first. */
export async function playable(): Promise<Codec[]> {
  if (typeof VideoDecoder === "undefined") return [];
  const kinds: [Codec, string][] = [
    ["h264", "avc1.640028"],
    ["vp8", "vp8"],
  ];
  const found: Codec[] = [];
  for (const [codec, name] of kinds) {
    try {
      const answer = await VideoDecoder.isConfigSupported({ codec: name, optimizeForLatency: true });
      if (answer.supported) found.push(codec);
    } catch {
      // Not this one.
    }
  }
  return found;
}
