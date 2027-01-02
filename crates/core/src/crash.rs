//! Notices crashes in the log, for native, Flutter and React Native apps.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::logs::{Level, LogLine};

/// A crash is written as many lines. It is complete after this much silence.
const SILENCE: Duration = Duration::from_millis(400);
const LONGEST: usize = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// The app closed.
    Stopped,
    /// An error the app did not handle. The app may still be running.
    Error,
    /// The app is frozen.
    NotResponding,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crash {
    pub kind: Kind,
    /// Empty when the log does not say it. Then `pid` tells which app it was.
    pub package: String,
    pub pid: u32,
    /// The first line that says what went wrong.
    pub summary: String,
    pub details: String,
    pub time: String,
}

struct Open {
    crash: Crash,
    lines: usize,
    last: Instant,
}

#[derive(Default)]
pub struct Detector {
    open: HashMap<(u32, String), Open>,
}

impl Detector {
    /// Looks at one line of the log.
    pub fn feed(&mut self, line: &LogLine, now: Instant) -> Vec<Crash> {
        let key = (line.pid, line.tag.clone());
        let begins = begins(line);
        let mut done = vec![];
        if begins.is_some() {
            done.extend(self.open.remove(&key).map(|o| o.crash));
        }
        if let Some((kind, summary)) = begins {
            let crash = Crash {
                kind,
                package: String::new(),
                pid: line.pid,
                summary,
                details: String::new(),
                time: line.time.clone(),
            };
            self.open.insert(key.clone(), Open { crash, lines: 0, last: now });
        }
        if let Some(open) = self.open.get_mut(&key) {
            open.last = now;
            if open.lines < LONGEST {
                open.lines += 1;
                add(&mut open.crash, &line.text);
            }
        }
        done
    }

    /// Returns the crashes that are complete.
    pub fn finished(&mut self, now: Instant) -> Vec<Crash> {
        let keys: Vec<_> =
            self.open.iter().filter(|(_, o)| now.duration_since(o.last) >= SILENCE).map(|(k, _)| k.clone()).collect();
        keys.into_iter().filter_map(|k| self.open.remove(&k)).map(|o| tidy(o.crash)).collect()
    }

    pub fn finish_all(&mut self) -> Vec<Crash> {
        self.open.drain().map(|(_, o)| tidy(o.crash)).collect()
    }

    pub fn is_busy(&self) -> bool {
        !self.open.is_empty()
    }
}

/// Decides whether a line is the start of a crash.
fn begins(line: &LogLine) -> Option<(Kind, String)> {
    let text = line.text.as_str();
    match line.tag.as_str() {
        "AndroidRuntime" if text.starts_with("FATAL EXCEPTION") => Some((Kind::Stopped, String::new())),
        "DEBUG" if text.starts_with("*** *** ***") => Some((Kind::Stopped, String::new())),
        "ActivityManager" if line.level == Level::Error && text.starts_with("ANR in ") => {
            Some((Kind::NotResponding, String::new()))
        }
        "flutter" if line.level == Level::Error => {
            text.split_once("Unhandled Exception: ").map(|(_, what)| (Kind::Error, what.to_string()))
        }
        "flutter" if text.contains("══╡ EXCEPTION CAUGHT BY") => Some((Kind::Error, String::new())),
        "ReactNativeJS" if line.level == Level::Error => {
            let name = text.split([':', ' ']).next().unwrap_or_default();
            (name.ends_with("Error") || text.starts_with("Invariant Violation"))
                .then(|| (Kind::Error, text.to_string()))
        }
        _ => None,
    }
}

fn add(crash: &mut Crash, text: &str) {
    if let Some(rest) = text.strip_prefix("Process: ") {
        let (package, pid) = rest.split_once(", PID: ").unwrap_or((rest, ""));
        crash.package = package.split(':').next().unwrap_or_default().into();
        crash.pid = pid.trim().parse().unwrap_or(crash.pid);
    } else if let Some(rest) = text.strip_prefix("ANR in ") {
        crash.package = rest.split([' ', ':']).next().unwrap_or_default().into();
    } else if let Some((left, rest)) = text.split_once(">>> ") {
        crash.package = rest.split(" <<<").next().unwrap_or_default().split(':').next().unwrap_or_default().into();
        let pid = left.strip_prefix("pid: ").and_then(|l| l.split(',').next());
        crash.pid = pid.and_then(|p| p.trim().parse().ok()).unwrap_or(crash.pid);
    } else if crash.summary.is_empty() {
        let says_what = match crash.kind {
            Kind::NotResponding => text.strip_prefix("Reason: "),
            _ if text.starts_with("signal ") => Some(text),
            _ if text.starts_with("FATAL EXCEPTION") || text.starts_with("***") => None,
            // A native crash first lists facts about the phone.
            _ if [
                "Build fingerprint:",
                "Revision:",
                "ABI:",
                "Timestamp:",
                "Process uptime:",
                "Cmdline:",
                "uid:",
                "tagged_addr",
            ]
            .iter()
            .any(|p| text.starts_with(p)) =>
            {
                None
            }
            _ if text.contains("══╡") || text.starts_with("The following") || text.trim().is_empty() => None,
            _ => Some(text),
        };
        crash.summary = says_what.unwrap_or_default().trim().into();
    }
    if !crash.details.is_empty() {
        crash.details.push('\n');
    }
    crash.details.push_str(text);
}

