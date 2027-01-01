// Small building blocks that every screen uses.
import type { ComponentChildren, JSX } from "preact";
import { useEffect, useRef } from "preact/hooks";
import type { Device } from "./api";
import { statusText } from "./format";
import { Icon, type IconName } from "./icons";

type ButtonProps = JSX.IntrinsicElements["button"] & {
  kind?: "primary" | "danger" | "plain";
  icon?: IconName;
  iconSize?: number;
};

export function Button({ kind, icon, iconSize = 18, children, ...rest }: ButtonProps) {
  return (
    <button type="button" class={`button ${kind ?? ""}`} {...rest}>
      {icon && <Icon name={icon} size={iconSize} />}
      {children}
    </button>
  );
}

export function IconButton({
  icon,
  label,
  ...rest
}: { icon: IconName; label: string } & JSX.IntrinsicElements["button"]) {
  return (
    <button type="button" class="icon-button" aria-label={label} title={label} {...rest}>
      <Icon name={icon} />
    </button>
  );
}

export function DeviceStatus({ device }: { device: Device }) {
  return (
    <span class={`status ${device.ready ? "on" : ""}`}>
      <span class="dot" aria-hidden="true" />
      {statusText(device.status)}
    </span>
  );
}

const FOCUSABLE = "button:not(:disabled), input:not(:disabled), select:not(:disabled), a[href], [tabindex='0']";

/** A window on top of the page. Escape closes it and Tab stays inside. */
export function DialogBox(props: { title: string; width: number; onClose?: () => void; children: ComponentChildren }) {
  const box = useRef<HTMLElement>(null);
  const close = useRef(props.onClose);
  close.current = props.onClose;
  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    const first = box.current?.querySelector<HTMLElement>("[data-first]") ?? box.current;
    first?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        close.current?.();
      } else if (event.key === "Tab" && box.current) {
        const all = [...box.current.querySelectorAll<HTMLElement>(FOCUSABLE)];
        const [start, end] = [all[0], all[all.length - 1]];
        const at = document.activeElement;
        if (event.shiftKey ? at === start || at === box.current : at === end) {
          event.preventDefault();
          (event.shiftKey ? end : start)?.focus();
        }
      }
    };
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
      before?.focus?.();
    };
  }, []);
  return (
    <div class="backdrop">
      <section
        ref={box}
        class="dialog"
        role="dialog"
        aria-modal="true"
        aria-label={props.title}
        tabIndex={-1}
        style={{ maxWidth: `${props.width}px` }}
      >
        <div class="dialog-head">
          <h2>{props.title}</h2>
          {props.onClose && <IconButton icon="close" label="Close" onClick={props.onClose} />}
        </div>
        {props.children}
      </section>
    </div>
  );
}

export function Field(props: { id: string; label: string; hint?: string; children: ComponentChildren }) {
  return (
    <div class="field">
      <label for={props.id}>{props.label}</label>
      {props.children}
      {props.hint && <span class="hint">{props.hint}</span>}
    </div>
  );
}

export function Choice<T extends string>(props: {
  label: string;
  value: T;
  options: { value: T; label: string }[];
  onChange: (value: T) => void;
}) {
  return (
    <div class="choice" role="radiogroup" aria-label={props.label}>
      <strong>{props.label}</strong>
      <div>
        {props.options.map((option) => (
          <label key={option.value} class={option.value === props.value ? "chosen" : ""}>
            <input
              type="radio"
              name={props.label}
              checked={option.value === props.value}
              onChange={() => props.onChange(option.value)}
            />
            {option.label}
          </label>
        ))}
      </div>
    </div>
  );
}

/** Closes a menu when the user clicks elsewhere or presses Escape. */
export function useDismiss(open: boolean, onClose: () => void) {
  const inside = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const onDown = (event: PointerEvent) => {
      if (!inside.current?.contains(event.target as Node)) onClose();
    };
    const onKey = (event: KeyboardEvent) => event.key === "Escape" && onClose();
    document.addEventListener("pointerdown", onDown, true);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("pointerdown", onDown, true);
      document.removeEventListener("keydown", onKey);
    };
  });
  return inside;
}
