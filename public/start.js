// Runs before everything else. If the page cannot start, this puts the reason
// in the window, which would be empty otherwise.
window.addEventListener(
  "error",
  (event) => window.cannotStart(event.message || `a part of the page is missing (${event.target.src || event.target.href})`),
  true,
);
window.addEventListener("unhandledrejection", (event) => window.cannotStart(event.reason));

/** Does nothing once DroidDock is on screen. True if it could be shown. */
window.cannotStart = (reason) => {
  const place = document.getElementById("starting");
  if (!place) return;
  place.textContent = `DroidDock could not start: ${String(reason)}`;
  const advice = document.createElement("p");
  advice.textContent = "Close it and open it again. If this stays, install DroidDock again.";
  place.append(advice);
};
