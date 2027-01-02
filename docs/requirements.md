# Requirements, and how each one is checked

Every line of the two requirements documents and every screen of the design is here.

- **Tested**: an automatic test checks it on every change. Where it runs is named.
- **Measured**: measured by hand, with the number.
- **Needs a real phone**: the software part is tested with a pretend phone, but a person still has to confirm it.

"Pretend phone" is a program that answers like a phone and sends a video as its screen. "Real emulator" is Google's own, with Android 11 and 16, and the newest version in the run from first start to closing. "Real app" means the finished window, used by clicks.

## What version 1 does

| # | Requirement | State | How |
| --- | --- | --- | --- |
| 1 | Create, start, stop, wipe and delete emulators, without Android Studio | Tested | `avd` and `emulator` unit tests. Real emulator: created, started, stopped and deleted. Real app: a first evening from nothing (`e2e/google.test.mjs`) |
| 2 | Connect phones by USB or wireless, and pair with a QR code | Needs a real phone | `devices.rs`: `a_phone_on_the_cable…`, `pairs_by_qr_code_and_reconnects_by_itself` |
| 3 | Show the screen, and control it with mouse and keyboard | Tested, needs a real phone | Real emulator: a click and typed text reach a sample app. Real app: the picture has the right colour, and a click gets through |
| 4 | Rotate, screenshot, record, set the location | Tested, needs a real phone | Real emulator: the sample app reports each turn, and that it stays turned, and the location, set the phone's way on Android 11 and 16 too. The recording is checked with ffprobe |
| 5 | Memory and CPU of the running app | Tested | `stats` unit tests, real emulator |
| 6 | The app's logs, with search and an errors filter | Tested | `logs` unit tests, `screens.test.tsx`, real emulator |
| 7 | Show a crash when it happens, and copy the error with one tap | Tested | `crash` unit tests for Java, Kotlin, native, Flutter and React Native errors. Real emulator: a crash made by a click |
| 8 | Terminal commands for Claude | Tested | `cli` unit tests. Real app: every command used on a real emulator |

## The two screens

| Requirement | State | How |
| --- | --- | --- |
| Start screen: start an emulator or pair a phone | Tested | `screens.test.tsx`, real app |
| Device screen: opens once the device is on, live screen on one side, memory, CPU, logs and crashes on the other | Tested | `store.test.ts`, real app |
| A tab for each connected device, one shown at a time | Tested | `store.test.ts`, real app |

## Decided

| Requirement | State | How |
| --- | --- | --- |
| Linux, Mac and Windows | Tested | All unit tests run on all three. The Linux files are opened on eight systems. On Mac and Windows the finished app is started and plays a pretend phone's screen (`e2e/window.mjs`), but nobody has looked at its window there yet |
| Rust and Tauri, TypeScript, the system's own web view | Done | |
| Missing Android tools are installed on first start, after the size and a yes | Tested | `screens.test.tsx`, real app with Google's real server |
| Android tools that are there already are used | Tested | `sdk` unit tests, `screens.test.tsx` for a folder chosen by hand |
| Shows which Android tools are here already and which need installing, with their size | Tested | `tools` unit tests and `screens.test.tsx` for none, some and all of them. Real app with some of them (`e2e/app.test.mjs`) and with Google's real server (`e2e/google.test.mjs`) |
| Creating offers model, Android version, RAM and storage, with sensible values | Tested | `screens.test.tsx`, real app |
| A missing system image is downloaded after the size and a yes | Tested | `screens.test.tsx`, real app |
| Starts fresh. Quick start is a switch for each emulator. A button clears the saved state | Tested | `emulator` and `avd` unit tests, `screens.test.tsx` |
| Wiping and deleting ask first | Tested | `screens.test.tsx` |
| Closing DroidDock shuts down the running emulator | Tested | Real app: the window is closed, and the emulator is gone |
| One QR code for any phone, from a button | Needs a real phone | `pairing` unit tests, real app |
| A paired phone connects by itself on the same Wi-Fi | Needs a real phone | `pairs_by_qr_code_and_reconnects_by_itself` |
| Android 11 or newer. Older phones are left out | Tested | `a_phone_older_than_android_11_is_left_out` |
| The list shows how many are connected, and each name and status. No battery | Tested | `screens.test.tsx` |
| Phones can have custom names, and can be removed | Tested | `phones_can_be_renamed_and_removed`, `screens.test.tsx` |
| Commands start and stop an emulator, list devices, show logs and crashes | Tested | `cli` unit tests, real app |
| Claude can tap, type and take screenshots | Tested | Real app, on a real emulator |
| Memory, CPU and logs follow the open app. One app can be pinned | Tested | `follows_the_open_app_unless_one_is_pinned` |
| Logs show only the app at first. The whole phone is an option | Tested | `shows_only_the_apps_logs_until_asked_for_all`, real app |
| One button copies all the logs that the search and filters leave | Tested | `screens.test.tsx` |
| A crash shows a notification in the bottom right corner. Tapping it copies the error | Tested | `screens.test.tsx`, real app |
| A separate section lists every notification | Tested | `screens.test.tsx` |

## Speed and size

Measured on Linux on a computer with 4 processor cores and no graphics card, with a pretend phone. **None of these has been measured on a weak laptop with a real phone yet**, which the requirements ask for before version 1 is called ready. `e2e/measure.mjs` and `e2e/latency.mjs` measure them again.

