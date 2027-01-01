//! Pairs a phone by QR code. The code holds a made-up name and password. The
//! phone scans it and announces that name on the Wi-Fi, and then DroidDock
//! pairs with it using the password.

use std::time::Duration;

use mdns_sd::{ServiceDaemon, ServiceEvent};
use qrcode::render::svg;
use qrcode::{EcLevel, QrCode};
use rand::distr::{Alphanumeric, SampleString};
use tokio::sync::mpsc;
use tokio::time::{interval, sleep};

use crate::adb::Adb;
use crate::error::{Context, Error, Result};

pub const PAIRING: &str = "_adb-tls-pairing._tcp";
pub const CONNECTING: &str = "_adb-tls-connect._tcp";

/// One QR code. It is made fresh each time and used once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingCode {
    name: String,
    password: String,
}

impl PairingCode {
    pub fn new() -> Self {
        let mut rng = rand::rng();
        PairingCode {
            name: format!("droiddock-{}", Alphanumeric.sample_string(&mut rng, 10)),
            password: Alphanumeric.sample_string(&mut rng, 12),
        }
    }

    /// What the phone's camera reads.
    pub fn content(&self) -> String {
        format!("WIFI:T:ADB;S:{};P:{};;", self.name, self.password)
    }

    /// The code as a picture, black on white so that any camera reads it.
    pub fn svg(&self) -> Result<String> {
        let code =
            QrCode::with_error_correction_level(self.content(), EcLevel::M).context("The QR code could not be made")?;
        Ok(code.render::<svg::Color>().min_dimensions(236, 236).quiet_zone(true).build())
    }
}

impl Default for PairingCode {
    fn default() -> Self {
        Self::new()
    }
}

/// A phone that announces itself on the Wi-Fi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Announcement {
    pub name: String,
    pub address: String,
}

/// Listens for phones of one kind: ready to pair, or ready to connect.
/// DroidDock listens by itself and also asks adb, since either can miss one.
pub fn listen(adb: Adb, kind: &'static str) -> mpsc::Receiver<Announcement> {
    let (sender, receiver) = mpsc::channel(16);
    tokio::spawn(async move {
        tokio::select! {
            _ = listen_directly(kind, sender.clone()) => {}
            _ = ask_adb(adb, kind, sender.clone()) => {}
            _ = sender.closed() => {}
        }
    });
    receiver
}

async fn listen_directly(kind: &str, sender: mpsc::Sender<Announcement>) {
    if let Ok(daemon) = ServiceDaemon::new() {
        if let Ok(events) = daemon.browse(&format!("{kind}.local.")) {
            while let Ok(event) = events.recv_async().await {
                let ServiceEvent::ServiceResolved(service) = event else { continue };
                let name = service.get_fullname().split(&format!(".{kind}")).next().unwrap_or_default().to_string();
                let Some(ip) = service.get_addresses_v4().into_iter().next() else { continue };
                let address = format!("{ip}:{}", service.get_port());
                if sender.send(Announcement { name, address }).await.is_err() {
                    break;
                }
            }
        }
        daemon.shutdown().ok();
    }
    // Without its own way to listen, adb's answers still count.
    std::future::pending::<()>().await;
}

async fn ask_adb(adb: Adb, kind: &str, sender: mpsc::Sender<Announcement>) {
    // While pairing somebody is waiting. Otherwise there is no hurry.
    let pause = if kind == PAIRING { Duration::from_secs(1) } else { Duration::from_secs(10) };
    let mut clock = interval(pause);
    loop {
        clock.tick().await;
        for service in adb.mdns_services().await.unwrap_or_default() {
            if service.kind == kind {
                let found = Announcement { name: service.name, address: service.address };
                if sender.send(found).await.is_err() {
                    return;
                }
            }
        }
    }
}

/// Waits for the phone that scanned this code, and pairs with it. Returns the
/// phone's lasting name on the Wi-Fi and the address it was at.
pub async fn pair(adb: &Adb, code: &PairingCode) -> Result<(Option<String>, String)> {
    let mut phones = listen(adb.clone(), PAIRING);
    loop {
        let phone = phones.recv().await.context("Listening on the Wi-Fi stopped. Make a new code and try again")?;
        if phone.name == code.name {
            let name = adb.pair(&phone.address, &code.password).await?;
            return Ok((name, phone.address));
        }
    }
}

/// Connects to a phone that was just paired, once it announces itself.
pub async fn connect_after_pairing(adb: &Adb, wireless_name: Option<&str>, paired_at: &str) -> Result<()> {
    let ip = paired_at.rsplit_once(':').map_or(paired_at, |(ip, _)| ip);
    let mut phones = listen(adb.clone(), CONNECTING);
    let find = async {
        while let Some(phone) = phones.recv().await {
            let same_name = wireless_name.is_some_and(|n| n == phone.name);
            let same_place = phone.address.rsplit_once(':').is_some_and(|(i, _)| i == ip);
            if (same_name || same_place) && adb.connect_wireless(&phone.address).await.is_ok() {
                return true;
            }
        }
        false
    };
    tokio::select! {
        true = find => Ok(()),
        _ = sleep(Duration::from_secs(20)) => Err(Error::new(
            "The phone is paired but has not connected. Switch wireless debugging off and on again on the phone",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_is_new() {
        let (a, b) = (PairingCode::new(), PairingCode::new());
        assert_ne!(a, b);
        let text = a.content();
        assert!(text.starts_with("WIFI:T:ADB;S:droiddock-") && text.ends_with(";;"), "{text}");
        assert_eq!(text.matches(';').count(), 4, "no stray separators in the name or password");
    }

    #[test]
    fn draws_the_code() {
        let svg = PairingCode::new().svg().unwrap();
        assert!(svg.contains("<svg") && svg.contains("#000"));
    }
}
