# DroidDock

A small desktop app to use Android emulators and phones, without Android Studio.

- **On a strong computer**, create and run an emulator with any Android version from 11 on.
- **On a weak computer**, plug in a phone, see its screen on the laptop, and use it with the mouse and keyboard.

Your code stays in VS Code or any other editor. DroidDock works with every framework, because it reads from Android itself: Flutter, React Native, native apps and anything else.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/device-dark.png">
  <img src="docs/pictures/device-light.png" alt="A phone's live screen on the left. Memory, CPU and logs of the open app on the right.">
</picture>

<sub>The pictures show the real app. The phone in them is a pretend one, made for the tests.</sub>

## What it does

- Creates, starts, stops, wipes and deletes **emulators**. It asks before it downloads anything.
- Connects **phones** by USB or Wi-Fi. Wi-Fi phones are paired by scanning a QR code, and come back by themselves.
- Shows the **live screen**, and passes on your clicks, scrolling and typing.
- **Rotates** the device, takes **screenshots**, **records** the screen and sets the **location**.
- Shows the **memory**, **CPU** and **logs** of the app that is open, or of one app that you pin.
- Tells you when an app **crashes**. One click copies the whole error.
- Gives you, and Claude, **terminal commands** for all of this.

| Start screen | A crash |
| --- | --- |
| ![Emulators on the left and phones on the right, each with its name and status](docs/pictures/start-light.png) | ![A crash notification in the corner, and the whole error](docs/pictures/crash-light.png) |
| **Pairing a phone** | **Setting the location** |
| ![A QR code, and three steps for the phone](docs/pictures/pair-light.png) | ![A box for a latitude and longitude, with some cities](docs/pictures/location-light.png) |
| **Dark mode** | **Settings** |
| ![The start screen in dark mode](docs/pictures/start-dark.png) | ![Look, smoothness, terminal command and Android tools](docs/pictures/settings-dark.png) |

## Install

