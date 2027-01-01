// Android tools that are on this computer already, in an unusual place.
import { useState } from "preact/hooks";
import { api } from "../api";
import { errorText } from "../format";
import { Button, Field } from "../ui";

export function ToolsFolder({ now, onDone }: { now: string; onDone: () => void }) {
  const [folder, setFolder] = useState(now);
  const [problem, setProblem] = useState("");
  const use = async (event: Event) => {
    event.preventDefault();
    try {
      await api.chooseToolsFolder(folder);
      setProblem("");
      onDone();
    } catch (error) {
      setProblem(errorText(error));
    }
  };
  return (
    <form class="tools-folder" onSubmit={use}>
      <Field id="tools-folder" label="Folder with the Android tools">
        <input
          id="tools-folder"
          type="text"
          spellcheck={false}
          value={folder}
          onInput={(e) => setFolder(e.currentTarget.value)}
        />
      </Field>
      <Button type="submit" disabled={!folder.trim()}>
        Use it
      </Button>
      {problem && (
        <p class="red" role="alert">
          {problem}
        </p>
      )}
    </form>
  );
}
