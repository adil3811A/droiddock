//! Runs a pretend phone and emulator, to try DroidDock without a real one:
//!
//!   cargo run -p droiddock-fake-device -- 5040 screen.h264 540x1200
//!   ANDROID_ADB_SERVER_PORT=5040 npm run tauri dev
//!
//! A tap on the phone's screen makes its app crash.

use std::time::Duration;

use droiddock_fake_device::{video::Video, FakeAdb, FakeDevice};
use tokio::time::sleep;

const PHONE: &str = "R58M-PRETEND";

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let port = arguments.first().and_then(|p| p.parse().ok()).unwrap_or(5040);
    let adb = FakeAdb::start_at(port).await?;
    // More files, such as screen.ivf after screen.h264, add more kinds of video.
    let more = arguments.iter().skip(4).filter(|a| a.ends_with(".ivf") || a.ends_with(".h264"));
    for file in arguments.get(1).into_iter().chain(more) {
        let data = std::fs::read(file)?;
        let size = arguments.get(2).and_then(|s| s.split_once('x')).unwrap_or(("540", "1200"));
        let (width, height) = (size.0.parse().unwrap_or(540), size.1.parse().unwrap_or(1200));
        let fps = arguments.get(3).and_then(|f| f.parse().ok()).unwrap_or(30);
        let mut video = match file.ends_with(".ivf") {
            true => Video::from_ivf(&data, fps),
            false => Video::from_h264(&data, width, height, fps),
        };
        video.still = arguments.iter().any(|a| a == "still");
        adb.play(video);
    }
    // "later" leaves time to open DroidDock first, which then shows the phone.
    if arguments.iter().any(|a| a == "later") {
        sleep(Duration::from_secs(20)).await;
    }
    adb.plug_in(FakeDevice::phone(PHONE, PHONE));
    adb.plug_in(FakeDevice { api: 35, android: "15".into(), ..FakeDevice::emulator(5554, "Test_phone_15") });
    println!("A pretend phone and emulator are connected on port {port}.");

    let lines = [
        ("I", "flutter ", "App started in 412 ms"),
        ("I", "flutter ", "Loaded list \"Saturday\" with 6 items"),
        ("I", "flutter ", "Item checked: Rice"),
        ("I", "flutter ", "Item checked: Toor dal"),
        ("W", "Storage ", "Slow save, took 310 ms"),
        ("E", "Network ", "Sync failed: no answer from server"),
        ("I", "Network ", "Sync finished on second try"),
        ("I", "flutter ", "Opened Add item"),
    ];
    let memory = [118, 119, 121, 120, 126, 131, 129, 134, 138, 137, 141, 140, 142];
    let cpu = [6, 9, 31, 14, 8, 7, 12, 22, 10, 8, 15, 9, 11];
    let stamp = |second: usize| format!("01-02 00:{:02}:{:02}.100", 54 + second / 60 % 5, second % 60);
    let mut clicks = 0;
    let mut step = 0;
    loop {
        let second = step * 2;
        adb.update(PHONE, |d| {
            d.memory_kb = memory[step % memory.len()] * 1024;
            d.cpu = cpu[step % cpu.len()];
        });
        let (level, tag, text) = lines[step % lines.len()];
        adb.log(PHONE, &format!("{}  4321  4350 {level} {tag}: {text}", stamp(second)));
        adb.log(PHONE, &format!("{}   900   912 D WifiHal : signal update", stamp(second)));
        let now = adb.controls().iter().filter(|b| **b == 2).count();
        if now > clicks {
            clicks = now;
            for text in [
                "FATAL EXCEPTION: main",
                "Process: com.example.shopping, PID: 4321",
                "java.lang.NumberFormatException: For input string: \"2 kg\"",
                "\tat com.example.shopping.AddItem.parseQuantity(AddItem.kt:48)",
                "\tat com.example.shopping.AddItem.save(AddItem.kt:71)",
                "\tat com.example.shopping.AddItem.onTap(AddItem.kt:112)",
            ] {
                adb.log(PHONE, &format!("{}  4321  4321 E AndroidRuntime: {text}", stamp(second + 1)));
            }
        }
        // Tests read from this file how many screens are being sent. It is put
        // there in one go, so that they never find it empty.
        if let Ok(file) = std::env::var("FAKE_STREAMS_FILE") {
            let new = format!("{file}.new");
            std::fs::write(&new, adb.streams().to_string()).and_then(|()| std::fs::rename(&new, file)).ok();
        }
        step += 1;
        sleep(Duration::from_secs(2)).await;
    }
}
