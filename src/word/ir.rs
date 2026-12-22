//! Paragraph IR. Text is unescaped and carries resolved formatting. Drawings,
//! equations and note references borrow their source until their own render pass.
use super::*;
pub(super) fn properties(doc: &Document) -> HashMap<String, String> {
    doc.root_element()
        .children()
        .filter(|n| is(*n, "property"))
        .filter_map(|n| {
            let name = attr(n, "name")?.to_lowercase();
            let data = n.children().find(Node::is_element)?;
            let text = data.text().unwrap_or("");
            let value = match data.tag_name().name() {
                "bool" => if matches!(text, "true" | "1") {
                    "Y"
                } else {
                    "N"
                }
                .to_owned(),
                "filetime" | "date" => {
                    let mut parts = text.split('T').next()?.split('-');
                    let year = parts.next()?.parse::<u32>().ok()?;
                    let month = parts.next()?.parse::<u32>().ok()?;
                    let day = parts.next()?.parse::<u32>().ok()?;
                    format!("{year}/{month}/{day}")
                }
                "lpwstr" | "lpstr" | "bstr" | "i2" | "i4" | "i8" | "r4" | "r8" | "decimal" => {
                    text.to_owned()
                }
                _ => return None,
            };
            Some((name, value))
        })
        .collect()
}

fn property_name(code: &str) -> Option<&str> {
    let (field, rest) = code.trim().split_once(char::is_whitespace)?;
    if !field.eq_ignore_ascii_case("DOCPROPERTY") {
        return None;
    }
    let rest = rest.trim_start();
    if let Some(quoted) = rest.strip_prefix('"') {
        Some(quoted.split_once('"')?.0)
    } else {
        rest.split_whitespace().next()
    }
}

pub(super) struct Paragraph<'a> {
    pub style: Style,
    pub items: Vec<Inline<'a>>,
}
pub(super) enum Inline<'a> {
    Text(String, Box<Style>),
    PageBreak,
    LineBreak,
    Tab(bool),
    PageNumber,
    PageCount,
    Drawing(Node<'a, 'a>),
    Equation(Node<'a, 'a>),
    Note(Node<'a, 'a>),
    Link(Option<String>, Vec<Inline<'a>>),
}

