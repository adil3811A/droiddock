// The device screen: the live phone on the left, its app on the right.
import { useEffect, useRef, useState } from "preact/hooks";
import { api, type Device } from "../api";
import { seconds } from "../format";
import { Icon, type IconName } from "../icons";
import { LiveScreen, type Send } from "../live/live-screen";
import { CopyError } from "../notifications";
import { attempt, cpu, memory, state } from "../store";
import { DeviceStatus, useDismiss } from "../ui";
import { Chart } from "./charts";
import { LocationBox } from "./location";
import { Logs, PinButton } from "./logs";

export function DeviceScreen({ device }: { device: Device }) {
  return (
    <main class="device-screen">
      <LiveSide device={device} />
      <AppSide device={device} />
    </main>
  );
}

// ---- left: the live screen and its buttons ----

function LiveSide({ device }: { device: Device }) {
  const side = useRef<HTMLDivElement>(null);
  const send = useRef<Send>(() => {});
  const [room, setRoom] = useState({ width: 0, height: 0 });
  const [placing, setPlacing] = useState(false);
  const inside = useDismiss(placing, () => setPlacing(false));

  useEffect(() => {
    const measure = () => {
      const page = { width: window.innerWidth, height: window.innerHeight };
      // Top bar, status line and the space around take 124 in all. A narrow
      // window puts the logs below, so the phone gets the full width.
      const isNarrow = page.width < 940;
      const height = Math.max(320, page.height - 48 - 40 - 36 - 16);
      const width = (isNarrow ? page.width : page.width * 0.56) - 40 - 84 - 16 - 16;
      setRoom({ width: Math.max(160, width), height });
    };
    measure();
    window.addEventListener("resize", measure);
    return () => window.removeEventListener("resize", measure);
  }, []);

  const off = !device.ready;
  return (
    <div class="live" ref={side}>
      <div class="live-head">
        <DeviceStatus device={device} />
        <span>{`Click or type to use the ${device.kind}`}</span>
      </div>
      <div class="live-body">
        <LiveScreen device={device} frameRate={state.value?.settings.frameRate ?? "auto"} room={room} send={send} />
        <div class="controls">
          <ControlButton
            icon="rotate"
            text="Rotate"
            disabled={off}
            onClick={() => attempt(api.rotate(device.id), "The screen was not turned")}
          />
          <ControlButton
            icon="camera"
            text="Screenshot"
            disabled={off}
            onClick={() => attempt(api.screenshot(device.id), "No screenshot was taken")}
          />
          <ControlButton
            icon={device.recording ? "stop" : "record"}
            text={device.recording ? "Stop" : "Record"}
            on={device.recording}
            disabled={off}
            onClick={() => attempt(api.record(device.id, !device.recording), "The recording did not start")}
          />
          <div class="location-place" ref={inside}>
            <ControlButton
              icon="pin"
              text="Location"
              on={placing || device.location !== null}
              disabled={off}
              expanded={placing}
              onClick={() => setPlacing(!placing)}
            />
            {placing && <LocationBox device={device} onClose={() => setPlacing(false)} />}
          </div>
        </div>
      </div>
    </div>
  );
}

function ControlButton(props: {
  icon: IconName;
  text: string;
  on?: boolean;
  disabled?: boolean;
  expanded?: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      class={`control ${props.on ? "on" : ""}`}
      disabled={props.disabled}
      aria-expanded={props.expanded}
      onClick={props.onClick}
    >
      <Icon name={props.icon} size={20} />
      <span>{props.text}</span>
    </button>
  );
}

// ---- right: memory, CPU, logs and crashes of the app ----

function AppSide({ device }: { device: Device }) {
  const [view, setView] = useState<"logs" | "crashes">("logs");
  const crashes = (state.value?.notifications ?? []).filter((n) => n.kind === "crash" && n.device === device.id);
  const app = device.app;
  return (
    <div class="app-side">
      <div class="app-head">
        <div>
          <h1>{app?.name ?? "No app open"}</h1>
          <span>
            {app?.pinned
              ? app.running
                ? "Pinned. Stays on this app"
                : "Pinned. The app is not running"
              : `Follows the app that is open on the ${device.kind}`}
          </span>
        </div>
        <PinButton device={device} />
      </div>
      <div class="charts">
        <Chart label="Memory" unit="MB" values={memory.value} />
        <Chart label="CPU" unit="%" values={cpu.value} top={100} />
      </div>
      <div class="app-box">
        <div class="app-tabs" role="tablist">
          <button type="button" role="tab" aria-selected={view === "logs"} onClick={() => setView("logs")}>
            Logs
          </button>
          <button type="button" role="tab" aria-selected={view === "crashes"} onClick={() => setView("crashes")}>
            Crashes
            {crashes.length > 0 && <span class="badge">{crashes.length}</span>}
          </button>
        </div>
        {view === "logs" && <Logs device={device} />}
        {view === "crashes" && (
          <div class="crashes">
            {crashes.length === 0 && <p class="empty">No crashes since DroidDock was opened.</p>}
            {crashes.map((crash) => (
              <article key={crash.id}>
                <div class="crash-head">
                  <div>
                    <strong>{crash.title}</strong>
                    <span>{seconds(crash.at)}</span>
                  </div>
                  <CopyError details={crash.details ?? ""} />
                </div>
                <pre>{crash.details}</pre>
              </article>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
