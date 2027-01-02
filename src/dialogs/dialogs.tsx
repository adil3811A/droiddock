import { dialog } from "../store";
import { ConfirmDialog, RenameDialog } from "./confirm";
import { CreateDialog } from "./create";
import { PairDialog } from "./pair";
import { SettingsDialog } from "./settings";
import { ToolsDialog } from "./tools";
import { UpdateDialog } from "./update";
import { UsbDialog } from "./usb";

export function Dialogs() {
  const shown = dialog.value;
  switch (shown?.name) {
    case "pair":
      return <PairDialog />;
    case "create":
      return <CreateDialog />;
    case "tools":
      return <ToolsDialog />;
    case "usb":
      return <UsbDialog />;
    case "settings":
      return <SettingsDialog />;
    case "update":
      return <UpdateDialog />;
    case "rename":
      return <RenameDialog id={shown.device} />;
    case "delete":
    case "wipe":
    case "remove":
      return <ConfirmDialog what={shown.name} id={shown.device} />;
    default:
      return null;
  }
}
