import { useState } from "preact/hooks";
import { api, type Device } from "../api";
import { attempt, state } from "../store";
import { Button, Field, IconButton } from "../ui";

/** Offered until the user has places of their own. */
const CITIES = [
  { name: "Mumbai", position: "19.0760, 72.8777" },
  { name: "Pune", position: "18.5204, 73.8567" },
  { name: "Bengaluru", position: "12.9716, 77.5946" },
];

export function LocationBox({ device, onClose }: { device: Device; onClose: () => void }) {
  const own = state.value?.settings.recentPlaces ?? [];
  const places = [...own, ...CITIES.filter((c) => !own.some((p) => p.position === c.position))].slice(0, 5);
  const [position, setPosition] = useState(device.location ?? places[0]?.position ?? "");
  const [busy, setBusy] = useState(false);

  const set = async (where: string, name: string) => {
    setBusy(true);
    const title = "The location was not set";
    const done = await attempt(
      api.setLocation(device.id, where, name).then(() => true),
      title,
    );
    setBusy(false);
    if (done) onClose();
  };
  const nameOf = (where: string) => places.find((p) => p.position === where.trim())?.name ?? "";

  return (
    <section class="location" aria-label="Set location">
      <div class="location-head">
        <h2>Set location</h2>
        <IconButton icon="close" label="Close" onClick={onClose} />
      </div>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          set(position, nameOf(position));
        }}
      >
        <Field id="position" label="Latitude, longitude">
          <input
            id="position"
            type="text"
            class="mono"
            value={position}
            onInput={(e) => setPosition(e.currentTarget.value)}
          />
        </Field>
        <div class="places">
          <span>{own.length > 0 ? "Recent" : "Cities"}</span>
          {places.map((place) => (
            <button type="button" key={place.position} onClick={() => setPosition(place.position)}>
              <span>{place.name || "No name"}</span>
              <span class="mono">{place.position}</span>
            </button>
          ))}
        </div>
        <div class="location-acts">
          <Button
            disabled={busy || !device.location}
            onClick={async () => {
              await attempt(api.useRealLocation(device.id));
              onClose();
            }}
          >
            Use real location
          </Button>
          <Button kind="primary" type="submit" disabled={busy || !position.trim()}>
            Set location
          </Button>
        </div>
      </form>
    </section>
  );
}
