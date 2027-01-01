// Linux often keeps a phone from being used by USB until a rule allows it.
import { useEffect, useState } from "preact/hooks";
import { api } from "../api";
import { errorText } from "../format";
import { attempt, dialog } from "../store";
import { Button, DialogBox } from "../ui";

const close = () => {
  dialog.value = null;
};

export function UsbDialog() {
  const [command, setCommand] = useState("");
  const [copied, setCopied] = useState(false);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  useEffect(() => {
    api.usbCommand().then(setCommand, () => {});
  }, []);

  const allow = async () => {
    setBusy(true);
    setProblem("");
    try {
      await api.allowUsb();
      close();
    } catch (error) {
      setProblem(errorText(error));
    }
    setBusy(false);
  };

  return (
    <DialogBox title="Allow phones by USB" width={560} onClose={busy ? undefined : close}>
      <p class="dialog-text">
        Linux does not let your account use this phone by USB yet. DroidDock can add a rule that allows it, for every
        Android phone. Your system asks for your password, and DroidDock does not see it.
      </p>
      <p class="hint">Or run this in a terminal yourself, then plug the phone in again:</p>
      <pre class="terms">{command}</pre>
      {problem && (
        <p class="red" role="alert">
          {problem}
        </p>
      )}
      <div class="dialog-acts">
        <Button onClick={() => attempt(api.copy(command)).then(() => setCopied(true))}>
          {copied ? "Copied" : "Copy the command"}
        </Button>
        <Button kind="primary" disabled={busy} onClick={allow} data-first>
          Add the rule
        </Button>
      </div>
    </DialogBox>
  );
}
