//! Sets the location that apps on the device see.

use crate::adb::Adb;
use crate::error::{Context, Error, Result};

/// The first Android version that can do this without a helper app.
pub const OLDEST_API: u32 = 31;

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
        return Err(Error::new(
            "The phone does not allow a set location. In its Developer options, switch on \"USB debugging (Security settings)\" if it is there, and try again",
        ));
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
pub async fn clear(adb: &Adb, serial: &str) -> Result<()> {
    let mut command = String::new();
    for name in PROVIDERS {
        command += &format!("cmd location providers remove-test-provider {name} 2>/dev/null; ");
    }
    command += "appops set com.android.shell android:mock_location default; true";
    adb.shell_text(serial, &command).await.map(|_| ())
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
