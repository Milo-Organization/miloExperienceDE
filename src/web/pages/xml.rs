//! Reads XML, which looks like HTML but has strict rules: everything has an end, and the
//! size of letters matters.

use super::html;
use super::tree::{Atom, Attribute, Content, Element, Id, Tree, atom};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Things can be in each other this often.
const DEEPEST: usize = 500;

struct Reader<'a> {
    text: &'a str,
    /// What was not read yet.
    rest: &'a str,
}

impl<'a> Reader<'a> {
    /// Skips something if it comes next.
    fn takes(&mut self, start: &str) -> bool {
        let rest = self.rest.strip_prefix(start);
        self.rest = rest.unwrap_or(self.rest);
        rest.is_some()
    }

    /// Everything until some text, which gets skipped.
    fn until(&mut self, end: &str) -> Result<&'a str, String> {
        let found = self.rest.split_once(end);
        let (part, rest) = found.ok_or_else(|| format!("\"{end}\" is missing"))?;
        self.rest = rest;
        Ok(part)
    }

    fn skip_space(&mut self) {
        self.rest = self.rest.trim_ascii_start();
    }

    fn name(&mut self) -> Result<&'a str, String> {
        let is_end = |c: char| c.is_ascii_whitespace() || "/>=<\"'&".contains(c);
        let end = self.rest.find(is_end).unwrap_or(self.rest.len());
        let (name, rest) = self.rest.split_at(end);
        self.rest = rest;
        let is_name = !name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit());
        is_name
            .then_some(name)
            .ok_or("a name is missing".to_string())
    }

    fn line(&self) -> usize {
        let done = &self.text[..self.text.len() - self.rest.len()];
        done.matches('\n').count() + 1
    }

    /// Reads the rest of a tag. Returns whether it ends itself.
    fn attributes(&mut self, tree: &mut Tree, element: &mut Element) -> Result<bool, String> {
        loop {
            self.skip_space();
            if self.takes("/>") {
                return Ok(true);
            }
            if self.takes(">") {
                return Ok(false);
            }
            let name = tree.name(self.name()?);
            self.skip_space();
            if !self.takes("=") {
                return Err("an attribute has no value".to_string());
            }
            self.skip_space();
            let end = if self.takes("\"") {
                "\""
            } else if self.takes("'") {
                "'"
            } else {
                return Err("a value has no quotes".to_string());
            };
            let value = html::decode(self.until(end)?).into();
            element.attributes.push(Attribute { name, value });
        }
    }

    /// Skips what a document says about its own rules.
    fn skip_rules(&mut self) -> Result<(), String> {
        let is_long = self.rest.find('[') < self.rest.find('>') && self.rest.contains('[');
        if is_long {
            self.until("]")?;
        }
        self.until(">").map(|_| ())
    }

    fn read(&mut self, tree: &mut Tree, top: Id) -> Result<(), String> {
        // Those that did not end yet, with their names.
        let mut open: Vec<(Id, &str)> = Vec::new();
        let mut has_root = false;
        while !self.rest.is_empty() {
            let around = open.last().map_or(top, |last| last.0);
            if self.takes("<!--") {
                let text = self.until("-->")?.into();
                let node = tree.add(Content::Comment(text));
                tree.append(around, node);
            } else if self.takes("<![CDATA[") {
                let text = self.until("]]>")?.into();
                let node = tree.add(Content::Text(text));
                tree.append(around, node);
            } else if self.takes("<?") {
                self.until("?>")?;
            } else if self.takes("<!") {
                self.skip_rules()?;
            } else if self.takes("</") {
                let name = self.until(">")?.trim_ascii_end();
                if open.pop().is_none_or(|last| last.1 != name) {
                    return Err(format!("\"{name}\" ends, but something else is open"));
                }
            } else if self.takes("<") {
                if open.is_empty() && has_root {
                    return Err("there is more after the end".to_string());
                }
                has_root = true;
                let name = self.name()?;
                let mut element = Element::new(tree.name(name), true);
                element.spelling = spelled(tree, name);
                let is_whole = self.attributes(tree, &mut element)?;
                element.refresh();
                let node = tree.add(Content::Element(element));
                tree.append(around, node);
                if !is_whole {
                    open.push((node, name));
                }
                if open.len() > DEEPEST {
                    return Err("it is too deep".to_string());
                }
            } else {
                let end = self.rest.find('<').unwrap_or(self.rest.len());
                let (text, rest) = self.rest.split_at(end);
                self.rest = rest;
                if !open.is_empty() {
                    let node = tree.add(Content::Text(html::decode(text).into()));
                    tree.append(around, node);
                } else if !text.trim().is_empty() {
                    return Err("there is text outside of everything".to_string());
                }
            }
        }
        match open.last() {
            Some((_, name)) => Err(format!("\"{name}\" has no end")),
            None if !has_root => Err("there is nothing in it".to_string()),
            None => Ok(()),
        }
    }
}

/// The number of a name where the size of letters matters.
fn spelled(tree: &mut Tree, name: &str) -> Atom {
    let exact = atom(name);
    tree.names.entry(exact).or_insert_with(|| name.into());
    exact
}

/// Reads all of it into a fragment. Otherwise there is a problem, with its line.
pub fn read(tree: &mut Tree, text: &str) -> Result<Id, String> {
    let text = text.trim_start_matches('\u{FEFF}');
    let top = tree.add(Content::Fragment);
    let mut reader = Reader { text, rest: text };
    let result = reader.read(tree, top);
    let line = reader.line();
    result
        .map(|()| top)
        .map_err(|problem| format!("line {line}: {problem}"))
}
