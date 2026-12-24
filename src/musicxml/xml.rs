//! A small XML tree to build a MusicXML file with.

/// An element with its attributes, and either text or other elements in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct El {
    name: &'static str,
    attrs: Vec<(&'static str, String)>,
    text: String,
    inside: Vec<El>,
}

pub(super) fn el(name: &'static str) -> El {
    El {
        name,
        attrs: Vec::new(),
        text: String::new(),
        inside: Vec::new(),
    }
}

/// An element with only text in it
pub(super) fn text(name: &'static str, value: impl ToString) -> El {
    let mut new = el(name);
    new.text = value.to_string();
    new
}

impl El {
    pub(super) fn attr(mut self, name: &'static str, value: impl ToString) -> Self {
        self.attrs.push((name, value.to_string()));
        self
    }

    pub(super) fn with(mut self, inside: impl IntoIterator<Item = El>) -> Self {
        self.inside.extend(inside);
        self
    }

    pub(super) fn push(&mut self, inside: El) {
        self.inside.push(inside);
    }

    pub(super) fn is_empty(&self) -> bool {
        self.inside.is_empty() && self.text.is_empty()
    }

    #[cfg(test)]
    pub(super) fn is(&self, name: &str) -> bool {
        self.name == name
    }

    #[cfg(test)]
    pub(super) fn get(&self, attr: &str) -> Option<&str> {
        let found = self.attrs.iter().find(|(name, _)| *name == attr);
        found.map(|(_, value)| &**value)
    }

    /// Those of this name directly in it
    #[cfg(test)]
    pub(super) fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a El> {
        self.inside.iter().filter(move |e| e.name == name)
    }

    /// The text of the first of this name directly in it
    #[cfg(test)]
    pub(super) fn text_of(&self, name: &str) -> Option<&str> {
        self.inside
            .iter()
            .find(|e| e.name == name)
            .map(|e| &*e.text)
    }

    #[cfg(test)]
    pub(super) fn inside(&self) -> &[El] {
        &self.inside
    }

    /// Those of this name anywhere in it
    #[cfg(test)]
    pub(super) fn find<'a>(&'a self, name: &str, found: &mut Vec<&'a El>) {
        for e in &self.inside {
            if e.name == name {
                found.push(e);
            }
            e.find(name, found);
        }
    }

    /// Write it, `depth` levels deep.
    pub(super) fn write(&self, out: &mut String, depth: usize) {
        let indent = "  ".repeat(depth);
        out.push_str(&indent);
        out.push('<');
        out.push_str(self.name);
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
}
