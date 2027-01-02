import { useState } from "preact/hooks";
import { api } from "../api";
import { attempt, devices, dialog } from "../store";
import { Button, DialogBox, Field } from "../ui";

const close = () => {
  dialog.value = null;
};

const TEXTS = {
  delete: {
    title: (name: string) => `Delete ${name}?`,
    text: "The emulator and everything on it will be removed from this computer. This cannot be undone.",
    keep: "Keep it",
    act: "Delete emulator",
    run: (id: string) => api.deleteEmulator(id),
  },
  wipe: {
    title: (name: string) => `Wipe ${name}?`,
    text: "All apps, files and settings on the emulator will be removed, as if it were new. This cannot be undone.",
    keep: "Keep the data",
    act: "Wipe all data",
    run: (id: string) => api.wipeEmulator(id),
  },
  remove: {
    title: (name: string) => `Remove ${name}?`,
    text: "The phone leaves this list. Nothing changes on the phone, and you can connect it again at any time.",
    keep: "Keep it",
    act: "Remove phone",
    run: (id: string) => api.removePhone(id),
  },
};

export function ConfirmDialog({ what, id }: { what: keyof typeof TEXTS; id: string }) {
  const [busy, setBusy] = useState(false);
  const device = devices.value.find((d) => d.id === id);
  if (!device) return null;
  const texts = TEXTS[what];
  const mustStop = device.kind === "emulator" && device.status !== "off";
  const run = async () => {
    setBusy(true);
    await attempt(texts.run(id), `${device.name} could not be changed`);
    close();
  };
  return (
    <DialogBox title={texts.title(device.name)} width={440} onClose={close}>
      <p class="dialog-text">
        {texts.text}
        {mustStop && " It is shut down first."}
      </p>
      <div class="dialog-acts">
        <Button onClick={close} data-first>
          {texts.keep}
        </Button>
        <Button kind="danger" disabled={busy} onClick={run}>
          {texts.act}
        </Button>
      </div>
    </DialogBox>
  );
}

export function RenameDialog({ id }: { id: string }) {
  const device = devices.value.find((d) => d.id === id);
  const [name, setName] = useState(device?.name ?? "");
  const save = async (event: Event) => {
    event.preventDefault();
    await attempt(api.renamePhone(id, name), "The name was not changed");
    close();
  };
  return (
    <DialogBox title="Rename phone" width={440} onClose={close}>
      <form onSubmit={save} class="dialog-form">
        <Field id="phone-name" label="Name">
          <input
            id="phone-name"
            type="text"
            data-first
            maxLength={60}
            value={name}
            onInput={(e) => setName(e.currentTarget.value)}
          />
        </Field>
        <div class="dialog-acts">
          <Button onClick={close}>Cancel</Button>
          <Button kind="primary" type="submit" disabled={!name.trim()}>
            Save
          </Button>
        </div>
      </form>
    </DialogBox>
  );
}
