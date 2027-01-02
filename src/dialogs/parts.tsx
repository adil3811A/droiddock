// The Android tools: what is on this computer already, and what is not.
import type { Part } from "../api";
import { size } from "../format";

export function Parts({ parts }: { parts: Part[] }) {
  if (parts.length === 0) return null;
  return (
    <ul class="parts" aria-label="Android tools">
      {parts.map((part) => (
        <li key={part.id || part.name}>
          <span>
            {part.name}
            {part.version && <span class="muted">{` ${part.version}`}</span>}
          </span>
          <span class={part.installed ? "status on" : "status"}>
            <span class="dot" aria-hidden="true" />
            {part.installed
              ? "Already here"
              : part.size === null
                ? "Needs installing"
                : `Needs installing, ${part.id ? "" : "about "}${size(part.size)}`}
          </span>
        </li>
      ))}
    </ul>
  );
}
