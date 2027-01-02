// The live screen of one device: video in, clicks and keys out.
import type { RefObject } from "preact";
import { useEffect, useRef, useState } from "preact/hooks";
import { api, type Codec, type Control, type Device, type FrameRate } from "../api";
import { errorText } from "../format";
import { Button } from "../ui";
import { isPaste, keyMessage, pointIn, scrollSteps } from "./input";
import { Pace } from "./pace";
import { Player, playable } from "./player";

export type Send = (message: Control) => void;

interface Stream {
  player: Player;
  id: Promise<number>;
  fps: number;
  size: number;
  /** The size of its picture. The device ignores clicks that name another. */
  picture: { width: number; height: number };
}

const CANNOT_PLAY = "This computer could not play the video from the device.";
const CODEC_NAMES: Record<Codec, string> = { h264: "H.264", vp8: "VP8" };
const USUAL = { width: 1080, height: 2400 };

/** The picture is asked for at about the size it is shown, never larger. */
export function wantedSize(height: number, width: number, density: number): number {
  return Math.ceil((Math.max(height, width) * density) / 160) * 160;
}

interface Props {
  device: Device;
  frameRate: FrameRate;
  /** The space there is for the picture. */
  room: { width: number; height: number };
  send: RefObject<Send>;
}

export function LiveScreen({ device, frameRate, room, send }: Props) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const keys = useRef<HTMLTextAreaElement>(null);
  const [picture, setPicture] = useState(USUAL);
  const [shown, setShown] = useState(false);
  const [problem, setProblem] = useState("");
  const [attemptNumber, setAttempt] = useState(0);
  const live = useRef<Stream | null>(null);
  /** The stream that got the mouse button's press. It gets the release too. */
  const holding = useRef<Stream | null>(null);

  const scale = Math.min(room.width / picture.width, room.height / picture.height);
  const width = Math.max(1, Math.floor(picture.width * scale));
  const height = Math.max(1, Math.floor(picture.height * scale));
  const size = wantedSize(height, width, window.devicePixelRatio || 1);
  const wanted = useRef({ size, frameRate });
  wanted.current = { size, frameRate };
  const hasRoom = room.height > 0;

  useEffect(() => {
    if (!device.ready || !hasRoom) return;
    let ended = false;
    let retry: ReturnType<typeof setTimeout> | undefined;
    let next: Stream | null = null;
    const pace = new Pace();
    let codecs: Codec[] = [];
    const reasons: string[] = [];

    const close = (stream: Stream | null) => {
      if (!stream) return;
      stream.player.close();
      stream.id.then(api.closeScreen).catch(() => {});
    };
    /** A stream that was replaced stays for a moment, so that no click that is
     * still on its way gets lost. */
    const retire = (stream: Stream | null) => {
      if (!stream) return;
      stream.player.close();
      const end = () => {
        if (holding.current === stream) setTimeout(end, 200);
        else stream.id.then(api.closeScreen).catch(() => {});
      };
      setTimeout(end, 1000);
    };
    const fps = () => (wanted.current.frameRate === "auto" ? pace.rate : Number(wanted.current.frameRate));
    const again = (wait: number) => {
      clearTimeout(retry);
      if (!ended) retry = setTimeout(open, wait);
    };

    // A new stream starts while the old one still shows, so a change of size
    // or speed is not seen.
    const open = () => {
      const target = canvas.current;
      const codec = codecs[0];
      if (ended || !target || !codec || next) return;
      const stream: Stream = {
        player: null as unknown as Player,
        id: Promise.resolve(0),
        fps: fps(),
        size: wanted.current.size,
        picture: USUAL,
      };
      next = stream;
      const drop = () => {
        if (next === stream) next = null;
        if (live.current === stream) live.current = null;
        close(stream);
      };
      stream.player = new Player(target, {
        onSize: (width, height) => {
          stream.picture = { width, height };
          if (live.current === stream || !live.current) setPicture(stream.picture);
        },
        onStart: () => {
          retire(live.current);
          live.current = stream;
          next = null;
          setPicture(stream.picture);
          setShown(true);
          setProblem("");
        },
        onEnd: () => {
          drop();
          again(800);
        },
        onFail: (reason) => {
          // This computer cannot play it after all. Try the other kind.
          drop();
          reasons.push(`${CODEC_NAMES[codec]}: ${reason}`);
          codecs = codecs.slice(1);
          if (codecs.length > 0) again(0);
          else setProblem([CANNOT_PLAY, ...reasons].join("\n"));
        },
      });
      stream.id = api.openScreen(device.id, stream.size, stream.fps, codec, (data) => stream.player.push(data));
      stream.id.catch((error) => {
        drop();
        reasons.push(`${CODEC_NAMES[codec]}: ${errorText(error)}`);
        if (codecs.length > 1) {
          codecs = codecs.slice(1);
          again(0);
        } else if (!live.current) {
          setProblem(reasons.length > 1 ? [CANNOT_PLAY, ...reasons].join("\n") : errorText(error));
        }
      });
    };

    playable().then((found) => {
      codecs = found;
      if (found.length === 0) {
        api.videoHelp().then(setProblem, () => setProblem(CANNOT_PLAY));
      }
      open();
    });

    const clock = setInterval(() => {
      const stream = live.current;
      if (!stream || next || holding.current) return;
      pace.add(stream.player.takeSecond());
      const sizeIsOff = Math.abs(wanted.current.size - stream.size) > stream.size * 0.2;
      if (sizeIsOff || fps() !== stream.fps) open();
    }, 1000);

    return () => {
      ended = true;
      clearTimeout(retry);
      clearInterval(clock);
      close(next);
      close(live.current);
      live.current = null;
      setShown(false);
    };
  }, [device.id, device.ready, hasRoom, attemptNumber]);

  send.current = (message) => {
    const stream = (message.type === "touch" && holding.current) || live.current;
    stream?.id.then((id) => api.control(id, message)).catch(() => {});
  };
  const control = (message: Control) => send.current?.(message);

  // ---- mouse ----
  const pressed = useRef(false);
  const moving = useRef<PointerEvent | null>(null);
  const place = (event: MouseEvent) =>
    pointIn(
      (canvas.current as HTMLCanvasElement).getBoundingClientRect(),
      (holding.current ?? live.current)?.picture ?? picture,
      event,
    );

  const onPointerDown = (event: PointerEvent) => {
    keys.current?.focus({ preventScroll: true });
    event.preventDefault();
    if (event.button === 2) return control({ type: "back" });
    if (event.button !== 0) return;
    pressed.current = true;
    holding.current = live.current;
    canvas.current?.setPointerCapture(event.pointerId);
    control({ type: "touch", touch: "down", at: place(event) });
  };
  const sendMove = () => {
    const event = moving.current;
    moving.current = null;
    if (event && pressed.current) control({ type: "touch", touch: "move", at: place(event) });
  };
  const onPointerMove = (event: PointerEvent) => {
    if (!pressed.current) return;
    // At most one message for each picture the computer shows.
    if (!moving.current) requestAnimationFrame(sendMove);
    moving.current = event;
  };
  const onPointerUp = (event: PointerEvent) => {
    if (!pressed.current) return;
    sendMove();
    pressed.current = false;
    control({ type: "touch", touch: "up", at: place(event) });
    holding.current = null;
  };
  const onWheel = (event: WheelEvent) => {
    event.preventDefault();
    control({ type: "scroll", at: place(event), ...scrollSteps(event) });
  };

  // ---- keyboard ----
  const onKey = (event: KeyboardEvent, down: boolean) => {
    if (event.isComposing) return;
    if (isPaste(event)) {
      event.preventDefault();
      if (down && !event.repeat)
        api.paste().then(
          (text) => control({ type: "paste", text }),
          () => {},
        );
      return;
    }
    const message = keyMessage(event, down, event.repeat ? 1 : 0);
    if (message) {
      event.preventDefault();
      event.stopPropagation();
      control(message);
    }
  };
  // Letters come through a hidden text field, so every keyboard layout and
  // language works, Hindi included.
  const takeText = (field: HTMLTextAreaElement) => {
    const text = field.value;
    field.value = "";
    if (text) control({ type: "text", text });
  };

  const message = !device.ready
    ? device.kind === "phone"
      ? `${device.name} disconnected. It reconnects by itself when it is back.`
      : `${device.name} is off.`
    : problem;

  return (
    <div class="phone" style={{ width: `${width + 16}px`, height: `${height + 16}px` }}>
      <canvas
        ref={canvas}
        width={picture.width}
        height={picture.height}
        role="img"
        aria-label={`Live screen of ${device.name}`}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onPointerCancel={onPointerUp}
        onWheel={onWheel}
        onContextMenu={(e) => e.preventDefault()}
      />
      <textarea
        ref={keys}
        class="phone-keys"
        aria-label={`Type on ${device.name}`}
        autocomplete="off"
        autocapitalize="off"
        spellcheck={false}
        onKeyDown={(e) => onKey(e, true)}
        onKeyUp={(e) => onKey(e, false)}
        onInput={(e) => {
          if (!(e as unknown as InputEvent).isComposing) takeText(e.currentTarget);
        }}
        onCompositionEnd={(e) => takeText(e.currentTarget)}
      />
      {(message || !shown) && (
        <div class="phone-note" role="status">
          <p>{message || "Opening the screen"}</p>
          {device.ready && problem && (
            <Button
              onClick={() => {
                setProblem("");
                setAttempt(attemptNumber + 1);
              }}
            >
              Try again
            </Button>
          )}
        </div>
      )}
    </div>
  );
}
