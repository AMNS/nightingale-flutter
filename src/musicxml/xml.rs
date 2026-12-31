//! A small XML tree, to build a MusicXML file with and to read one into.

use quick_xml::events::{BytesStart, Event};
use std::borrow::Cow;

/// An element with its attributes, and either text or other elements in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct El {
    name: Cow<'static, str>,
    attrs: Vec<(Cow<'static, str>, String)>,
    text: String,
    inside: Vec<El>,
}

pub(crate) fn el(name: &'static str) -> El {
    El {
        name: name.into(),
        attrs: Vec::new(),
        text: String::new(),
        inside: Vec::new(),
    }
}

/// An element with only text in it
pub(crate) fn text(name: &'static str, value: impl ToString) -> El {
    let mut new = el(name);
    new.text = value.to_string();
    new
}

impl El {
    pub(crate) fn attr(mut self, name: &'static str, value: impl ToString) -> Self {
        self.attrs.push((name.into(), value.to_string()));
        self
    }

    pub(crate) fn with(mut self, inside: impl IntoIterator<Item = El>) -> Self {
        self.inside.extend(inside);
        self
    }

    pub(crate) fn push(&mut self, inside: El) {
        self.inside.push(inside);
    }

    /// Another with its name and attributes, and nothing in it
    pub(crate) fn like(&self) -> El {
        El {
            text: String::new(),
            inside: Vec::new(),
            ..self.clone()
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.inside.is_empty() && self.text.is_empty()
    }

    pub(crate) fn is(&self, name: &str) -> bool {
        self.name == name
    }

    pub(crate) fn get(&self, attr: &str) -> Option<&str> {
        let found = self.attrs.iter().find(|(name, _)| *name == attr);
        found.map(|(_, value)| &**value)
    }

    /// Those of this name directly in it
    pub(crate) fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a El> {
        self.inside.iter().filter(move |e| e.name == name)
    }

    /// The first of this name directly in it
    pub(crate) fn first(&self, name: &str) -> Option<&El> {
        self.inside.iter().find(|e| e.name == name)
    }

    pub(crate) fn has(&self, name: &str) -> bool {
        self.first(name).is_some()
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    /// The text of the first of this name directly in it
    pub(crate) fn text_of(&self, name: &str) -> Option<&str> {
        self.inside
            .iter()
            .find(|e| e.name == name)
            .map(|e| &*e.text)
    }

    pub(crate) fn inside(&self) -> &[El] {
        &self.inside
    }

    /// Those of this name anywhere in it
    #[cfg(test)]
    pub(crate) fn find<'a>(&'a self, name: &str, found: &mut Vec<&'a El>) {
        for e in &self.inside {
            if e.name == name {
                found.push(e);
            }
            e.find(name, found);
        }
    }

    /// Write it, `depth` levels deep.
    pub(crate) fn write(&self, out: &mut String, depth: usize) {
        let indent = "  ".repeat(depth);
        out.push_str(&indent);
        out.push('<');
        out.push_str(&self.name);
        for (name, value) in &self.attrs {
            out.push_str(&format!(" {name}=\""));
            escape(value, out);
            out.push('"');
        }
        if self.is_empty() {
            out.push_str("/>\n");
            return;
        }
        out.push('>');
        if self.inside.is_empty() {
            escape(&self.text, out);
        } else {
            out.push('\n');
            self.inside.iter().for_each(|e| e.write(out, depth + 1));
            out.push_str(&indent);
        }
        out.push_str(&format!("</{}>\n", self.name));
    }
}

/// Maximum element nesting depth, preventing stack overflow on recursive `Drop` or `write`.
const MAX_DEPTH: usize = 256;

/// Read a tree. Comments and whitespace between elements are left out.
pub(crate) fn parse(xml: &str) -> Result<El, String> {
    let mut reader = quick_xml::Reader::from_str(xml);
    // Files by hand can have a wrong end here and there.
    reader.config_mut().check_end_names = false;
    let mut open: Vec<El> = vec![el("")];
    let start = |e: &BytesStart| {
        let string = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        let attrs = e.attributes().flatten().map(|a| {
            let raw = string(&a.value);
            let value = quick_xml::escape::unescape(&raw).map(Cow::into_owned);
            (string(a.key.as_ref()).into(), value.unwrap_or(raw))
        });
        El {
            attrs: attrs.collect(),
            ..El {
                name: string(e.name().as_ref()).into(),
                attrs: Vec::new(),
                text: String::new(),
                inside: Vec::new(),
            }
        }
    };
    loop {
        let top = open.len() - 1;
        match reader.read_event().map_err(|e| e.to_string())? {
            Event::Start(e) => {
                if open.len() > MAX_DEPTH {
                    return Err(format!("XML nesting exceeds maximum depth ({MAX_DEPTH})."));
                }
                open.push(start(&e));
            }
            Event::Empty(e) => open[top].inside.push(start(&e)),
            Event::End(_) => {
                if let Some(done) = open.pop_if(|_| top > 0) {
                    open[top - 1].inside.push(done);
                }
            }
            Event::Text(t) => {
                let raw = String::from_utf8_lossy(&t).into_owned();
                let text = quick_xml::escape::unescape(&raw).map(Cow::into_owned);
                open[top].text.push_str(&text.unwrap_or(raw));
            }
            Event::CData(t) => open[top].text.push_str(&String::from_utf8_lossy(&t)),
            Event::Eof => break,
            _ => {}
        }
    }
    let root = open.swap_remove(0).inside.into_iter().next();
    root.ok_or_else(|| "There is nothing in it.".into())
}

/// Also leaves out what XML can't have in it at all, such as OG's delimiters in chord symbols.
fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\r' => out.push('\n'),
            c if c.is_control() && c != '\n' && c != '\t' => {}
            '\u{fffe}' | '\u{ffff}' => {}
            c => out.push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_it_writes() {
        let tree = el("a")
            .attr("b", "\"1\" & 2")
            .with([el("c"), text("d", "x < y & z")]);
        let mut out = String::from("<?xml version=\"1.0\"?><!DOCTYPE a><!-- no -->");
        tree.write(&mut out, 0);
        let read = parse(&out).unwrap();
        assert_eq!(read.get("b"), Some("\"1\" & 2"));
        assert!(read.has("c") && read.text_of("d") == Some("x < y & z"));
        assert!(parse("").is_err() && parse("no").is_err());
    }

    #[test]
    fn writes_elements_and_escapes_text() {
        let tree = el("a")
            .attr("b", "\"1\"")
            .with([el("c"), text("d", "x < y & z\u{7f}\r2")]);
        let mut out = String::new();
        tree.write(&mut out, 0);
        assert_eq!(
            out,
            "<a b=\"&quot;1&quot;\">\n  <c/>\n  <d>x &lt; y &amp; z\n2</d>\n</a>\n"
        );
    }

    #[test]
    fn rejects_excessive_nesting_depth() {
        let depth = MAX_DEPTH + 1;
        let xml = format!("{}{}", "<a>".repeat(depth), "</a>".repeat(depth));
        let err = parse(&xml).unwrap_err();
        assert!(err.contains("maximum depth"), "unexpected error: {err}");
    }
}
