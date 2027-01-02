import { useEffect } from "preact/hooks";
import { api } from "../api";
import { attempt, devices, dialog, pairing, showTab } from "../store";
import { Button, DialogBox } from "../ui";

const close = () => {
  dialog.value = null;
};

export function PairDialog() {
  useEffect(() => {
    attempt(api.startPairing());
    return () => {
      api.stopPairing().catch(() => {});
      pairing.value = null;
    };
  }, []);

  const now = pairing.value;
  const paired = now?.step === "done" ? now.device : null;
  const isReady = devices.value.some((d) => d.id === paired && d.ready);
  useEffect(() => {
    if (paired && isReady) {
      close();
      showTab(paired);
    }
  }, [paired, isReady]);

  return (
    <DialogBox title="Pair a phone" width={640} onClose={close}>
      <div class="pair">
        {now?.step === "waiting" ? (
          <img
            class="qr"
            alt="Pairing QR code"
            width={236}
            height={236}
            src={`data:image/svg+xml;utf8,${encodeURIComponent(now.svg)}`}
          />
        ) : (
          <div class="qr used" aria-hidden="true" />
        )}
        <ol>
          <li>Put the phone on the same Wi-Fi as this computer.</li>
          <li>
            On the phone, open <strong>Developer options</strong>, then <strong>Wireless debugging</strong>.
          </li>
          <li>
            Tap <strong>Pair device with QR code</strong> and scan this code.
          </li>
        </ol>
      </div>
      <details class="help">
        <summary>I can’t find Developer options</summary>
        <p>
          Open the phone’s Settings, then <strong>About phone</strong>, and tap <strong>Build number</strong> seven
          times. Developer options then appears in Settings, often under System.
        </p>
      </details>
      <div class="pair-foot">
        <span role="status" class={now?.step === "failed" ? "red" : ""}>
          {now?.step === "failed" && now.reason}
          {(!now || now.step === "waiting") && "Waiting for a phone to scan. Each code works once."}
          {(now?.step === "connecting" || now?.step === "done") && "Found it. Connecting to the phone."}
        </span>
        <Button disabled={now?.step === "connecting"} onClick={() => attempt(api.startPairing())} data-first>
          New code
        </Button>
      </div>
    </DialogBox>
  );
}
