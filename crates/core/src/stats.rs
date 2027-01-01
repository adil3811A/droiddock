//! Memory and processor use of the app that is open on the device.

use serde::Serialize;

use crate::adb::{quote, Adb};
use crate::error::Result;

/// One look at the running app.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sample {
    pub package: String,
    /// The app's main process first, then its helpers.
    pub pids: Vec<u32>,
    pub memory_kb: Option<u64>,
    /// Counters that only mean something next to an earlier sample.
    app_ticks: u64,
    all_ticks: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub memory_mb: Option<f64>,
    /// Share of the whole processor, from 0 to 100.
    pub cpu: Option<f64>,
}

pub async fn sample(adb: &Adb, serial: &str, pinned: Option<&str>) -> Result<Sample> {
    let text = adb.shell(serial, &script(pinned)).await?.text();
    Ok(parse(&text, pinned))
}

/// One command that gathers everything, so the device is asked only once.
fn script(pinned: Option<&str>) -> String {
    let find = match pinned {
        Some(package) => format!("p={}", quote(package)),
        None => "l=$(dumpsys activity activities 2>/dev/null | grep -m1 -E 'ResumedActivity[:=] ?ActivityRecord'); \
                 p=${l%%/*}; p=${p##* }"
            .to_string(),
    };
    format!(
        "{find}; echo \"app $p\"; [ -n \"$p\" ] || exit 0; \
         ps -A -o PID,NAME 2>/dev/null | grep -F \" $p\" | sed 's/^/process /'; \
         i=$(pidof \"$p\" | cut -d' ' -f1); [ -n \"$i\" ] || exit 0; \
         head -n1 /proc/stat; echo \"own $(cat /proc/$i/stat 2>/dev/null)\"; \
         dumpsys meminfo --local -s \"$i\" 2>/dev/null | grep -m1 TOTAL; \
         grep -E 'RssAnon|VmSwap' \"/proc/$i/status\" 2>/dev/null"
    )
}

fn parse(text: &str, pinned: Option<&str>) -> Sample {
    let mut sample = Sample { package: pinned.unwrap_or_default().into(), ..Sample::default() };
    let mut total = None;
    let mut private = 0;
    for line in text.lines().map(str::trim) {
        let mut words = line.split_whitespace();
        match words.next() {
            Some("app") => sample.package = words.next().unwrap_or_default().into(),
            Some("process") => {
                let (Some(pid), Some(name)) = (words.next().and_then(|p| p.parse().ok()), words.next()) else {
                    continue;
                };
                // `com.app:sync` is a helper of com.app, but com.app2 is not.
                if name == sample.package {
                    sample.pids.insert(0, pid);
                } else if name.strip_prefix(&sample.package).is_some_and(|rest| rest.starts_with(':')) {
                    sample.pids.push(pid);
                }
            }
            Some("cpu") => sample.all_ticks = words.take(8).filter_map(|w| w.parse::<u64>().ok()).sum(),
            Some("own") => {
                // The name stands in brackets and may hold spaces.
                let after = line.rsplit_once(')').map(|(_, r)| r).unwrap_or_default();
                let numbers: Vec<&str> = after.split_whitespace().collect();
                let at = |i: usize| numbers.get(i).and_then(|n| n.parse::<u64>().ok()).unwrap_or(0);
                sample.app_ticks = at(11) + at(12);
            }
            Some(word) if word.starts_with("TOTAL") => {
                total = words.find_map(|w| w.replace(',', "").parse().ok()).filter(|&n: &u64| n > 0);
            }
            Some("RssAnon:" | "VmSwap:") => {
                private += words.next().and_then(|n| n.parse::<u64>().ok()).unwrap_or(0);
            }
            _ => {}
        }
    }
    sample.memory_kb = total.or(Some(private).filter(|&n| n > 0));
    sample
}

/// Compares two looks at the same app.
pub fn compare(before: Option<&Sample>, now: &Sample) -> Stats {
    let same = before.filter(|b| b.pids.first() == now.pids.first() && b.package == now.package);
    let cpu = same.and_then(|b| {
        let all = now.all_ticks.checked_sub(b.all_ticks).filter(|&t| t > 0)?;
        let own = now.app_ticks.checked_sub(b.app_ticks)?;
        Some((own as f64 * 100.0 / all as f64).clamp(0.0, 100.0))
    });
    Stats { memory_mb: now.memory_kb.map(|kb| kb as f64 / 1024.0), cpu }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "app com.example.list\nprocess 4321 com.example.list\nprocess 4400 com.example.list:sync\nprocess 4500 com.example.list2\n\
        cpu  100 0 50 800 50 0 0 0 0 0\nown 4321 (My App (x)) S 1 1 0 0 -1 0 0 0 0 0 30 10 0 0 20 0\n\
        TOTAL PSS:   145,408            TOTAL RSS:   250,000\nRssAnon:   90000 kB\nVmSwap:  1000 kB\n";

    #[test]
    fn reads_one_look() {
        let sample = parse(TEXT, None);
        assert_eq!(sample.package, "com.example.list");
        assert_eq!(sample.pids, [4321, 4400]);
        assert_eq!(sample.memory_kb, Some(145_408));
        assert_eq!((sample.app_ticks, sample.all_ticks), (40, 1000));
    }

    #[test]
    fn has_a_second_way_to_know_the_memory() {
        let text = TEXT.replace("TOTAL PSS", "nothing");
        assert_eq!(parse(&text, None).memory_kb, Some(91_000));
        assert_eq!(parse("app com.x\n", None).memory_kb, None);
    }

    #[test]
    fn android_11_writes_the_total_without_a_label() {
        assert_eq!(parse(&TEXT.replace("TOTAL PSS:", "TOTAL:"), None).memory_kb, Some(145_408));
    }

    #[test]
    fn works_out_the_processor_share() {
        let before = parse(TEXT, None);
        let now = Sample { app_ticks: 65, all_ticks: 1100, ..before.clone() };
        assert_eq!(compare(Some(&before), &now), Stats { memory_mb: Some(142.0), cpu: Some(25.0) });
        assert_eq!(compare(None, &now).cpu, None);
        let restarted = Sample { pids: vec![9], ..now };
        assert_eq!(compare(Some(&before), &restarted).cpu, None, "a restarted app starts counting again");
    }

    #[test]
    fn a_pinned_app_stays_even_when_closed() {
        let sample = parse("app com.pinned\n", Some("com.pinned"));
        assert_eq!((sample.package.as_str(), sample.pids.len()), ("com.pinned", 0));
        assert!(script(Some("com.pinned")).starts_with("p='com.pinned'"));
    }
}