Get the file for your computer from the [releases page](https://github.com/adil3811A/droiddock/releases). Each one is about 5 MB on Linux. No account is needed.

### Linux

| System | File |
| --- | --- |
| Any, without installing | `DroidDock-…-x86_64.AppImage` |
| Ubuntu 22.04 and newer, Debian 12 and newer, Mint, Pop!_OS | `DroidDock_…_amd64.deb` |
| Fedora, openSUSE | `DroidDock-….x86_64.rpm` |

There is also an ARM version of each, with `aarch64` or `arm64` in its name.

For the AppImage, allow it to run and open it:

```sh
chmod +x DroidDock-*.AppImage
./DroidDock-*.AppImage
```

DroidDock uses the web view of your system, WebKitGTK 4.1, and its video players, which is why it is so small. The `.deb` and `.rpm` files bring it along. If the AppImage does not find it, it tells you the command for your system:

| System | Command |
| --- | --- |
| Ubuntu, Debian | `sudo apt install libwebkit2gtk-4.1-0 gstreamer1.0-plugins-good gstreamer1.0-libav` |
| Fedora | `sudo dnf install webkit2gtk4.1 gstreamer1-plugins-good gstreamer1-plugin-openh264` |
| Arch | `sudo pacman -S webkit2gtk-4.1 gst-plugins-good gst-libav` |
| openSUSE | `sudo zypper install libwebkit2gtk-4_1-0 gstreamer-plugins-good` |

Systems older than these, such as Ubuntu 20.04 and Debian 11, do not have it, so DroidDock does not run there.

### Mac

Open the `.dmg` file and drag DroidDock to Applications. It works on Apple and Intel processors, from macOS 12 on with a current Safari.

The app is not signed with a paid Apple account, so the Mac stops it the first time. Open **System Settings > Privacy & Security**, scroll down, and click **Open Anyway**.

### Windows

Run the `-setup.exe` file. It needs no administrator. Windows may warn about an unknown publisher, because the app is not signed with a paid certificate: click **More info**, then **Run anyway**.

Some phones also need their maker's USB driver on Windows. Wi-Fi needs none.

## First steps

1. Open DroidDock. If Google's Android tools are not on your computer, it shows the size of the download and asks. If you already have some, for example from Android Studio, it shows where it found them, which ones are there and which still need installing. It uses what is there and downloads only the rest, after your yes. If yours are in an unusual folder, click **I have them already** and write the folder. You can see the list again in the settings.
2. Get a device:
   - **A phone by USB.** Turn on USB debugging on the phone, plug it in, and tap **Allow** on the phone.
   - **A phone by Wi-Fi.** Click **Pair a phone**, and scan the QR code from the phone's **Wireless debugging** page.
   - **An emulator.** Click **Create emulator**. The values are filled in already.
3. The device opens in its own tab.

To find the developer options on a phone, open **Settings > About phone** and tap **Build number** seven times.

On **Xiaomi, Redmi and POCO** phones, also switch on **USB debugging (Security settings)** in the developer options. Without it you see the screen, but clicks and typing do nothing.

On the live screen, a right click is Back, and Ctrl+V pastes the computer's text into the device.

## Terminal commands

In DroidDock's settings, click **Add it** next to **Terminal command**. Then you, or Claude in a terminal, can use the devices:

```
droiddock                         Open the window, and show this list
droiddock devices                 List emulators and phones
droiddock start <emulator>        Start an emulator and wait until it is on
droiddock stop <emulator>         Shut an emulator down
droiddock look                    List the texts and buttons on the screen, and where to tap
droiddock screenshot [file.png]   Save a picture of the screen
droiddock tap <x> <y>             Tap the screen
droiddock swipe <x> <y> <x> <y>   Swipe from one place to another
droiddock type <text>             Type text where the cursor is
droiddock key <name>              Press back, home, enter and other keys
droiddock logs                    Show what the open app logged
droiddock crashes                 Show recent crashes, with the whole error
```

`droiddock help` lists the options. The commands work only on the same computer. DroidDock opens nothing to the network for them.

To tell Claude about them, put a line like this in your project's `CLAUDE.md`:

> Use the `droiddock` command to see and use the connected Android device. Start with `droiddock help`.

## Good to know

- **Phones need Android 11 or newer.**
- **An emulator is heavy.** DroidDock is light, but an emulator is a whole virtual phone. It takes 2 GB of memory or more, and needs virtualization, which some computers have switched off in the BIOS.
- **Closing DroidDock shuts down the running emulators**, which frees their memory.
- **Your files stay on your computer.** That goes for logs, screenshots and recordings. DroidDock talks only to your devices, to Google's download server when you ask for Android tools, and to GitHub to see if there is a newer version.
- **Nothing stays on your phone.** DroidDock installs no app on it.

## Build it yourself

You need [Rust](https://rustup.rs), [Node](https://nodejs.org) 22 or newer, and [Tauri's system packages](https://tauri.app/start/prerequisites/).

```sh
npm install
npm run tauri dev      # run it
npm run tauri build    # make the files to install
```

To try it without a phone, start the pretend one:

```sh
cargo run -p droiddock-fake-device -- 5040 e2e/demo-screen.h264 540x1200
ANDROID_ADB_SERVER_PORT=5040 npm run tauri dev
```

### Tests

```sh
npm run check && npm test       # the screens
cargo test --workspace          # everything behind them, with a pretend phone
npm run build && cargo build -p droiddock --features tauri/custom-protocol && cargo build -p droiddock-fake-device
npm run test:app                # the real app with a pretend phone, on Linux
```

Every change is tested on Linux, Mac and Windows, and with real Android emulators. [docs/requirements.md](docs/requirements.md) lists each requirement and how it is checked.

### Release a new version

1. In a pull request, set the new version in `package.json` and in `Cargo.toml`, such as `1.1.0`, and merge it.
2. On GitHub, open **Actions**, then **Builds**, press **Run workflow**, and keep the branch `main`.
3. The pipeline runs every test, makes the files for Linux, Mac and Windows, and opens the Linux ones on eight systems. If anything fails, it stops there.
4. Then a draft appears under **Releases**, with the files and the release notes. Only people who can change this repository see it. Read it, and press **Publish release** when you are happy with it.

The notes come from the pull requests that were merged since the last release: each one's title, and the paragraph in its description that starts with "After:". A pull request with the line "Release note: none" is left out. The steps to install and the known limits come from `release-notes/every-release.md`. To write what is new by hand, add `release-notes/<version>.md`.

### How it is made

| Folder | What is in it |
| --- | --- |
| `src` | The screens, in TypeScript with Preact |
| `src-tauri` | The window and the terminal commands, in Rust with [Tauri](https://tauri.app) |
| `crates/core` | Everything that talks to devices, emulators and Google's server, in Rust |
| `crates/fake-device` | The pretend phone for the tests |
| `e2e` | Tests and pictures of the real app |
| `packaging` | The AppImage, the tests on other Linux systems, and the draft release with its notes |

The live screen uses the server part of [scrcpy](https://github.com/Genymobile/scrcpy), under the Apache License 2.0. See [THIRD-PARTY.md](THIRD-PARTY.md).