| Requirement | Target | Measured here |
| --- | --- | --- |
| Download size | Under 30 MB | 3 to 8 MB. Each build fails if a file is larger than 30 MB |
| Start time | Within 2 seconds | 0.5 seconds the first time, 0.3 after that |
| Memory, with one phone on screen | Under 250 MB | **About 270 MB, so 20 MB over.** The system's web view is counted in, and also about 25 MB of software graphics that only a computer without a graphics card needs. Leaving that out was tried, and broke the live screen on Fedora |
| Processor use when nothing is happening | Under 2% | 0.5% of one core |
| From a click to the screen reacting, by USB | Under 150 ms | 35 ms in the middle of 30 clicks and 80 ms at most, without the phone's own time and the cable |
| Smoothness | 60 frames on a strong laptop, 30 on a weak one | The choice is tested in `pace.test.ts`. Not measured on a laptop |
| Memory and CPU figures | Every 1 to 2 seconds | Every 1.5 seconds |
| From a crash to its notification | Within 2 seconds | About 0.5 seconds on a real emulator |

| Requirement | State | How |
| --- | --- | --- |
| Starts at 30 frames, goes up to 60 when that is easy, and drops back. A setting can fix it | Tested | `pace.test.ts` |
| A click made while the picture changes its size still counts | Tested | `live-screen.test.tsx` |
| Only the tab on display streams its screen | Tested | Real app: the pretend phones count their open screens |

## Systems

| Requirement | State | How |
| --- | --- | --- |
| Linux, any distro | Tested on eight | Ubuntu 22.04, 24.04 and 26.04, Debian 12 and 13, Fedora, Arch, openSUSE, with a phone that sends H.264 and one that sends VP8. Systems without WebKitGTK 4.1, such as Ubuntu 20.04, cannot run it |
| One AppImage file for most distros, without installing | Tested | `packaging/try-on.sh`. The system's web view has to be there. If not, DroidDock names the command to get it |
| Works with any framework | Tested | `crash` and `logs` unit tests. It reads only from Android itself |

## Reliability

| Requirement | State | How |
| --- | --- | --- |
| If a phone disconnects, the app says so and reconnects | Needs a real phone | `a_phone_on_the_cable…`, `a_recording_is_kept_when_the_phone_leaves` |
| A stopped download continues where it stopped | Tested | `continues_after_an_interruption` |
| One device's problem leaves the other tabs alone | Tested | `a_problem_with_one_device_leaves_the_others_alone` |
| A set location is given back when the phone was unplugged, or DroidDock closes | Tested | `a_phone_unplugged_with_a_set_location…` |
| If a video decoder says it works and then does not, the other kind of video is tried. If none works, the app says why | Tested | `player.test.ts`, `live-screen.test.tsx` |
| Opening DroidDock always shows a window, with the reason in it if it cannot start | Tested on Linux | `e2e/opening.mjs`: a page that never loads, and a web view that keeps crashing |
| The icon opens the window with the terminal command switched on too | Tested | `packaging/inside.sh` on seven systems, `e2e/opening.mjs` |
| If the page inside the window crashes, it comes back by itself | Tested on Linux | `e2e/window.mjs` |
| An emulator that is only starting can be stopped, and closing DroidDock stops it too | Tested | `an_emulator_that_is_only_starting_can_be_stopped` |
| Logs on display have a size limit | Tested | `never_keeps_more_than_its_limit`, `store.test.ts` |

## Security and privacy

| Requirement | State | How |
| --- | --- | --- |
| Logs, screenshots and recordings stay on the computer | Tested | `takes_a_screenshot_and_keeps_it_on_this_computer`. DroidDock contacts only Google's download server and GitHub |
| No account and no sign-in | Done | |
| Each pairing code works only once | Tested | `every_code_is_new`, `a_wrong_or_used_code_does_not_pair` |
| The terminal commands work only on the same computer | Done | They open no network port of their own |
| Android tools come only from Google's servers | Tested | `leaves_out_previews_and_other_servers` |
| Each download is checked before use | Tested | `throws_away_a_damaged_file` |

## Ease of use and upkeep

| Requirement | State | How |
| --- | --- | --- |
| Wiping and deleting ask first, downloads show their size and ask | Tested | `screens.test.tsx` |
| A new user gets a phone on screen within 5 minutes, without a guide | Needs a real phone | |
| Errors say what went wrong and what to do next | Tested | `says_why_an_emulator_did_not_start`, `connecting_by_hand_says_what_is_wrong` and others |
| One codebase for all three systems | Done | |
| Every change is tested on Linux, Mac and Windows | Done | `.github/workflows/checks.yml` |
| Says when a new version is ready, and installs it only after a yes | Tested | `update` unit tests, `screens.test.tsx`. There is no newer release yet to try it with |

## The design, in light and dark

Each screen was pictured in the real app and compared with the design by eye.

| Screen | Light | Dark |
| --- | --- | --- |
| Start screen | Matches | Matches |
| Pair a phone | Matches | Matches |
| Emulator menu, and the question before deleting | Matches | Matches |
| Device screen with logs | Matches | Matches |
| Set location | Matches | Matches |
| A crash, and its notification | Matches | Matches |
| List of notifications | Matches | Matches |
| Create an emulator, with a link to Google's terms added | Matches | Matches |
| First start and settings, which the design does not show | Made in the same style | Made in the same style |
