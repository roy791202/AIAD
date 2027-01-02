//! The part of YAML that workflows are usually written in. Everything else is an error, so
//! that nothing is read in another way than the platform reads it: no anchors, tags, folded
//! texts, quoted keys, keys that are there twice, or comments behind a value.

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Node {
    Empty,
    Text(Text),
    List(Vec<Node>),
    Map(Vec<Entry>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Text {
    pub(crate) line: usize,
    pub(crate) text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) key: String,
    pub(crate) line: usize,
    pub(crate) node: Node,
}

/// The number of the line that is not understood, from 1.
type Parsed<T> = Result<T, usize>;

pub(crate) fn parsed(text: &str) -> Parsed<Node> {
    let lines: Vec<String> = text
        .replace("\r\n", "\n")
        .split('\n')
        .map(str::to_owned)
        .collect();
    let is_odd = |c: char| (c.is_control() && c != '\t') || "\u{2028}\u{2029}\u{feff}".contains(c);
    if let Some(at) = lines.iter().position(|line| line.contains(is_odd)) {
        return Err(at + 1);
    }
    let mut reader = Reader { lines, at: 0 };
    let node = reader.node(0)?;
    match reader.next()? {
        Some(_) => Err(reader.at + 1),
        None => Ok(node),
    }
}

struct Reader {
    lines: Vec<String>,
    at: usize,
}

impl Reader {
    /// The indentation of the next line that says something, and the line.
    fn next(&mut self) -> Parsed<Option<(usize, String)>> {
        while let Some(line) = self.lines.get(self.at) {
            let content = line.trim_start_matches(' ');
            let indent = line.len() - content.len();
            if content.trim().is_empty() || content.starts_with('#') {
                self.at += 1;
            } else if content.starts_with('\t') {
                return Err(self.at + 1);
            } else {
                return Ok(Some((indent, content.trim_end().to_owned())));
            }
        }
        Ok(None)
    }

    fn node(&mut self, least: usize) -> Parsed<Node> {
        match self.next()? {
            Some((indent, line)) if indent >= least => {
                if is_item(&line) {
                    self.list(indent)
                } else {
                    self.map(indent)
                }
            }
            _ => Ok(Node::Empty),
        }
    }

    fn list(&mut self, indent: usize) -> Parsed<Node> {
        let mut nodes = Vec::new();
        while let Some((_, line)) = self.next()?.filter(|(i, l)| *i == indent && is_item(l)) {
            let rest = line[1..].trim_start();
            if rest.is_empty() || is_item(rest) {
                return Err(self.at + 1);
            }
            // The entries of a map start behind the sign of the item.
            let inner = indent + line.len() - rest.len();
            self.lines[self.at] = " ".repeat(inner) + rest;
            nodes.push(self.map(inner)?);
        }
        self.ends(indent)?;
        Ok(Node::List(nodes))
    }

    fn map(&mut self, indent: usize) -> Parsed<Node> {
        let mut entries: Vec<Entry> = Vec::new();
        while let Some((_, text)) = self.next()?.filter(|(i, l)| *i == indent && !is_item(l)) {
            let line = self.at + 1;
            let (key, rest) = key_of(&text).ok_or(line)?;
            if entries.iter().any(|entry| entry.key == key) {
                return Err(line);
            }
            let node = if rest.is_empty() {
                self.at += 1;
                self.node(indent + 1)?
            } else {
                self.value(rest, indent)?
            };
            let key = key.to_owned();
            entries.push(Entry { key, line, node });
        }
        self.ends(indent)?;
        Ok(Node::Map(entries))
    }

    /// Nothing that is further in may follow.
    fn ends(&mut self, indent: usize) -> Parsed<()> {
        match self.next()? {
            Some((i, _)) if i > indent => Err(self.at + 1),
            _ => Ok(()),
        }
    }

    fn value(&mut self, rest: &str, indent: usize) -> Parsed<Node> {
        let line = self.at + 1;
        self.at += 1;
        if rest == "|" {
            return Ok(Node::Text(self.block(indent)?));
        }
        if let Some(inner) = rest.strip_prefix('[') {
            let inner = inner.strip_suffix(']').ok_or(line)?;
            let items = inner.split(',').map(|item| scalar(item.trim(), line));
            return Ok(Node::List(items.collect::<Parsed<_>>()?));
        }
        scalar(rest, line)
    }

    /// The lines that are further in, as they are. The first one sets how far, so it may not
    /// be empty.
    fn block(&mut self, indent: usize) -> Parsed<Text> {
        let line = self.at + 1;
        let (mut text, mut depth) = (Vec::new(), None);
        while let Some(next) = self.lines.get(self.at) {
            let inner = next.len() - next.trim_start_matches(' ').len();
            let is_blank = next.trim().is_empty();
            if !is_blank && inner <= indent {
                break;
            }
            let depth = match depth {
                Some(depth) => depth,
                None if is_blank => return Err(line),
                None => *depth.insert(inner),
            };
            if !is_blank && inner < depth {
                return Err(self.at + 1);
            }
            text.push(next.get(depth..).unwrap_or_default().to_owned());
            self.at += 1;
        }
        let text = text.join("\n");
        Ok(Text { line, text })
    }
}

fn is_item(line: &str) -> bool {
    line == "-" || line.starts_with("- ")
}

/// The key of an entry, and what is behind it.
fn key_of(line: &str) -> Option<(&str, &str)> {
    let (key, rest) = line.split_once(':')?;
    let is_plain = |c: char| c.is_ascii_alphanumeric() || "_-.".contains(c);
    let is_key = !key.is_empty() && key.chars().all(is_plain);
    (is_key && (rest.is_empty() || rest.starts_with(' '))).then(|| (key, rest.trim_start()))
}

/// One value on one line, with nothing behind it.
fn scalar(text: &str, line: usize) -> Parsed<Node> {
    let quoted = |quote: char| {
        let inner = text.strip_prefix(quote)?.strip_suffix(quote)?;
        (!inner.contains([quote, '\\'])).then_some(inner)
    };
    let is_plain = !text.starts_with(|c| "'\"#&*!{}[]%@`|>?,".contains(c))
        && !text.contains(": ")
        && !text.contains(" #")
        && !text.ends_with(':');
    let plain = is_plain.then_some(text);
    let text = plain.or_else(|| quoted('\'')).or_else(|| quoted('"'));
    let text = text.ok_or(line)?.to_owned();
    Ok(Node::Text(Text { line, text }))
}
