//! Sets the location that apps on the device see.

use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::net::TcpStream;
use tokio::time::timeout;

use crate::adb::Adb;
use crate::error::{Context, Error, Result};

/// The first Android version with a command for this. Android 11 gets a small
/// program for as long as the location is set. Its source is in `android/`.
pub const COMMAND_API: u32 = 31;
const PROGRAM: &[u8] = include_bytes!("../android/set-location.jar");
/// Until the program has noticed that nobody listens any more.
pub const PROGRAM_ENDS: Duration = Duration::from_millis(1500);

const PATH: &str = "/data/local/tmp/droiddock-location.jar";

const NOT_ALLOWED: &str = "The phone does not allow a set location. In its Developer options, switch on \"USB debugging (Security settings)\" if it is there, and try again";

const PROVIDERS: [&str; 3] = ["gps", "network", "fused"];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    pub latitude: f64,
    pub longitude: f64,
}

impl Position {
    /// Reads "19.0760, 72.8777", as copied from a map.
    pub fn parse(text: &str) -> Result<Self> {
        const HOW: &str = "Write the latitude, a comma and the longitude, such as 19.0760, 72.8777";
        let (latitude, longitude) = text.trim().split_once([',', ' ']).context(HOW)?;
        let number = |t: &str| t.trim_matches([' ', ',']).parse::<f64>().ok().filter(|n| n.is_finite());
        let (latitude, longitude) = number(latitude).zip(number(longitude)).context(HOW)?;
        if latitude.abs() > 90.0 {
            return Err(Error::new("The latitude goes from -90 to 90"));
        }
        if longitude.abs() > 180.0 {
            return Err(Error::new("The longitude goes from -180 to 180"));
        }
        Ok(Position { latitude, longitude })
    }

    pub fn text(&self) -> String {
        format!("{:.4}, {:.4}", self.latitude, self.longitude)
    }
}

/// Makes a phone use test locations. Apps then see only those, until `clear`.
pub async fn prepare(adb: &Adb, serial: &str) -> Result<()> {
    let mut command = String::from("appops set com.android.shell android:mock_location allow; ");
    for name in PROVIDERS {
        command += &format!(
            "cmd location providers add-test-provider {name} 2>&1; cmd location providers set-test-provider-enabled {name} true 2>&1; "
        );
    }
    let answer = adb.shell(serial, &command).await?.text();
    // The network and fused sources are a bonus. Without GPS nothing works.
    if answer.contains("SecurityException") || answer.contains("Unknown command") {
        return Err(Error::new(NOT_ALLOWED));
    }
    Ok(())
}

/// Apps expect news about the location all the time, so this is repeated.
pub async fn send(adb: &Adb, serial: &str, at: Position) -> Result<()> {
    let Position { latitude, longitude } = at;
    let command: Vec<String> = PROVIDERS
        .iter()
        .map(|name| format!("cmd location providers set-test-provider-location {name} --location {latitude:.6},{longitude:.6} --accuracy 5"))
        .collect();
    let out =
        adb.shell(serial, &format!("{} 2>/dev/null; {} 2>/dev/null; {}", command[1], command[2], command[0])).await?;
    if out.code != 0 || out.text().contains("Exception") {
        return Err(Error::new("The phone did not take the location. Try Set location again"));
    }
    Ok(())
}

/// Gives the phone its real location back.
pub async fn clear(adb: &Adb, serial: &str, api: u32) -> Result<()> {
    let mut command = String::new();
    if api < COMMAND_API {
        adb.push(serial, PROGRAM, PATH, 0o644).await?;
        command =
            format!("CLASSPATH={PATH} app_process / dev.droiddock.SetLocation clear >/dev/null 2>&1; rm -f {PATH}; ");
    }
    for name in PROVIDERS {
        command += &format!("cmd location providers remove-test-provider {name} 2>/dev/null; ");
    }
    command += "appops set com.android.shell android:mock_location default; true";
    adb.shell_text(serial, &command).await.map(|_| ())
}

/// Sets the location on Android 11. It lasts as long as the answer is kept.
pub async fn hold(adb: &Adb, serial: &str, at: Position) -> Result<Held> {
    adb.push(serial, PROGRAM, PATH, 0o644).await?;
    let Position { latitude, longitude } = at;
    let command = format!(
        "appops set com.android.shell android:mock_location allow; CLASSPATH={PATH} app_process / dev.droiddock.SetLocation {latitude:.6} {longitude:.6} 2>&1"
    );
    let mut output = BufReader::new(adb.exec(serial, &command).await?);
    let mut said = String::new();
    let start = async {
        let mut line = String::new();
        while output.read_line(&mut line).await.unwrap_or(0) > 0 {
            if line.trim() == "ok" {
                return true;
            }
            said += &line;
            line.clear();
        }
        false
    };
    let works = timeout(Duration::from_secs(15), start).await.unwrap_or(false);
    adb.shell(serial, &format!("rm -f {PATH}")).await.ok();
    match works {
        true => Ok(Held(output)),
        false if said.contains("SecurityException") => Err(Error::new(NOT_ALLOWED)),
        false => Err(Error::new(format!("The phone did not take the location. Try Set location again\n{said}"))),
    }
}

/// The set location of an Android 11 phone.
pub struct Held(BufReader<TcpStream>);

impl Held {
    /// Returns when the phone stopped doing it, for example when unplugged.
    pub async fn ended(mut self) {
        let mut text = [0; 256];
        while self.0.read(&mut text).await.is_ok_and(|n| n > 0) {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_position() {
        let mumbai = Position { latitude: 19.076, longitude: 72.8777 };
        for text in ["19.0760, 72.8777", " 19.0760,72.8777 ", "19.0760 72.8777", "19.0760 , 72.8777"] {
            assert_eq!(Position::parse(text).unwrap(), mumbai, "{text}");
        }
        assert_eq!(mumbai.text(), "19.0760, 72.8777");
        assert!(Position::parse("-33.9, -151.2").is_ok());
    }

    #[test]
    fn explains_a_wrong_position() {
        assert!(Position::parse("Mumbai").unwrap_err().to_string().contains("such as 19.0760"));
        assert!(Position::parse("91, 0").unwrap_err().to_string().contains("latitude"));
        assert!(Position::parse("0, 181").unwrap_err().to_string().contains("longitude"));
        assert!(Position::parse("NaN, 1").is_err());
    }
}
