// Asking for a download, and showing how far it is.
import { useState } from "preact/hooks";
import { api } from "../api";
import { size } from "../format";
import { download } from "../store";
import { Button } from "../ui";

export function Terms({ terms }: { terms: string }) {
  if (!terms) return null;
  return (
    <details class="help">
      <summary>Google’s licence terms, which you accept with the download</summary>
      <pre class="terms">{terms}</pre>
    </details>
  );
}

export function DownloadBar() {
  const [stopping, setStopping] = useState(false);
  const now = download.value;
  const share = now && now.total > 0 ? now.done / now.total : 0;
  const text = !now
    ? "Starting the download"
    : now.unpacking
      ? `Unpacking ${now.title}`
      : `${now.title}: ${size(now.done)} of ${size(now.total)}`;
  return (
    <div class="download">
      <div class="download-text">
        <span role="status">{text}</span>
        <Button
          disabled={stopping || now?.unpacking}
          onClick={() => {
            setStopping(true);
            api.stopDownload().catch(() => {});
          }}
        >
          Stop
        </Button>
      </div>
      <progress max={1} value={share} aria-label="Download" />
      <span class="hint">If it stops, it continues from the same place next time.</span>
    </div>
  );
}
