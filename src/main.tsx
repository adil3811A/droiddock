import { effect } from "@preact/signals";
import { render } from "preact";
import { App } from "./app";
import { errorText } from "./format";
import { start, state } from "./store";
import "./styles.css";

// The chosen mode. "system" leaves it to the computer, in styles.css.
effect(() => {
  const theme = state.value?.settings.theme ?? "system";
  document.documentElement.dataset.theme = theme;
});

// Until there is something to show, the page says that DroidDock is starting,
// or why it cannot. See public/start.js.
start().then(
  () => {
    document.getElementById("starting")?.remove();
    render(<App />, document.getElementById("app") as HTMLElement);
  },
  (error) => window.cannotStart(errorText(error)),
);