fn tidy(mut crash: Crash) -> Crash {
    // Flutter puts its own source position in front of the error.
    if let Some((_, rest)) = crash.details.split_once("Unhandled Exception: ") {
        crash.details = rest.to_string();
    }
    if crash.summary.is_empty() {
        crash.summary = match crash.kind {
            Kind::NotResponding => "The app is frozen".into(),
            _ => "The log does not say why".into(),
        };
    }
    crash
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logs::parse;

    fn run(lines: &str) -> Vec<Crash> {
        let mut detector = Detector::default();
        let start = Instant::now();
        let mut found = vec![];
        for line in lines.lines().filter_map(|l| parse(l.trim_start())) {
            found.extend(detector.feed(&line, start));
        }
        assert!(detector.finished(start).is_empty(), "waits for the rest of the lines");
        found.extend(detector.finished(start + SILENCE));
        assert!(!detector.is_busy());
        found
    }

    #[test]
    fn notices_a_java_or_kotlin_crash() {
        let found = run("01-02 00:54:38.100  4321  4321 E AndroidRuntime: FATAL EXCEPTION: main
            01-02 00:54:38.100  4321  4321 E AndroidRuntime: Process: com.example.list, PID: 4321
            01-02 00:54:38.100  4321  4321 E AndroidRuntime: java.lang.IllegalStateException: No list
            01-02 00:54:38.100   999   999 I Other: unrelated
            01-02 00:54:38.101  4321  4321 E AndroidRuntime: \tat com.example.list.Main.open(Main.kt:12)");
        assert_eq!(found.len(), 1);
        let crash = &found[0];
        assert_eq!((crash.kind, crash.package.as_str(), crash.pid), (Kind::Stopped, "com.example.list", 4321));
        assert_eq!(crash.summary, "java.lang.IllegalStateException: No list");
        assert!(crash.details.ends_with("Main.kt:12)") && !crash.details.contains("unrelated"));
        assert_eq!(crash.time, "00:54:38");
    }

    #[test]
    fn notices_a_flutter_error() {
        let found = run("01-02 00:54:38.100  4321  4350 E flutter : [ERROR:flutter/runtime/dart_vm_initializer.cc(40)] Unhandled Exception: FormatException: Invalid number (at character 1)
            01-02 00:54:38.100  4321  4350 E flutter : #0      parseQuantity (add_item.dart:48)");
        assert_eq!(found[0].kind, Kind::Error);
        assert_eq!(
            (found[0].summary.as_str(), found[0].pid),
            ("FormatException: Invalid number (at character 1)", 4321)
        );
        assert_eq!(
            found[0].details,
            "FormatException: Invalid number (at character 1)\n#0      parseQuantity (add_item.dart:48)"
        );
    }

    #[test]
    fn notices_a_flutter_screen_error() {
        let found = run("01-02 00:54:38.100  4321  4350 I flutter : ══╡ EXCEPTION CAUGHT BY WIDGETS LIBRARY ╞══════
            01-02 00:54:38.100  4321  4350 I flutter : The following RangeError was thrown building Home:
            01-02 00:54:38.100  4321  4350 I flutter : RangeError (index): Index out of range");
        assert_eq!(found[0].summary, "RangeError (index): Index out of range");
    }

    #[test]
    fn notices_react_native_errors() {
        let found = run("01-02 00:54:38.100  5  5 E ReactNativeJS: TypeError: undefined is not a function
            01-02 00:54:38.100  6  6 E ReactNativeJS: Warning: just a warning");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].summary, "TypeError: undefined is not a function");
    }

    #[test]
    fn notices_a_native_crash() {
        let found = run("01-02 00:54:38.100  700  700 F DEBUG   : *** *** *** *** ***
            01-02 00:54:38.100  700  700 F DEBUG   : Build fingerprint: 'x'
            01-02 00:54:38.100  700  700 F DEBUG   : pid: 4321, tid: 4350, name: 1.raster  >>> com.example.list <<<
            01-02 00:54:38.100  700  700 F DEBUG   : signal 11 (SIGSEGV), code 1 (SEGV_MAPERR), fault addr 0x0");
        assert_eq!((found[0].package.as_str(), found[0].pid), ("com.example.list", 4321));
        assert!(found[0].summary.starts_with("signal 11"));
    }

    #[test]
    fn notices_a_frozen_app() {
        let found =
            run("01-02 00:54:38.100  900  950 E ActivityManager: ANR in com.example.list (com.example.list/.Main)
            01-02 00:54:38.100  900  950 E ActivityManager: PID: 4321
            01-02 00:54:38.100  900  950 E ActivityManager: Reason: Input dispatching timed out");
        assert_eq!((found[0].kind, found[0].package.as_str()), (Kind::NotResponding, "com.example.list"));
        assert_eq!(found[0].summary, "Input dispatching timed out");
    }

    #[test]
    fn keeps_two_crashes_apart() {
        let one = "01-02 00:54:38.100  1  1 E AndroidRuntime: FATAL EXCEPTION: main\n01-02 00:54:38.100  1  1 E AndroidRuntime: a.B: first\n";
        let found = run(&format!("{one}{}", one.replace("first", "second")));
        assert_eq!(found.iter().map(|c| c.summary.as_str()).collect::<Vec<_>>(), ["a.B: first", "a.B: second"]);
    }

    #[test]
    fn ordinary_errors_are_not_crashes() {
        assert!(run("01-02 00:54:20.100  4321  4350 E flutter : Sync failed: no answer from server").is_empty());
    }
}
