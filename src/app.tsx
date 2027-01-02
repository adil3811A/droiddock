import { Dialogs } from "./dialogs/dialogs";
import { Icon } from "./icons";
import { NotificationPanel } from "./notifications";
import { DeviceScreen } from "./screens/device";
import { StartScreen } from "./screens/start";
import { current, DEVICES, dialog, showNotifications, showTab, state, tab, tabs, unseen } from "./store";
import { Toasts } from "./toasts";

export function App() {
  if (!state.value) return null;
  return (
    <>
      <TopBar />
      {current.value ? <DeviceScreen key={current.value.id} device={current.value} /> : <StartScreen />}
      {showNotifications.value && <NotificationPanel />}
      <Dialogs />
      <Toasts />
    </>
  );
}

function TopBar() {
  const openNotifications = () => {
    showNotifications.value = !showNotifications.value;
    unseen.value = 0;
  };
  return (
    <nav class="top" aria-label="Open devices">
      <div class="tabs">
        <button
          type="button"
          class="tab"
          aria-current={tab.value === DEVICES ? "page" : undefined}
          onClick={() => showTab(DEVICES)}
        >
          <Icon name="grid" />
          <span>Devices</span>
        </button>
        {tabs.value.map((device) => (
          <button
            type="button"
            class="tab"
            key={device.id}
            aria-current={tab.value === device.id ? "page" : undefined}
            onClick={() => showTab(device.id)}
          >
            <Icon name={device.kind === "phone" ? "phone" : "screen"} />
            <span>{device.name}</span>
          </button>
        ))}
      </div>
      <div class="top-right">
        <button type="button" class="quiet" aria-expanded={showNotifications.value} onClick={openNotifications}>
          <Icon name="bell" />
          <span>Notifications</span>
          {unseen.value > 0 && <span class="badge">{unseen.value}</span>}
        </button>
        <button
          type="button"
          class="quiet"
          aria-label="Settings"
          title="Settings"
          onClick={() => {
            dialog.value = { name: "settings" };
          }}
        >
          <Icon name="settings" />
        </button>
      </div>
    </nav>
  );
}
