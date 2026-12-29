//! `<SystemLocks>`: MuseScore 4 records a locked system by the ids of its first and last bars.

use quick_xml::Reader;
use quick_xml::events::Event;

/// Indices of the bars after which a locked system requires a line break, for the main score.
pub(super) fn system_lock_breaks(xml: &str) -> Vec<usize> {
    if !xml.contains("<SystemLocks>") {
        return Vec::new();
    }
    let mut reader = Reader::from_str(xml);
    let mut path: Vec<String> = Vec::new();
    // Bar ids of the first staff that has bars, in order.
    let mut bars: Vec<String> = Vec::new();
    let mut first_staff_done = false;
    let mut current_id = String::new();
    let mut multi_rest = false;
    let mut locks: Vec<(String, String)> = Vec::new();
    let mut lock = (String::new(), String::new());
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) => {
                let name = event.local_name().as_ref().to_owned();
                if name == "Measure" {
                    current_id.clear();
                    multi_rest = false;
                } else if name == "multiMeasureRest" {
                    multi_rest = true;
                }
                path.push(name);
            }
            Ok(Event::Empty(event)) => {
                if event.local_name().as_ref() == "multiMeasureRest" {
                    multi_rest = true;
                }
            }
            Ok(Event::Text(text)) => {
                let value = text.as_ref().trim().to_owned();
                let mut tail = path.iter().rev().map(String::as_str);
                match (tail.next(), tail.next()) {
                    (Some("eid"), Some("Measure")) => current_id = value,
                    (Some("multiMeasureRest"), _) => multi_rest = true,
                    (Some("startMeasure"), _) => lock.0 = value,
                    (Some("endMeasure"), _) => lock.1 = value,
                    _ => {}
                }
            }
            Ok(Event::End(event)) => {
                let name = event.local_name();
                let name = name.as_ref();
                if name == "Measure" && !first_staff_done && !multi_rest {
                    bars.push(std::mem::take(&mut current_id));
                } else if name == "Staff" && !bars.is_empty() {
                    first_staff_done = true;
                } else if name == "systemLock" {
                    locks.push(std::mem::take(&mut lock));
                } else if name == "Score" {
                    break;
                }
                path.pop();
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    let index = |id: &str| bars.iter().position(|bar| !id.is_empty() && bar == id);
    let mut breaks: Vec<usize> = locks
        .iter()
        .flat_map(|(start, end)| {
            [
                index(start).and_then(|at| at.checked_sub(1)),
                index(end).filter(|&at| at + 1 < bars.len()),
            ]
        })
        .flatten()
        .collect();
    breaks.sort_unstable();
    breaks.dedup();
    breaks
}
