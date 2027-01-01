//! Reads which texts and buttons are on the device's screen, and where. This
//! lets a terminal assistant tap the right place without guessing.

use crate::adb::Adb;
use crate::error::{Context, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub text: String,
    /// The middle of it, in the device's own dots.
    pub x: u32,
    pub y: u32,
    pub can_tap: bool,
}

pub async fn read(adb: &Adb, serial: &str) -> Result<Vec<Item>> {
    const FILE: &str = "/data/local/tmp/droiddock-view.xml";
    let command = format!("uiautomator dump {FILE} >/dev/null 2>&1; cat {FILE}; rm -f {FILE}");
    // While a screen opens, Android has nothing to show for a moment.
    for _ in 0..4 {
        if let Ok(items) = parse(&adb.shell(serial, &command).await?.text()) {
            return Ok(items);
        }
        tokio::time::sleep(std::time::Duration::from_millis(700)).await;
    }
    parse(&adb.shell(serial, &command).await?.text())
}

fn parse(xml: &str) -> Result<Vec<Item>> {
    const UNREADABLE: &str = "The screen could not be read right now. Try again, or take a screenshot";
    let doc = roxmltree::Document::parse(xml.trim()).context(UNREADABLE)?;
    Ok(doc.descendants().filter(|n| n.has_tag_name("node")).filter_map(item).collect())
}

fn item(node: roxmltree::Node) -> Option<Item> {
    let text = ["text", "content-desc"].iter().filter_map(|a| node.attribute(*a)).find(|t| !t.trim().is_empty())?;
    // Written as [left,top][right,bottom].
    let numbers: Vec<u32> = node.attribute("bounds")?.split(['[', ']', ',']).filter_map(|n| n.parse().ok()).collect();
    let [left, top, right, bottom] = numbers[..] else { return None };
    let can_tap = node.ancestors().take(3).any(|n| n.attribute("clickable") == Some("true"));
    Some(Item { text: text.replace('\n', " "), x: (left + right) / 2, y: (top + bottom) / 2, can_tap })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_texts_and_where_to_tap() {
        let xml = r#"<?xml version='1.0' encoding='UTF-8'?><hierarchy rotation="0">
            <node text="" content-desc="" clickable="true" bounds="[0,0][1080,200]"><node text="Add item" content-desc="" clickable="false" bounds="[100,50][300,150]"/></node>
            <node text="" content-desc="Menu" clickable="false" bounds="[900,0][1000,100]"/></hierarchy>"#;
        let items = parse(xml).unwrap();
        assert_eq!(items[0], Item { text: "Add item".into(), x: 200, y: 100, can_tap: true });
        assert_eq!((items[1].text.as_str(), items[1].can_tap), ("Menu", false));
        assert!(parse("ERROR: could not get idle state.").is_err());
    }
}
