import { useEffect, useState } from "preact/hooks";
import { type AndroidVersion, api, type Model, type Offer } from "../api";
import { errorText, size } from "../format";
import { devices, dialog, download } from "../store";
import { Button, DialogBox, Field } from "../ui";
import { DownloadBar, Terms } from "./download";
import { Parts } from "./parts";

const close = () => {
  dialog.value = null;
};

const RAM = [2, 3, 4, 6, 8];
const STORAGE = [6, 8, 16, 32, 64];

/** "Medium phone 16", or with a number if that is taken. */
export function suggestName(model: string, version: string, taken: string[]): string {
  const base = `${model} ${version.replace("Android ", "")}`;
  const used = new Set(taken.map((n) => n.toLowerCase()));
  let name = base;
  for (let n = 2; used.has(name.toLowerCase()); n += 1) name = `${base} (${n})`;
  return name;
}

export function CreateDialog() {
  const [models, setModels] = useState<Model[]>([]);
  const [versions, setVersions] = useState<AndroidVersion[]>([]);
  const [model, setModel] = useState("medium_phone");
  const [image, setImage] = useState("");
  const [ramGb, setRam] = useState(2);
  const [storageGb, setStorage] = useState(6);
  const [quickStart, setQuickStart] = useState(false);
  const [ownName, setOwnName] = useState<string | null>(null);
  const [offer, setOffer] = useState<Offer | null>(null);
  const [problem, setProblem] = useState("");
  const [busy, setBusy] = useState(false);

  const load = () => {
    setProblem("");
    Promise.all([api.models(), api.androidVersions()]).then(
      ([m, v]) => {
        setModels(m);
        setVersions(v);
        // One that is here already needs no download.
        setImage((v.find((x) => x.installed) ?? v[0])?.image ?? "");
      },
      (error) => setProblem(errorText(error)),
    );
  };
  useEffect(load, []);

  useEffect(() => {
    setOffer(null);
    if (!image) return;
    let current = true;
    api.offer(true, image).then(
      (found) => current && setOffer(found),
      (error) => current && setProblem(errorText(error)),
    );
    return () => {
      current = false;
    };
  }, [image]);

  const version = versions.find((v) => v.image === image);
  const modelName = models.find((m) => m.id === model)?.name ?? "";
  const taken = devices.value.filter((d) => d.kind === "emulator").map((d) => d.name);
  const name = ownName ?? (version ? suggestName(modelName, version.name, taken) : "");
  const mustDownload = offer !== null && offer.packages.length > 0;

  const run = async (event: Event) => {
    event.preventDefault();
    if (!offer) return;
    setBusy(true);
    setProblem("");
    try {
      if (mustDownload) {
        download.value = null;
        await api.install(offer.packages);
        setOffer({ packages: [], size: 0, terms: "", parts: [] });
      }
      await api.createEmulator({ name, model, image, ramGb, storageGb, quickStart });
      close();
    } catch (error) {
      setProblem(errorText(error));
    }
    setBusy(false);
  };

  return (
    <DialogBox title="Create an emulator" width={580} onClose={busy ? undefined : close}>
      <form onSubmit={run} class="dialog-form">
        <fieldset disabled={busy} class="plain">
          <Field id="name" label="Name">
            <input
              id="name"
              type="text"
              data-first
              maxLength={60}
              value={name}
              onInput={(e) => setOwnName(e.currentTarget.value)}
            />
          </Field>
          <div class="grid-2">
            <Field id="model" label="Phone model">
              <select id="model" value={model} onChange={(e) => setModel(e.currentTarget.value)}>
                {models.map((m) => (
                  <option key={m.id} value={m.id}>
                    {m.name}
                  </option>
                ))}
              </select>
            </Field>
            <Field id="version" label="Android version">
              <select id="version" value={image} onChange={(e) => setImage(e.currentTarget.value)}>
                {versions.length === 0 && <option value="">{problem ? "Not loaded" : "Loading"}</option>}
                {versions.map((v) => (
                  <option key={v.image} value={v.image}>
                    {v.installed ? `${v.name}, already here` : v.name}
                  </option>
                ))}
              </select>
            </Field>
            <Field id="ram" label="RAM">
              <select id="ram" value={String(ramGb)} onChange={(e) => setRam(Number(e.currentTarget.value))}>
                {RAM.map((gb) => (
                  <option key={gb} value={String(gb)}>{`${gb} GB`}</option>
                ))}
              </select>
            </Field>
            <Field id="storage" label="Storage">
              <select
                id="storage"
                value={String(storageGb)}
                onChange={(e) => setStorage(Number(e.currentTarget.value))}
              >
                {STORAGE.map((gb) => (
                  <option key={gb} value={String(gb)}>{`${gb} GB`}</option>
                ))}
              </select>
            </Field>
          </div>
          <label class="check">
            <input type="checkbox" checked={quickStart} onChange={(e) => setQuickStart(e.currentTarget.checked)} />
            <span>
              <strong>Quick start</strong>
              <br />
              <span class="muted">Continues from where it stopped. This can take several GB of disk space.</span>
            </span>
          </label>
        </fieldset>
        {mustDownload && !busy && version && (
          <div>
            <Parts parts={offer.parts} />
            <p class="hint">
              {`What needs installing is a ${size(offer.size)} download from Google. The rest is used as it is.`}
            </p>
          </div>
        )}
        {mustDownload && !busy && <Terms terms={offer.terms} />}
        {busy && mustDownload && <DownloadBar />}
        {problem && (
          <p class="red" role="alert">
            {problem}
          </p>
        )}
        {!busy && (
          <div class="dialog-acts">
            <Button onClick={close}>Cancel</Button>
            {versions.length === 0 && problem ? (
              <Button kind="primary" onClick={load}>
                Try again
              </Button>
            ) : (
              <Button kind="primary" type="submit" disabled={!offer || !name.trim()}>
                {mustDownload ? "Accept, download and create" : "Create"}
              </Button>
            )}
          </div>
        )}
      </form>
    </DialogBox>
  );
}
