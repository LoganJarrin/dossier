//! The iCalendar content-line layer (RFC 5545 §3.1): unfolding, property
//! names and quoted parameters, and the BEGIN/END component tree.

/// Components nested deeper than this are ignored (a real feed uses three:
/// VCALENDAR > VTIMEZONE > STANDARD, or VCALENDAR > VEVENT > VALARM).
const MAX_DEPTH: usize = 8;

/// One `NAME;PARAM=V:value` line. Names and parameter keys are upper-cased;
/// parameter values have their quotes removed; the value is left raw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prop {
    pub name: String,
    pub params: Vec<(String, String)>,
    pub value: String,
}

impl Prop {
    pub fn param(&self, key: &str) -> Option<&str> {
        self.params.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
}

/// A component (`VCALENDAR`, `VEVENT`, `VTIMEZONE`, …) with its own
/// properties and its sub-components.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Component {
    pub kind: String,
    pub props: Vec<Prop>,
    pub children: Vec<Component>,
}

impl Component {
    pub fn prop(&self, name: &str) -> Option<&Prop> {
        self.props.iter().find(|p| p.name == name)
    }

    pub fn props_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Prop> + 'a {
        self.props.iter().filter(move |p| p.name == name)
    }

    pub fn value(&self, name: &str) -> &str {
        self.prop(name).map(|p| p.value.trim()).unwrap_or("")
    }

    /// Every component of `kind` at any depth below this one.
    pub fn find_all<'a>(&'a self, kind: &str, out: &mut Vec<&'a Component>) {
        for child in &self.children {
            if child.kind == kind {
                out.push(child);
            }
            child.find_all(kind, out);
        }
    }
}

/// Bytes → text, unfolding first: Google folds at 75 octets, which can split
/// a multi-byte character ("✓", "·") across lines, so decoding before
/// unfolding would turn it into replacement characters.
pub fn decode(bytes: &[u8]) -> String {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let fold = match (bytes[i], bytes.get(i + 1), bytes.get(i + 2)) {
            (b'\r', Some(b'\n'), Some(b' ' | b'\t')) => 3,
            (b'\n', Some(b' ' | b'\t'), _) => 2,
            _ => 0,
        };
        if fold > 0 {
            i += fold;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Join folded lines: a line starting with a space or tab continues the one
/// before it, minus that single whitespace character.
pub fn unfold(text: &str) -> Vec<String> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    let mut out: Vec<String> = Vec::new();
    for line in text.split('\n') {
        let continuation = line.strip_prefix(' ').or_else(|| line.strip_prefix('\t'));
        if let (Some(rest), Some(prev)) = (continuation, out.last_mut()) {
            prev.push_str(rest);
        } else if !line.trim().is_empty() {
            out.push(line.to_string());
        }
    }
    out
}

/// Split one unfolded line. Colons and semicolons inside quoted parameter
/// values (`TZID="(UTC-08:00) Pacific"`) do not end the parameter list.
pub fn parse_line(line: &str) -> Option<Prop> {
    let name_end = line.find([';', ':'])?;
    let name = line[..name_end].trim().to_ascii_uppercase();
    if name.is_empty() {
        return None;
    }
    let mut params = Vec::new();
    let mut rest = &line[name_end..];
    while let Some(after) = rest.strip_prefix(';') {
        let (param, next) = split_param(after);
        if let Some((k, v)) = param.split_once('=') {
            params.push((k.trim().to_ascii_uppercase(), v.replace('"', "").trim().to_string()));
        }
        rest = next;
    }
    let value = rest.strip_prefix(':')?;
    Some(Prop { name, params, value: value.to_string() })
}

/// One parameter up to the next unquoted `;` or `:`, and the remainder
/// starting at that delimiter.
fn split_param(s: &str) -> (&str, &str) {
    let mut quoted = false;
    for (i, c) in s.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ';' | ':' if !quoted => return (&s[..i], &s[i..]),
            _ => {}
        }
    }
    (s, "")
}

/// Parse a whole feed into a root whose children are its `VCALENDAR`s (an
/// export zip joins several). Unbalanced END lines are tolerated; a component
/// left open at the end of the text is still kept.
pub fn parse(text: &str) -> Component {
    let mut stack: Vec<Component> = vec![Component::default()];
    for line in unfold(text) {
        let Some(prop) = parse_line(&line) else { continue };
        let name = prop.name.clone();
        match name.as_str() {
            "BEGIN" => stack.push(Component { kind: prop.value.trim().to_ascii_uppercase(), ..Component::default() }),
            "END" => {
                let kind = prop.value.trim().to_ascii_uppercase();
                // Close up to the matching BEGIN, so one missing END cannot
                // swallow every later event; an END with no BEGIN is ignored.
                if let Some(at) = stack.iter().rposition(|c| c.kind == kind).filter(|at| *at > 0) {
                    while stack.len() > at {
                        close_top(&mut stack);
                    }
                }
            }
            _ => {
                if let Some(top) = stack.last_mut() {
                    top.props.push(prop);
                }
            }
        }
    }
    while stack.len() > 1 {
        close_top(&mut stack);
    }
    stack.pop().unwrap_or_default()
}

fn close_top(stack: &mut Vec<Component>) {
    let depth = stack.len();
    if let Some(done) = stack.pop() {
        if let Some(parent) = stack.last_mut() {
            if depth <= MAX_DEPTH + 1 {
                parent.children.push(done);
            }
        }
    }
}

/// Decode a TEXT value: `\,` `\;` `\\`, and `\n` as a space (titles are one line).
pub fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push(' '),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}
