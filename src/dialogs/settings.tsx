import { useEffect, useState } from "preact/hooks";
import { api, type TerminalCommand } from "../api";
import { attempt, dialog, state } from "../store";
import { Button, Choice, DialogBox } from "../ui";
import { ToolsFolder } from "./folder";

const close = () => {
  dialog.value = null;
};

export function SettingsDialog() {
  const [command, setCommand] = useState<TerminalCommand | null>(null);
  useEffect(() => {
    api.terminalCommand().then(setCommand, () => {});
  }, []);
  const [choosing, setChoosing] = useState(false);
  const [version, setVersion] = useState("");
  useEffect(() => {
    api.version().then(setVersion, () => {});
  }, []);
  const now = state.value;
  if (!now) return null;
  return (
    <DialogBox title="Settings" width={560} onClose={close}>
      <Choice
        label="Look"
        value={now.settings.theme}
        options={[
          { value: "system", label: "Same as the computer" },
          { value: "light", label: "Light" },
          { value: "dark", label: "Dark" },
        ]}
        onChange={(theme) => attempt(api.setTheme(theme))}
      />
      <div>
        <Choice
          label="Smoothness of the live screen"
          value={now.settings.frameRate}
          options={[
            { value: "auto", label: "Automatic" },
            { value: "30", label: "30 frames" },
            { value: "60", label: "60 frames" },
          ]}
          onChange={(rate) => attempt(api.setFrameRate(rate))}
        />
        <p class="hint">
          Automatic starts at 30 frames a second and goes up to 60 when this computer handles it easily.
        </p>
      </div>
      <div class="setting">
        <div>
          <strong>Terminal command</strong>
          <p class="hint">
            {command?.added
              ? "Write droiddock help in a terminal to see what it can do. Claude can use it too."
              : "Lets you, or Claude in a terminal, use DroidDock by writing droiddock."}
            {command?.added &&
              !command.foundByTerminal &&
              ` Your terminal does not look in ${folder(command.file)} yet.`}
          </p>
        </div>
        {command?.added ? (
          <span class="status on">
            <span class="dot" aria-hidden="true" />
            Added
          </span>
        ) : (
          <Button
            disabled={!command}
            onClick={async () => setCommand((await attempt(api.addTerminalCommand())) ?? command)}
          >
            Add it
          </Button>
        )}
      </div>
      <div class="setting">
        <div>
          <strong>Android tools</strong>
          <p class="hint">{now.hasTools ? now.toolsFolder : "Not on this computer yet"}</p>
        </div>
        {now.hasTools ? (
          <div class="setting-acts">
            <Button
              onClick={() => {
                dialog.value = { name: "tools" };
              }}
            >
              See what is there
            </Button>
            <Button aria-expanded={choosing} onClick={() => setChoosing(!choosing)}>
              Change
            </Button>
          </div>
        ) : (
          <Button
            onClick={() => {
              dialog.value = { name: "tools" };
            }}
          >
            Set up
          </Button>
        )}
      </div>
      {choosing && <ToolsFolder now={now.toolsFolder} onDone={() => setChoosing(false)} />}
      <div class="setting">
        <div>
          <strong>{`DroidDock ${version}`}</strong>
          <p class="hint">
            Logs, screenshots and recordings stay on this computer. There is no account. The live screen uses scrcpy,
            under the Apache License 2.0.
          </p>
        </div>
      </div>
    </DialogBox>
  );
}

const folder = (file: string) => file.replace(/[\\/][^\\/]*$/, "");
