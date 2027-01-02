// The start screen: emulators on the left, phones on the right.
import type { ComponentChildren } from "preact";
import { useEffect, useState } from "preact/hooks";
import { api, type Device, type Tools } from "../api";
import { description, size } from "../format";
import { attempt, type Dialog, devices, dialog, newVersion, showTab, state } from "../store";
import { Button, DeviceStatus, IconButton, useDismiss } from "../ui";

const open = (next: Dialog) => {
  dialog.value = next;
};

/** Once: which Android tools were here already, and which are not. */
function FoundTools() {
  const [tools, setTools] = useState<Tools | null>(null);
  useEffect(() => {
    api.tools(false).then(setTools, () => {});
  }, []);
  if (!tools?.found) return null;
  const names = (installed: boolean) =>
    tools.parts
      .filter((p) => p.installed === installed)
      .map((p) => p.name)
      .join(", ");
  return (
    <div class="notice">
      <span>
        {`Android tools found in ${tools.folder}.`}
        <br />
        <strong>Already here:</strong> {names(true)}.
        {names(false) && (
          <>
            <br />
            <strong>Needs installing for emulators:</strong> {names(false)}.
          </>
        )}
      </span>
      <div class="setting-acts">
        <Button onClick={() => attempt(api.toolsSeen())}>OK</Button>
        <Button kind="primary" onClick={() => open({ name: "tools" })}>
          See the list
        </Button>
      </div>
    </div>
  );
}

export function StartScreen() {
  const all = devices.value;
  const connected = all.filter((d) => d.ready).length;
  const problem = state.value?.problem;
  const needsTools = !state.value?.hasTools;
  return (
    <main class="start">
      <div class="start-head">
        <h1>Devices</h1>
        <span>{connected === 0 ? "None connected" : `${connected} connected`}</span>
      </div>
      {needsTools && (
        <p class="notice" role="alert">
          <span>DroidDock needs Google’s Android tools to talk to devices. They are not on this computer yet.</span>
          <Button kind="primary" onClick={() => open({ name: "tools" })}>
            Set up
          </Button>
        </p>
      )}
      {!needsTools && !state.value?.settings.toolsSeen && <FoundTools />}
      {newVersion.value && (
        <p class="notice">
          <span>{`DroidDock ${newVersion.value.version} is ready. It is installed only if you agree.`}</span>
          <Button onClick={() => open({ name: "update" })}>See what is new</Button>
        </p>
      )}
      {!needsTools && problem && (
        <p class="notice" role="alert">
          <span>{problem}</span>
        </p>
      )}
      <div class="panels">
        <Panel
          title="Emulators"
          action={
            <Button icon="plus" onClick={() => open({ name: "create" })}>
              Create emulator
            </Button>
          }
          devices={all.filter((d) => d.kind === "emulator")}
          empty="No emulators yet. Create one to run any Android version on this computer."
          foot="Closing DroidDock also shuts down a running emulator."
        />
        <Panel
          title="Phones"
          action={
            <Button kind="primary" icon="qr" onClick={() => open({ name: "pair" })}>
              Pair a phone
            </Button>
          }
          devices={all.filter((d) => d.kind === "phone")}
          empty="No phones yet. Pair one over Wi-Fi with a QR code, or plug one in."
          foot="Or plug a phone in by USB and it shows up here. Phones need Android 11 or newer."
        />
      </div>
    </main>
  );
}

function Panel(props: { title: string; action: ComponentChildren; devices: Device[]; empty: string; foot: string }) {
  return (
    <section class="panel" aria-label={props.title}>
      <div class="panel-head">
        <h2>{props.title}</h2>
        {props.action}
      </div>
      {props.devices.length === 0 && <p class="empty">{props.empty}</p>}
      <ul>
        {props.devices.map((device) => (
          <Row key={device.id} device={device} />
        ))}
      </ul>
      <p class="foot">{props.foot}</p>
    </section>
  );
}

function Row({ device }: { device: Device }) {
  return (
    <li class="device">
      <div class="device-text">
        <strong>{device.name}</strong>
        <span>{description(device)}</span>
        <DeviceStatus device={device} />
      </div>
      <div class="device-acts">
        <MainButton device={device} />
        {device.status !== "needsPermission" && device.status !== "blocked" && <More device={device} />}
      </div>
    </li>
  );
}

function MainButton({ device }: { device: Device }) {
  if (device.ready) return <Button onClick={() => showTab(device.id)}>Open</Button>;
  if (device.status === "blocked") return <Button onClick={() => open({ name: "usb" })}>Fix</Button>;
  if (device.kind === "emulator") {
    const busy = device.status !== "off";
    return (
      <Button disabled={busy} onClick={() => attempt(api.startEmulator(device.id), `${device.name} did not start`)}>
        Start
      </Button>
    );
  }
  if (device.status === "notConnected" || device.status === "connecting") {
    return (
      <Button
        disabled={device.status === "connecting"}
        onClick={() => attempt(api.connectPhone(device.id), `${device.name} is not connected`)}
      >
        Connect
      </Button>
    );
  }
  return null;
}

function More({ device }: { device: Device }) {
  const [shown, setShown] = useState(false);
  const close = () => setShown(false);
  const inside = useDismiss(shown, close);
  const then = (act: () => unknown) => () => {
    close();
    act();
  };
  return (
    <div class="more" ref={inside}>
      <IconButton
        icon="more"
        label={`More for ${device.name}`}
        aria-expanded={shown}
        onClick={() => setShown(!shown)}
      />
      {shown && device.kind === "phone" && (
        <div class="menu">
          <button type="button" onClick={then(() => open({ name: "rename", device: device.id }))}>
            Rename…
          </button>
          <hr />
          <button type="button" class="red" onClick={then(() => open({ name: "remove", device: device.id }))}>
            Remove from the list…
          </button>
        </div>
      )}
      {shown && device.kind === "emulator" && (
        <div class="menu">
          {device.status !== "off" && (
            <button type="button" onClick={then(() => attempt(api.stopEmulator(device.id)))}>
              Stop
            </button>
          )}
          <label>
            Quick start
            <input
              type="checkbox"
              checked={device.quickStart}
              onChange={(e) => attempt(api.setQuickStart(device.id, e.currentTarget.checked))}
            />
          </label>
          <button
            type="button"
            disabled={device.savedState === 0}
            onClick={then(() => attempt(api.clearSavedState(device.id)))}
          >
            {device.savedState === 0 ? "No saved state" : `Clear saved state (${size(device.savedState)})`}
          </button>
          <hr />
          <button type="button" class="red" onClick={then(() => open({ name: "wipe", device: device.id }))}>
            Wipe all data…
          </button>
          <button type="button" class="red" onClick={then(() => open({ name: "delete", device: device.id }))}>
            Delete emulator…
          </button>
        </div>
      )}
    </div>
  );
}
