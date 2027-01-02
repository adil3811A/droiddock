import { useEffect, useState } from "preact/hooks";
import { api, type Notification } from "./api";
import { clock } from "./format";
import { Icon, type IconName } from "./icons";
import { attempt, devices, showNotifications, state } from "./store";
import { Button, IconButton } from "./ui";

const ICONS: Record<Notification["kind"], IconName> = {
  crash: "warn",
  problem: "warn",
  screenshot: "camera",
  recording: "record",
  phone: "phone",
  emulator: "screen",
};

const close = () => {
  showNotifications.value = false;
};

export function NotificationPanel() {
  const list = state.value?.notifications ?? [];
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => event.key === "Escape" && close();
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, []);
  return (
    <section class="notifications" aria-label="Notifications">
      <div class="panel-head">
        <h2>Notifications</h2>
        <IconButton icon="close" label="Close" onClick={close} />
      </div>
      {list.length === 0 && (
        <p class="empty">Nothing yet. Crashes, screenshots and connections of this session show up here.</p>
      )}
      <ul>
        {list.map((n) => (
          <Row key={n.id} notification={n} />
        ))}
      </ul>
    </section>
  );
}

function Row({ notification: n }: { notification: Notification }) {
  const device = devices.value.find((d) => d.id === n.device);
  const where = n.kind === "crash" && device ? `${device.name}. ` : "";
  return (
    <li>
      <span class={n.kind === "crash" ? "red" : ""}>
        <Icon name={ICONS[n.kind]} size={20} />
      </span>
      <div>
        <div class="notification-head">
          <strong>{n.title}</strong>
          <time>{clock(n.at)}</time>
        </div>
        <span class="small">
          {where}
          {n.text}
        </span>
        {n.details && <CopyError details={n.details} />}
      </div>
    </li>
  );
}

export function CopyError({ details }: { details: string }) {
  const [copied, setCopied] = useState(false);
  const onClick = async () => {
    await attempt(api.copy(details));
    setCopied(true);
    setTimeout(() => setCopied(false), 2500);
  };
  return (
    <Button icon={copied ? "check" : "copy"} iconSize={16} onClick={onClick}>
      {copied ? "Error copied" : "Copy error"}
    </Button>
  );
}
