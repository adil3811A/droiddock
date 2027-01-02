//! Everything DroidDock does with Android devices. The app and the terminal
//! commands are both thin layers on top of this.

pub mod adb;
pub mod avd;
pub mod control;
pub mod crash;
pub mod download;
pub mod emulator;
pub mod error;
pub mod h264;
pub mod hub;
pub mod info;
pub mod install;
pub mod location;
pub mod logs;
pub mod mirror;
pub mod mp4;
pub mod pairing;
pub mod process;
pub mod repository;
pub mod rotation;
pub mod sdk;
pub mod stats;
pub mod store;
pub mod tools;
pub mod update;
pub mod usb;
pub mod view;

pub use error::{Error, Result};
