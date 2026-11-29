//! XML allows an element without content to be written `<a/>` or `<a></a>`, and quick-xml
//! reports the two as different events. A reader whose code for an element only runs for one
//! form drops that element when a file uses the other, so readers get events through
//! [`read_event`], which reports `<a></a>` as `<a/>` for the elements the reader handles as
//! empty elements.

use quick_xml::Reader;
use quick_xml::events::Event;

/// The next event from `reader`, which reads `input`. A start tag whose name `empty_form` accepts
/// immediately followed by its end tag is returned as one [`Event::Empty`], and the end tag is
/// consumed. Only an adjacent end tag counts: `<a> </a>` stays a start, a text and an end
/// event. Other elements keep both events, because their start and end code builds structure
/// (`<measure></measure>` is still an empty measure).
pub(crate) fn read_event<'a>(
    reader: &mut Reader<&'a [u8]>,
    input: &'a [u8],
    empty_form: impl Fn(&[u8]) -> bool,
) -> quick_xml::Result<Event<'a>> {
    let event = reader.read_event()?;
    let Event::Start(start) = event else {
        return Ok(event);
    };
    if !empty_form(start.name().as_ref()) {
        return Ok(Event::Start(start));
    }
    let position = usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX);
    let closes_at_once = input
        .get(position..)
        .and_then(|rest| rest.strip_prefix(b"</"))
        .and_then(|rest| rest.strip_prefix(start.name().as_ref()))
        .is_some_and(|rest| {
            rest.iter()
                .find(|byte| !byte.is_ascii_whitespace())
                .is_some_and(|byte| *byte == b'>')
        });
    if closes_at_once {
        reader.read_event()?;
        Ok(Event::Empty(start))
    } else {
        Ok(Event::Start(start))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn events(xml: &str) -> Vec<String> {
        let mut reader = Reader::from_str(xml);
        let mut out = Vec::new();
        loop {
            match read_event(&mut reader, xml.as_bytes(), |name| {
                [&b"b"[..], b"c", b"d", b"e", b"ab"].contains(&name)
            })
            .unwrap()
            {
                Event::Eof => return out,
                Event::Start(e) => out.push(format!(
                    "start {}",
                    String::from_utf8_lossy(e.name().as_ref())
                )),
                Event::Empty(e) => out.push(format!(
                    "empty {}",
                    String::from_utf8_lossy(e.name().as_ref())
                )),
                Event::End(e) => out.push(format!(
                    "end {}",
                    String::from_utf8_lossy(e.name().as_ref())
                )),
                Event::Text(t) => out.push(format!("text {}", String::from_utf8_lossy(&t))),
                _ => {}
            }
        }
    }

    #[test]
    fn adjacent_end_tag_makes_an_empty_element() {
        assert_eq!(
            events(r#"<a><b x="1"></b><c/><d >t</d><e> </e><ab></ab ></a>"#),
            [
                "start a", "empty b", "empty c", "start d", "text t", "end d", "start e", "text  ",
                "end e", "empty ab", "end a",
            ]
        );
    }

    #[test]
    fn a_longer_end_tag_name_is_not_the_same_element() {
        // `<a></ab>` is malformed; the reader reports the mismatch instead of hiding it.
        let xml = "<r><a></ab></r>";
        let mut reader = Reader::from_str(xml);
        read_event(&mut reader, xml.as_bytes(), |name| name == b"a").unwrap();
        assert!(matches!(
            read_event(&mut reader, xml.as_bytes(), |name| name == b"a"),
            Ok(Event::Start(_))
        ));
        assert!(read_event(&mut reader, xml.as_bytes(), |name| name == b"a").is_err());
    }
}
