## Install

| Computer | File | How |
| --- | --- | --- |
| Most Linux systems | `{AppImage x86_64}` | Nothing to install. Run `chmod +x DroidDock-*.AppImage`, then open it |
| Fedora | `{rpm x86_64}` | `sudo dnf install ./{rpm x86_64}` |
| openSUSE | `{rpm x86_64}` | `sudo zypper install --allow-unsigned-rpm ./{rpm x86_64}` |
| Ubuntu 22.04 and newer, Debian 12 and newer, Mint, Pop!_OS | `{deb amd64}` | `sudo apt install ./{deb amd64}` |
| Linux on ARM | `{AppImage aarch64}`, `{deb arm64}` or `{rpm aarch64}` | The same way |
| Mac, Apple and Intel | `{dmg universal}` | Open it and drag DroidDock to Applications |
| Windows 10 and 11 | `{exe x64}` | Run it |

If you have an earlier DroidDock, close it and install the new file over it. Your settings and paired phones stay.

Mac and Windows warn about the app the first time, because it is not signed with a paid certificate. The [README](https://github.com/adil3811A/droiddock#install) shows how to open it.

## Good to know

- On Linux, DroidDock uses your system's web view, WebKitGTK 4.1. Systems from before 2022, such as Ubuntu 20.04, do not have it.
- Before this release, the Linux files for usual computers were opened with a pretend phone on Ubuntu 22.04, 24.04 and 26.04, Debian 12 and 13, Fedora, Arch and openSUSE. The Mac and Windows apps played a pretend phone's screen too, but nobody has used their windows by hand yet.
- With a phone on screen, DroidDock uses about 270 MB of memory on a computer without a graphics card.
- Xiaomi, Redmi and POCO phones take clicks and typing only after "USB debugging (Security settings)" is switched on in the developer options.
- An emulator needs about 2 GB of memory or more, and virtualization switched on.
- Some phones need their maker's USB driver on Windows. Wi-Fi needs none.
