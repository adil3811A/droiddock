import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "preact/hooks";
import { api, type Device, type LogLine } from "../api";
import { Icon } from "../icons";
import { attempt, logs } from "../store";
import { Button } from "../ui";

const LEVEL: Record<LogLine["level"], string> = {
  verbose: "Verbose",
  debug: "Debug",
  info: "Info",
  warn: "Warn",
  error: "Error",
};

/** Rows drawn at once. More appear when the user scrolls up. */
const ROWS = 400;

export function filterLogs(lines: LogLine[], search: string, errorsOnly: boolean): LogLine[] {
  const wanted = search.trim().toLowerCase();
  if (!wanted && !errorsOnly) return lines;
  return lines.filter(
    (l) =>
      (!errorsOnly || l.level === "error") &&
      (!wanted || l.text.toLowerCase().includes(wanted) || l.tag.toLowerCase().includes(wanted)),
  );
}

/** The lines as plain text, one to a row. */
export const logText = (lines: LogLine[]) =>
  lines.map((l) => `${l.time} ${LEVEL[l.level]} ${l.tag}: ${l.text}`).join("\n");

export function Logs({ device }: { device: Device }) {
  const [search, setSearch] = useState("");
  const [errorsOnly, setErrorsOnly] = useState(false);
  const [everything, setEverything] = useState(false);
  const [rows, setRows] = useState(ROWS);
  const [atEnd, setAtEnd] = useState(true);
  const list = useRef<HTMLDivElement>(null);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    api.showAllLogs(device.id, everything).catch(() => {});
  }, [device.id, everything]);

  const all = logs.value;
  const found = useMemo(() => filterLogs(all, search, errorsOnly), [all, search, errorsOnly]);
  const shown = found.slice(-rows);

  // Stay at the newest line, unless the user scrolled up to read.
  useLayoutEffect(() => {
    if (atEnd && list.current) list.current.scrollTop = list.current.scrollHeight;
  }, [shown, atEnd]);

  const copyAll = async () => {
    await attempt(
      api.copy(logText(found)).then(() => {
        setCopied(true);
        setTimeout(() => setCopied(false), 2000);
      }),
    );
  };

  const onScroll = () => {
    const box = list.current;
    if (!box) return;
    setAtEnd(box.scrollHeight - box.scrollTop - box.clientHeight < 24);
    if (box.scrollTop < 40 && rows < found.length) {
      const before = box.scrollHeight;
      setRows(rows + ROWS);
      requestAnimationFrame(() => {
        box.scrollTop += box.scrollHeight - before;
      });
    }
  };

  return (
    <>
      <div class="log-tools">
        <label class="search">
          <Icon name="search" size={16} />
          <input
            type="text"
            aria-label="Search logs"
            placeholder="Search logs"
            value={search}
            onInput={(e) => setSearch(e.currentTarget.value)}
          />
        </label>
        <label class="errors-only">
          <input type="checkbox" checked={errorsOnly} onChange={(e) => setErrorsOnly(e.currentTarget.checked)} />
          Errors only
        </label>
        <select
          aria-label="Whose logs to show"
          value={everything ? "phone" : "app"}
          onChange={(e) => setEverything(e.currentTarget.value === "phone")}
        >
          <option value="app">This app</option>
          <option value="phone">{device.kind === "phone" ? "Whole phone" : "Whole emulator"}</option>
        </select>
        <Button disabled={found.length === 0} onClick={copyAll}>
          {copied ? "Copied" : "Copy all logs"}
        </Button>
      </div>
      <div class="log-list" ref={list} onScroll={onScroll} tabIndex={0} role="log" aria-label="Logs">
        {shown.map((l) => (
          <div key={l.id} class={`log ${l.level}`}>
            <span>{l.time}</span>
            <span>{LEVEL[l.level]}</span>
            <span title={l.tag}>{l.text}</span>
          </div>
        ))}
        {found.length === 0 && (
          <p class="empty">
            {all.length > 0
              ? "No line matches."
              : everything || device.app?.running
                ? "Nothing logged yet."
                : "Open an app on the device to see its logs."}
          </p>
        )}
      </div>
      {!atEnd && (
        <div class="log-end">
          <Button
            onClick={() => {
              setAtEnd(true);
              setRows(ROWS);
            }}
          >
            Go to the newest
          </Button>
        </div>
      )}
    </>
  );
}

export const pinText = (device: Device) => (device.app?.pinned ? "Unpin this app" : "Pin this app");

export function PinButton({ device }: { device: Device }) {
  const pinned = device.app?.pinned ?? false;
  return (
    <Button
      icon="tack"
      iconSize={16}
      aria-pressed={pinned}
      disabled={!device.app}
      onClick={() => attempt(api.pinApp(device.id, !pinned))}
    >
      {pinText(device)}
    </Button>
  );
}
