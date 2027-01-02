// The Android tools on this computer: what is here, and what is not. It opens
// by itself as long as the tools that DroidDock cannot do without are missing.
import { useEffect, useState } from "preact/hooks";
import { api, type Offer, type Tools } from "../api";
import { errorText, size } from "../format";
import { dialog, download, state } from "../store";
import { Button, DialogBox } from "../ui";
import { DownloadBar, Terms } from "./download";
import { ToolsFolder } from "./folder";
import { Parts } from "./parts";

const close = () => {
  dialog.value = null;
};

export function ToolsDialog() {
  const [tools, setTools] = useState<Tools | null>(null);
  const [offer, setOffer] = useState<Offer | null>(null);
  const [problem, setProblem] = useState("");
  const [busy, setBusy] = useState(false);

  const ask = () => {
    setProblem("");
    // What is here shows at once. The sizes of the rest come from Google.
    const offered = api.offer(false, null);
    api.tools(false).then(setTools, () => {});
    offered.then(setOffer, (error) => setProblem(errorText(error)));
    api.tools(true).then(setTools, () => {});
  };
  useEffect(ask, []);
  useEffect(() => {
    api.toolsSeen().catch(() => {});
  }, []);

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

  // Ready for phones. What an emulator needs besides comes with the first one.
  const ready = offer?.packages.length === 0;
  const missing = tools?.parts.some((p) => !p.installed) ?? false;
  const folder = tools?.folder ?? state.value?.toolsFolder;
  const found = tools?.found ?? false;
  return (
    <DialogBox
      title={ready || found ? "Android tools" : "Set up the Android tools"}
      width={560}
      onClose={busy ? undefined : close}
    >
      <p class="dialog-text">
        {!tools
          ? "Looking for Google’s Android tools on this computer."
          : found
            ? `Found in ${folder}. DroidDock uses what is there as it is: it does not download it again or change it.`
            : ready
              ? "DroidDock talks to phones with the Android tools that are running already."
              : "DroidDock talks to phones and emulators with Google’s Android tools. They are not on this computer yet."}
      </p>
      {tools && <Parts parts={tools.parts} />}
      {!ready && (
        <p class="box">
          {offer
            ? `${offer.parts.map((p) => p.name).join(" and ") || "This"}: a ${size(offer.size)} download from Google. It goes into ${folder}.`
            : problem
              ? "The download is not ready."
              : "Asking Google how big the download is."}
        </p>
      )}
      {offer && <Terms terms={offer.terms} />}
      {busy && <DownloadBar />}
      {problem && (
        <p class="red" role="alert">
          {problem}
        </p>
      )}
      {!busy && !ready && (
        <details>
          <summary>{found ? "They are in another folder" : "I have them already"}</summary>
          <ToolsFolder now="" onDone={close} />
        </details>
      )}
      {(missing || !ready) && (
        <p class="hint">
          {ready
            ? "Phones work now. What is missing is for emulators. DroidDock downloads it when you create one, after your yes."
            : "The emulator is a separate, larger download. DroidDock asks when you create your first one."}
        </p>
      )}
      {!busy && (
        <div class="dialog-acts">
          {ready ? (
            <>
              {missing && (
                <Button
                  onClick={() => {
                    dialog.value = { name: "create" };
                  }}
                >
                  Create an emulator
                </Button>
              )}
              <Button kind="primary" onClick={close} data-first>
                {missing ? "OK" : "Done"}
              </Button>
            </>
          ) : (
            <>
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
            </>
          )}
        </div>
      )}
    </DialogBox>
  );
}
