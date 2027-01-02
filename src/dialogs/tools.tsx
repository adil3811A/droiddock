// The first start, on a computer without the Android tools.
import { useEffect, useState } from "preact/hooks";
import { api, type Offer } from "../api";
import { errorText, size } from "../format";
import { dialog, download, state } from "../store";
import { Button, DialogBox } from "../ui";
import { DownloadBar, Terms } from "./download";
import { ToolsFolder } from "./folder";

const close = () => {
  dialog.value = null;
};

export function ToolsDialog() {
  const [offer, setOffer] = useState<Offer | null>(null);
  const [problem, setProblem] = useState("");
  const [busy, setBusy] = useState(false);

  const ask = () => {
    setProblem("");
    api.offer(false, null).then(
      (found) => (found.packages.length === 0 ? close() : setOffer(found)),
      (error) => setProblem(errorText(error)),
    );
  };
  useEffect(ask, []);

  const run = async () => {
    if (!offer) return;
    setBusy(true);
    setProblem("");
    download.value = null;
    try {
      await api.install(offer.packages);
      close();
    } catch (error) {
      setProblem(errorText(error));
    }
    setBusy(false);
  };

  return (
    <DialogBox title="Set up the Android tools" width={560} onClose={busy ? undefined : close}>
      <p class="dialog-text">
        DroidDock talks to phones and emulators with Google’s Android tools. They are not on this computer yet.
      </p>
      <p class="box">
        {offer
          ? `This is a ${size(offer.size)} download from Google. It goes into ${state.value?.toolsFolder}.`
          : problem
            ? "The download is not ready."
            : "Asking Google how big the download is."}
      </p>
      {offer && <Terms terms={offer.terms} />}
      {busy && <DownloadBar />}
      {problem && (
        <p class="red" role="alert">
          {problem}
        </p>
      )}
      {!busy && (
        <details>
          <summary>I have them already</summary>
          <ToolsFolder now="" onDone={close} />
        </details>
      )}
      <p class="hint">The emulator is a separate, larger download. DroidDock asks when you create your first one.</p>
      {!busy && (
        <div class="dialog-acts">
          <Button onClick={close}>Not now</Button>
          {offer ? (
            <Button kind="primary" onClick={run} data-first>
              Accept and download
            </Button>
          ) : (
            <Button kind="primary" disabled={!problem} onClick={ask}>
              Try again
            </Button>
          )}
        </div>
      )}
    </DialogBox>
  );
}
