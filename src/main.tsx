import { effect } from "@preact/signals";
import { render } from "preact";
import { App } from "./app";
import { start, state } from "./store";
import "./styles.css";

// The chosen mode. "system" leaves it to the computer, in styles.css.
effect(() => {
  const theme = state.value?.settings.theme ?? "system";
  document.documentElement.dataset.theme = theme;
});

render(<App />, document.getElementById("app") as HTMLElement);
start().catch((error) => {
  document.body.textContent = `DroidDock could not start: ${error}`;
});
