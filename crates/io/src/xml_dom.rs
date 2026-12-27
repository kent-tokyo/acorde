//! A minimal bounded XML tree for the formats that are easier to read as a whole.

use crate::Error;
use quick_xml::events::Event;
use quick_xml::reader::Reader;

const MAX_ELEMENTS: usize = 4_000_000;
const MAX_DEPTH: usize = 128;

// ── Minimal bounded DOM ─────────────────────────────────────────────────────

#[derive(Debug, Default)]
pub(crate) struct Node {
    pub(crate) name: String,
    attrs: Vec<(String, String)>,
    pub(crate) text: String,
    pub(crate) children: Vec<Node>,
}

impl Node {
    pub(crate) fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|child| child.name == name)
    }

    pub(crate) fn children_named<'a>(
        &'a self,
        name: &'a str,
    ) -> impl Iterator<Item = &'a Node> + 'a {
        self.children.iter().filter(move |child| child.name == name)
    }

    pub(crate) fn path(&self, path: &str) -> Option<&Node> {
        path.split('/')
            .try_fold(self, |node, name| node.child(name))
    }

    #[cfg_attr(not(feature = "gp"), allow(dead_code))]
    pub(crate) fn text_at(&self, path: &str) -> Option<&str> {
        self.path(path).map(|node| node.text.trim())
    }

    pub(crate) fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// Parse a whole document into a tree. `label` names the format in errors; DOCTYPEs are refused.
pub(crate) fn parse(xml: &str, label: &str) -> Result<Node, Error> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut stack: Vec<Node> = vec![Node::default()];
    let mut elements = 0usize;
    let open = |event: &quick_xml::events::BytesStart<'_>| -> Result<Node, Error> {
        let mut node = Node {
            name: event.local_name().as_ref().to_string(),
            ..Node::default()
        };
        for attribute in event.attributes().flatten() {
            let value = attribute
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .map_err(|error| Error::Xml(error.to_string()))?;
            node.attrs.push((
                attribute.key.local_name().as_ref().to_string(),
                value.into_owned(),
            ));
        }
        Ok(node)
    };
    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) => {
                elements += 1;
                if elements > MAX_ELEMENTS || stack.len() > MAX_DEPTH {
                    return Err(Error::Xml(format!(
                        "{label} document is too large or too deep"
                    )));
                }
                stack.push(open(&event)?);
            }
            Ok(Event::Empty(event)) => {
                elements += 1;
                if elements > MAX_ELEMENTS {
                    return Err(Error::Xml(format!("{label} document is too large")));
                }
                let node = open(&event)?;
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(node);
                }
            }
            Ok(Event::End(_)) => {
                let node = stack
                    .pop()
                    .ok_or_else(|| Error::Xml(format!("unbalanced {label}")))?;
                match stack.last_mut() {
                    Some(parent) => parent.children.push(node),
                    None => return Err(Error::Xml(format!("unbalanced {label}"))),
                }
            }
            Ok(Event::Text(text)) => {
                if let Some(node) = stack.last_mut() {
                    node.text.push_str(text.as_ref());
                }
            }
            Ok(Event::CData(data)) => {
                if let Some(node) = stack.last_mut() {
                    node.text.push_str(data.as_ref());
                }
            }
            Ok(Event::GeneralRef(reference)) => {
                if let Some(node) = stack.last_mut() {
                    let reference = format!("&{};", reference.as_ref());
                    if let Ok(decoded) = quick_xml::escape::unescape(&reference) {
                        node.text.push_str(&decoded);
                    }
                }
            }
            Ok(Event::DocType(_)) => {
                return Err(Error::Xml(format!(
                    "DOCTYPE declarations are not allowed in {label}"
                )));
            }
            Ok(Event::Eof) => break,
            Err(error) => return Err(Error::Xml(error.to_string())),
            _ => {}
        }
    }
    let mut document = stack
        .pop()
        .filter(|_| stack.is_empty())
        .ok_or_else(|| Error::Xml(format!("unbalanced {label}")))?;
    document
        .children
        .pop()
        .ok_or_else(|| Error::Xml(format!("empty {label} document")))
}
