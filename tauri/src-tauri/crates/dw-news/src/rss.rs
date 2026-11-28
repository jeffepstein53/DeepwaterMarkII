//! A forgiving XML reader for RSS / Atom feeds: the items as small element trees (QXmlStreamReader's walk in the Qt
//! app). Text of an element = every text and CDATA inside it, child elements included (readElementText with
//! IncludeChildElements).
use quick_xml::events::Event as X;
use quick_xml::Reader;

#[derive(Clone, Debug, Default)]
pub struct Node {
    /// Local name ("title", "content").
    pub name: String,
    /// Qualified name ("content:encoded", "dc:date").
    pub qname: String,
    pub attrs: Vec<(String, String)>,
    pub text: String,
    pub children: Vec<Node>,
}
impl Node {
    pub fn attr(&self, k: &str) -> Option<&str> {
        self.attrs.iter().find(|(a, _)| a == k || a.rsplit(':').next() == Some(k)).map(|(_, v)| v.as_str())
    }
    pub fn prefix(&self) -> &str {
        self.qname.split_once(':').map(|x| x.0).unwrap_or("")
    }
}

fn local(q: &[u8]) -> String {
    let s = String::from_utf8_lossy(q);
    s.rsplit(':').next().unwrap_or("").to_string()
}

/// The `<item>` / `<entry>` elements of a feed, in document order; Err(text) when nothing could be read.
pub fn items(body: &[u8]) -> Result<Vec<Node>, String> {
    let mut r = Reader::from_reader(body);
    r.config_mut().check_end_names = false;
    r.config_mut().trim_text(false);
    let mut out = vec![];
    let mut stack: Vec<Node> = vec![];
    let mut in_item = false;
    let mut buf = vec![];
    let mut error = String::new();
    loop {
        match r.read_event_into(&mut buf) {
            Ok(X::Start(e)) => {
                let q = String::from_utf8_lossy(e.name().as_ref()).to_string();
                let n = local(e.name().as_ref());
                if !in_item && (n == "item" || n == "entry") {
                    in_item = true;
                    stack.clear();
                }
                if in_item {
                    let attrs = e
                        .attributes()
                        .flatten()
                        .map(|a| (String::from_utf8_lossy(a.key.as_ref()).to_string(), a.unescape_value().map(|v| v.to_string()).unwrap_or_default()))
                        .collect();
                    stack.push(Node { name: n, qname: q, attrs, ..Default::default() });
                }
            }
            Ok(X::Empty(e)) => {
                if in_item {
                    let attrs = e
                        .attributes()
                        .flatten()
                        .map(|a| (String::from_utf8_lossy(a.key.as_ref()).to_string(), a.unescape_value().map(|v| v.to_string()).unwrap_or_default()))
                        .collect();
                    let node = Node { name: local(e.name().as_ref()), qname: String::from_utf8_lossy(e.name().as_ref()).to_string(), attrs, ..Default::default() };
                    if let Some(p) = stack.last_mut() {
                        p.children.push(node);
                    }
                }
            }
            Ok(X::Text(t)) => {
                if let Some(p) = stack.last_mut() {
                    let s = t.unescape().map(|x| x.to_string()).unwrap_or_else(|_| String::from_utf8_lossy(&t).to_string());
                    p.text.push_str(&s);
                }
            }
            Ok(X::CData(t)) => {
                if let Some(p) = stack.last_mut() {
                    p.text.push_str(&String::from_utf8_lossy(&t));
                }
            }
            Ok(X::End(_)) => {
                if let Some(n) = stack.pop() {
                    match stack.last_mut() {
                        Some(p) => {
                            p.text.push_str(&n.text);
                            p.children.push(n);
                        }
                        None => {
                            out.push(n);
                            in_item = false;
                        }
                    }
                }
            }
            Ok(X::Eof) => break,
            Err(e) => {
                error = e.to_string();
                break;
            }
            _ => {}
        }
        buf.clear();
    }
    if out.is_empty() && !error.is_empty() {
        return Err(format!("unreadable feed: {error}"));
    }
    Ok(out)
}
