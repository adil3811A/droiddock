// A newer DroidDock: what is new, and a question before anything changes.
import { useState } from "preact/hooks";
import { api } from "../api";
import { errorText, size } from "../format";
import { attempt, dialog, download, newVersion } from "../store";
import { Button, DialogBox } from "../ui";
import { DownloadBar } from "./download";

const close = () => {
  dialog.value = null;
};

export function UpdateDialog() {
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState("");
  const [problem, setProblem] = useState("");
  const found = newVersion.value;
  if (!found) return null;

  const run = async () => {
    setBusy(true);
    setProblem("");
    download.value = null;
    try {
      const next = await api.update(found);
      setDone(
        next === "reopen"
          ? "The new version is in place. Close DroidDock and open it again to use it."
          : "The installer is open. Close DroidDock and follow its steps.",
      );
    } catch (error) {
      setProblem(errorText(error));
    }
    setBusy(false);
  };

  return (
    <DialogBox title={`DroidDock ${found.version} is ready`} width={560} onClose={busy ? undefined : close}>
      {done ? (
        <p class="dialog-text">{done}</p>
      ) : (
        <>
          {found.notes && <pre class="terms">{found.notes}</pre>}
          {!found.url && (
            <p class="dialog-text">You installed DroidDock as a system package, so get the new one from its page.</p>
          )}
          {busy && <DownloadBar />}
          {problem && (
            <p class="red" role="alert">
              {problem}
            </p>
          )}
        </>
      )}
      {!busy && (
        <div class="dialog-acts">
          <Button onClick={close}>{done ? "Close" : "Not now"}</Button>
          {!done && (
            <Button
              kind="primary"
              data-first
              onClick={found.url ? run : () => attempt(api.openPage(found.page)).then(close)}
            >
              {found.url ? `Download and install (${size(found.size)})` : "Open the page"}
            </Button>
          )}
        </div>
      )}
    </DialogBox>
  );
}
