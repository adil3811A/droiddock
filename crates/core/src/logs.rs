//! Reads the device's log and keeps a limited number of lines.

use std::collections::{HashSet, VecDeque};

use serde::Serialize;

/// Enough to scroll back through, and never more than a few MB of memory.
pub const KEEP: usize = 5000;
/// A single huge line is cut, so that it cannot fill the memory either.
const LONGEST: usize = 4000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Verbose,
    Debug,
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogLine {
    /// Counts up, so the screen can tell lines apart.
    pub id: u64,
    /// As the device writes it: `01-02 00:54:02.123`.
    #[serde(skip)]
    pub stamp: String,
    pub time: String,
    pub level: Level,
    pub tag: String,
    pub text: String,
    #[serde(skip)]
    pub pid: u32,
}

/// Reads one line in logcat's `threadtime` form.
pub fn parse(line: &str) -> Option<LogLine> {
    let line = line.trim_end_matches(['\r', '\n']);
    let mut rest = line;
    let mut word = || {
        rest = rest.trim_start();
        let end = rest.find(' ')?;
        let (word, after) = rest.split_at(end);
        rest = after;
        Some(word)
    };
    let date = word()?;
    let clock = word()?;
    let pid = word()?.parse().ok()?;
    let _thread: u32 = word()?.parse().ok()?;
    let level = match word()? {
        "V" => Level::Verbose,
        "D" => Level::Debug,
        "I" => Level::Info,
        "W" => Level::Warn,
        "E" | "F" | "A" => Level::Error,
        _ => return None,
    };
    let message = rest.trim_start();
    let (tag, text) = message.split_once(": ").or_else(|| message.strip_suffix(':').map(|t| (t, "")))?;
    let text: String = match text.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.into(),
    };
    Some(LogLine {
        id: 0,
        stamp: format!("{date} {clock}"),
        time: clock.split('.').next()?.into(),
        level,
        tag: tag.trim().into(),
        text,
        pid,
    })
}

/// The latest lines of one device: of the watched app, and of everything.
#[derive(Debug, Default)]
pub struct LogStore {
    everything: VecDeque<LogLine>,
    app: VecDeque<LogLine>,
    pids: HashSet<u32>,
    last_id: u64,
}

impl LogStore {
    /// Adds a line. Returns it, with its number, and whether the app wrote it.
    pub fn add(&mut self, mut line: LogLine) -> (LogLine, bool) {
        self.last_id += 1;
        line.id = self.last_id;
        push_limited(&mut self.everything, line.clone());
        let from_app = self.pids.contains(&line.pid);
        if from_app {
            push_limited(&mut self.app, line.clone());
        }
        (line, from_app)
    }

    /// Follows another app. Its lines so far are picked from everything kept.
    pub fn follow(&mut self, pids: &[u32]) {
        self.pids = pids.iter().copied().collect();
        self.app = self.everything.iter().filter(|l| self.pids.contains(&l.pid)).cloned().collect();
    }

    /// The same app got another process, for example after a restart. Lines of
    /// its earlier processes stay. Returns false if nothing changed.
    pub fn also_follow(&mut self, pids: &[u32]) -> bool {
        let new: Vec<u32> = pids.iter().copied().filter(|p| !self.pids.contains(p)).collect();
        if new.is_empty() {
            return false;
        }
        self.pids.extend(new.iter().copied());
        // Its first lines may have come before its number was known.
        let missed = self.everything.iter().filter(|l| new.contains(&l.pid)).cloned();
        let mut all: Vec<LogLine> = self.app.drain(..).chain(missed).collect();
        all.sort_by_key(|l| l.id);
        let skip = all.len().saturating_sub(KEEP);
        self.app = all.into_iter().skip(skip).collect();
        true
    }

    pub fn lines(&self, everything: bool) -> Vec<LogLine> {
        if everything { &self.everything } else { &self.app }.iter().cloned().collect()
    }
}

fn push_limited(list: &mut VecDeque<LogLine>, line: LogLine) {
    if list.len() == KEEP {
        list.pop_front();
    }
    list.push_back(line);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(pid: u32, text: &str) -> LogLine {
        parse(&format!("01-02 00:54:02.123  {pid}  {pid} I flutter : {text}")).unwrap()
    }

    #[test]
    fn reads_a_line() {
        let l = parse("01-02 00:54:20.001  4321  4350 E NetworkTask: Sync failed: no answer from server\r\n").unwrap();
        assert_eq!((l.time.as_str(), l.level, l.pid), ("00:54:20", Level::Error, 4321));
        assert_eq!((l.tag.as_str(), l.text.as_str()), ("NetworkTask", "Sync failed: no answer from server"));
        assert_eq!(l.stamp, "01-02 00:54:20.001");
    }

    #[test]
    fn reads_unusual_lines() {
        assert_eq!(parse("01-02 00:54:20.001  1  1 D Tag     :").unwrap().text, "");
        assert_eq!(parse("01-02 00:54:20.001  1  1 F libc    : Fatal signal").unwrap().level, Level::Error);
        assert!(parse("--------- beginning of main").is_none());
        assert!(parse("").is_none());
        let long = parse(&format!("01-02 00:54:20.001  1  1 D Tag: {}", "ल".repeat(9000))).unwrap();
        assert_eq!(long.text.chars().count(), LONGEST + 1);
    }

    #[test]
    fn never_keeps_more_than_its_limit() {
        let mut store = LogStore::default();
        store.follow(&[1]);
        for i in 0..KEEP + 10 {
            store.add(line(1, &i.to_string()));
        }
        assert_eq!((store.lines(true).len(), store.lines(false).len()), (KEEP, KEEP));
        assert_eq!(store.lines(false)[0].text, "10");
    }

    #[test]
    fn follows_the_app_and_finds_its_first_lines() {
        let mut store = LogStore::default();
        store.follow(&[1]);
        store.add(line(1, "a"));
        store.add(line(2, "b"));
        store.add(line(3, "other"));
        assert!(store.also_follow(&[2]), "the app restarted");
        assert!(!store.also_follow(&[2]));
        let texts: Vec<String> = store.lines(false).into_iter().map(|l| l.text).collect();
        assert_eq!(texts, ["a", "b"]);
        store.follow(&[3]);
        assert_eq!(store.lines(false)[0].text, "other");
        assert_eq!(store.lines(true).len(), 3);
    }
}
