//! What a connected device is: its name, its Android version and who it is,
//! so the same phone is recognised by USB and by Wi-Fi.

use crate::adb::{quote, Adb};
use crate::error::Result;
use crate::repository::android_name;

/// Android 11, the oldest version that DroidDock works with.
pub const OLDEST_API: u32 = 30;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Info {
    /// The maker's serial number. The same by USB and by Wi-Fi.
    pub hardware_id: String,
    pub name: String,
    pub android: String,
    pub api: u32,
    /// Set when this is an emulator: the name of its settings file.
    pub avd: Option<String>,
    pub booted: bool,
}

impl Info {
    pub fn is_supported(&self) -> bool {
        self.api >= OLDEST_API
    }
}

const FIELDS: [&str; 8] = [
    "ro.serialno",
    "ro.product.manufacturer",
    "ro.product.model",
    "ro.build.version.release",
    "ro.build.version.sdk",
    "ro.boot.qemu.avd_name",
    "ro.kernel.qemu.avd_name",
    "sys.boot_completed",
];

pub async fn read(adb: &Adb, serial: &str) -> Result<Info> {
    let asks: Vec<String> = FIELDS.iter().map(|f| format!("echo \"$(getprop {})\"", quote(f))).collect();
    let command = format!("{}; settings get global device_name 2>/dev/null", asks.join("; "));
    Ok(parse(&adb.shell(serial, &command).await?.text()))
}

fn parse(text: &str) -> Info {
    let mut lines = text.lines().map(str::trim);
    let mut next = || lines.next().unwrap_or_default().to_string();
    let [hardware_id, maker, model, release, sdk, avd, old_avd, booted] = FIELDS.map(|_| next());
    let own_name = next();
    let api = sdk.parse().unwrap_or(0);
    let name = match own_name.as_str() {
        "" | "null" => full_model(&maker, &model),
        _ => own_name,
    };
    Info {
        hardware_id,
        name,
        android: if api > OLDEST_API { android_name(api) } else { release },
        api,
        avd: [avd, old_avd].into_iter().find(|n| !n.is_empty()),
        booted: booted == "1",
    }
}

fn full_model(maker: &str, model: &str) -> String {
    if model.to_lowercase().starts_with(&maker.to_lowercase()) {
        return model.to_string();
    }
    let mut letters = maker.chars();
    let maker: String =
        letters.next().map(|c| c.to_uppercase().collect::<String>() + letters.as_str()).unwrap_or_default();
    format!("{maker} {model}").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_phone() {
        let info = parse("R58M123\nsamsung\nSM-A146P\n14\n34\n\n\n1\nnull\n");
        assert_eq!((info.name.as_str(), info.android.as_str()), ("Samsung SM-A146P", "14"));
        assert!(info.is_supported() && info.booted && info.avd.is_none());
        assert_eq!(parse("R\nXiaomi\nx\n13\n33\n\n\n1\nMy Redmi\n").name, "My Redmi");
    }

    #[test]
    fn reads_an_emulator() {
        let info =
            parse("EMULATOR36X1\nGoogle\nsdk_gphone64_x86_64\n16\n36\nMedium_phone_16\n\n\nsdk_gphone64_x86_64\n");
        assert_eq!(info.avd.as_deref(), Some("Medium_phone_16"));
        assert!(!info.booted);
    }

    #[test]
    fn leaves_out_phones_older_than_android_11() {
        assert!(!parse("R\nx\ny\n10\n29\n\n\n1\n\n").is_supported());
        assert!(parse("R\nx\ny\n11\n30\n\n\n1\n\n").is_supported());
    }
}
