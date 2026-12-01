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

fn local(q: &str) -> String {
    q.rsplit(':').next().unwrap_or("").to_string()
}

/// An entity between texts (quick-xml reports `&amp;`, `&#39;`… on their own): the character, or the reference as
/// written when it is not one of XML's (an HTML `&nbsp;` in a feed), as the old unescape-or-raw text did.
fn entity(g: &quick_xml::events::BytesRef) -> String {
    if let Ok(Some(c)) = g.resolve_char_ref() {
        return c.to_string();
    }
    quick_xml::escape::resolve_predefined_entity(g).map(str::to_string).unwrap_or_else(|| format!("&{};", &**g))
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
                let q = AsRef::<str>::as_ref(&e.name()).to_string();
                let n = local(e.name().as_ref());
                if !in_item && (n == "item" || n == "entry") {
                    in_item = true;
                    stack.clear();
                }
                if in_item {
                    let attrs = e
                        .attributes()
                        .flatten()
                        .map(|a| (AsRef::<str>::as_ref(&a.key).to_string(), a.normalized_value(quick_xml::XmlVersion::Implicit1_0).map(|v| v.to_string()).unwrap_or_default()))
                        .collect();
                    stack.push(Node { name: n, qname: q, attrs, ..Default::default() });
                }
            }
            Ok(X::Empty(e)) => {
                if in_item {
                    let attrs = e
                        .attributes()
                        .flatten()
                        .map(|a| (AsRef::<str>::as_ref(&a.key).to_string(), a.normalized_value(quick_xml::XmlVersion::Implicit1_0).map(|v| v.to_string()).unwrap_or_default()))
                        .collect();
                    let node = Node { name: local(e.name().as_ref()), qname: AsRef::<str>::as_ref(&e.name()).to_string(), attrs, ..Default::default() };
                    if let Some(p) = stack.last_mut() {
                        p.children.push(node);
                    }
                }
            }
            Ok(X::Text(t)) => {
                if let Some(p) = stack.last_mut() {
                    p.text.push_str(&t);
                }
            }
            Ok(X::GeneralRef(g)) => {
                if let Some(p) = stack.last_mut() {
                    p.text.push_str(&entity(&g));
                }
            }
            Ok(X::CData(t)) => {
                if let Some(p) = stack.last_mut() {
                    p.text.push_str(&t);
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

#[cfg(test)]
mod tests {
    #[test]
    fn entities_in_text_and_attributes() {
        let feed = br#"<rss><channel><item><title>A &amp; B &#39;c&#x27; &lt;d&gt; &nbsp;x</title><link href="https://e.x/?a=1&amp;b=2"/><content:encoded><![CDATA[<p>raw &amp;</p>]]></content:encoded></item></channel></rss>"#;
        let items = super::items(feed).unwrap();
        assert_eq!(items.len(), 1);
        let it = &items[0];
        let child = |n: &str| it.children.iter().find(|c| c.name == n).unwrap();
        assert_eq!(child("title").text, "A & B 'c' <d> &nbsp;x");
        assert_eq!(child("link").attr("href"), Some("https://e.x/?a=1&b=2"));
        assert_eq!(child("encoded").qname, "content:encoded");
        assert_eq!(child("encoded").text, "<p>raw &amp;</p>");
    }
}