impl<R: Read + Seek> Renderer<'_, '_, R> {
    pub(super) fn parse_paragraph<'a>(&mut self, p: Node<'a, 'a>) -> Paragraph<'a> {
        let mut style = self.defaults.clone();
        style.paragraph.word_metrics = self.word_layout && !self.cjk;
        let table_style = p
            .ancestors()
            .find(|n| is(*n, "tbl"))
            .and_then(|t| child(t, "tblPr"))
            .and_then(|n| val(n, "tblStyle"));
        self.inherit(&mut style, table_style);
        let props = child(p, "pPr");
        let id = props.and_then(|n| val(n, "pStyle")).or(self.default_style);
        self.inherit(&mut style, id);
        let inherited = style.list;
        if let Some(n) = props {
            style.apply(n);
        }
        if !self.in_part
            && let (Some(name), Some(base), Some(current)) = (id, inherited, style.list)
        {
            let explicit = props
                .and_then(|n| child(n, "numPr"))
                .and_then(|n| val(n, "numId"))
                .is_some();
            if explicit {
                let group = |id| self.numbering.get(&(id, style.level)).map(|l| l.group);
                if group(base).is_some() && group(base) == group(current) {
                    self.list_overrides.insert(name.to_owned(), current);
                }
            } else if let Some(&active) = self.list_overrides.get(name) {
                style.list = Some(active);
            }
        }
        if let Some(level) = style
            .list
            .and_then(|id| self.numbering.get(&(id, style.level)))
        {
            style
                .paragraph
                .list_origin(level.indent, level.hanging, props);
        }
        if style.contextual {
            let same = |other: Node| {
                is(other, "p")
                    && child(other, "pPr")
                        .and_then(|n| val(n, "pStyle"))
                        .or(self.default_style)
                        == id
            };
            style.paragraph.contextual(
                p.prev_sibling_element().is_some_and(same),
                p.next_sibling_element().is_some_and(same),
            );
        }
        if style.heading.is_none() {
            style.heading = id
                .and_then(|s| {
                    s.to_lowercase()
                        .strip_prefix("heading")?
                        .trim()
                        .parse::<u8>()
                        .ok()
                })
                .filter(|v| (1..=9).contains(v));
        }
        style.paragraph.heavy = style.black;
        let items = self.parse_inline(p, &style);
        Paragraph { style, items }
    }
    fn parse_inline<'a>(&mut self, parent: Node<'a, 'a>, style: &Style) -> Vec<Inline<'a>> {
        use Inline::*;
        let mut items = vec![];
        let mut skip = false;
        let mut instruction = String::new();
        for n in parent.children().filter(Node::is_element) {
            if is(n, "r") || is(n, "fldSimple") {
                let field = child(n, "fldChar").and_then(|x| attr(x, "fldCharType"));
                if self.running_part && self.word_layout {
                    if field == Some("begin") {
                        instruction.clear();
                    }
                    if let Some(code) = child(n, "instrText").and_then(|x| x.text()) {
                        instruction.push_str(code);
                    }
                    let code = if field == Some("separate") {
                        Some(instruction.as_str())
                    } else {
                        attr(n, "instr")
                    };
                    if let Some(value) = code
                        .and_then(property_name)
                        .and_then(|name| self.properties.get(&name.to_lowercase()))
                    {
                        items.push(Text(value.clone(), Box::new(style.clone())));
                        skip = field == Some("separate");
                        continue;
                    }
                    if field == Some("end") {
                        instruction.clear();
                    }
                }
                if self.in_part
                    && let Some(code) =
                        attr(n, "instr").or_else(|| child(n, "instrText").and_then(|x| x.text()))
                {
                    let item = match code.split_whitespace().next() {
                        Some("PAGE") => Some(PageNumber),
                        Some("NUMPAGES") => Some(PageCount),
                        _ => None,
                    };
                    if let Some(item) = item {
                        items.push(item);
                        skip = is(n, "r");
                        continue;
                    }
                }
                if field == Some("end") {
                    skip = false;
                }
                if skip {
                    continue;
                }
            }
            match n.tag_name().name() {
                "r" => {
                    let mut run = style.clone();
                    if let Some(props) = child(n, "rPr") {
                        self.inherit(&mut run, val(props, "rStyle"));
                        run.apply(props);
                    }
                    items.extend(self.parse_inline(n, &run));
                }
                "t" => items.push(Text(n.text().unwrap_or("").into(), Box::new(style.clone()))),
                "br" if attr(n, "type") == Some("page") => items.push(PageBreak),
                "br" | "cr" => items.push(LineBreak),
                "tab" => items.push(Tab(
                    is(parent, "r") && parent.parent().is_some_and(|x| is(x, "p"))
                )),
                "softHyphen" => items.push(Text("\u{ad}".into(), Box::new(style.clone()))),
                "noBreakHyphen" => items.push(Text("‑".into(), Box::new(style.clone()))),
                "footnoteReference" | "endnoteReference" => items.push(Note(n)),
                "AlternateContent" => {
                    if let Some(branch) = n
                        .children()
                        .find(|b| {
                            is(*b, "Choice")
                                && b.descendants()
                                    .any(|x| is(x, "txbxContent") || is(x, "blip"))
                        })
                        .or_else(|| child(n, "Fallback"))
                    {
                        items.extend(self.parse_inline(branch, style));
                    } else {
                        self.out.warnings.push("未支持的兼容绘图".into());
                    }
                }
                "drawing" | "pict" => items.push(Drawing(n)),
                "hyperlink" => {
                    let url = attr(n, "id")
                        .and_then(|id| self.rels.get(id))
                        .filter(|url| {
                            ["https://", "http://", "mailto:"]
                                .iter()
                                .any(|prefix| url.starts_with(prefix))
                        })
                        .cloned();
                    items.push(Link(url, self.parse_inline(n, style)));
                }
                "ins" | "moveTo" | "smartTag" | "fldSimple" | "sdt" | "sdtContent"
                | "customXml" => items.extend(self.parse_inline(n, style)),
                "oMath" | "oMathPara" => items.push(Equation(n)),
                _ => {}
            }
        }
        items
    }
}
