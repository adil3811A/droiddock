import { useState } from "preact/hooks";
import { api } from "./api";
import { Icon } from "./icons";
import { attempt, closeToast, type Toast, toasts } from "./store";

export function Toasts() {
  return (
    <div class="toasts" role="status" aria-live="polite">
      {toasts.value.map((toast) => (
        <ToastBox key={toast.id} toast={toast} />
      ))}
    </div>
  );
}

function ToastBox({ toast }: { toast: Toast }) {
  const [copied, setCopied] = useState(false);
  const isCrash = toast.details !== undefined;
  const onClick = async () => {
    if (!isCrash) return closeToast(toast.id);
    await attempt(api.copy(toast.details ?? ""));
    setCopied(true);
    setTimeout(() => closeToast(toast.id), 2500);
  };
  return (
    <button type="button" class="toast" onClick={onClick}>
      <span class={isCrash ? "toast-crash" : ""}>
        <Icon name={isCrash ? "warn" : "bell"} size={22} />
      </span>
      <span class="toast-text">
        <strong>{toast.title}</strong>
        <span>{toast.text}</span>
        {isCrash && <span class="toast-act">{copied ? "Error copied" : "Click to copy the error"}</span>}
      </span>
    </button>
  );
}
