# Third-party software in DroidDock

## scrcpy server, version 5.2

DroidDock includes the unchanged file `scrcpy-server-v5.2` from
[scrcpy](https://github.com/Genymobile/scrcpy), which shows and controls the
screen of an Android device. It is copied to the device while its screen is
open and removed right after.

Copyright (C) 2018 Genymobile
Copyright (C) 2018-2026 Romain Vimont

Licensed under the Apache License, Version 2.0. The full text is in
`vendor/scrcpy/LICENSE`.

## Android tools

DroidDock does not include Google's Android tools. It downloads them from
Google's own server after you agree, under Google's licence terms.

## Libraries

DroidDock is built with open source Rust and JavaScript libraries, listed in
`Cargo.lock` and `package-lock.json`, among them Tauri, Tokio and Preact.
