use super::*;

#[derive(Default, Clone)]
pub(super) struct Paragraph {
    stops: std::collections::BTreeMap<i32, (&'static str, bool)>,
    before: Option<i32>,
    after: Option<i32>,
    line: Option<i32>,
    fixed: bool,
    left: i32,
    right: i32,
    first: i32,
    chars: bool,
    pub word_metrics: bool,
    pub word_cjk: bool,
    pub sticky: bool,
    pub heavy: bool,
}
fn int(n: Node, k: &str) -> Option<i32> {
    attr(n, k)?.parse().ok()
}
fn pt(v: i32) -> String {
    format!("{}pt", v as f64 / 20.)
}
impl Paragraph {
    pub(super) fn list_origin(
        &mut self,
        indent: Option<u32>,
        hanging: Option<u32>,
        props: Option<Node>,
    ) {
        let Some(indent) = indent else { return };
        let direct = props.and_then(|n| child(n, "ind"));
        // A paragraph style can override both offsets of its numbering level.
        let styled = self.first < 0 && !self.chars;
        let left = direct
            .and_then(|n| number(n, "start").or_else(|| number(n, "left")))
            .or_else(|| styled.then_some(self.left).and_then(|v| v.try_into().ok()))
            .unwrap_or(indent);
        let hanging = direct
            .and_then(|n| number(n, "hanging"))
            .or_else(|| styled.then(|| self.first.unsigned_abs()))
            .or(hanging)
            .unwrap_or(360);
        self.left = i32::try_from(left.saturating_sub(hanging)).unwrap_or(i32::MAX);
        self.first = 0;
        self.chars = false;
    }
    pub(super) fn contextual(&mut self, prev: bool, next: bool) {
        if prev {
            self.before = Some(0);
        }
        if next {
            self.after = Some(0);
        }
    }
    pub(super) fn apply(&mut self, n: Node) {
        if is(n, "tabs") {
            for tab in n.children().filter(|x| is(*x, "tab")) {
                let Some(pos) = int(tab, "pos") else { continue };
                let factor = match attr(tab, "val") {
                    Some("clear") => {
                        self.stops.remove(&pos);
                        continue;
                    }
                    Some("right" | "end") => "1",
                    Some("center") => "0.5",
                    _ => "0",
                };
                self.stops
                    .insert(pos, (factor, attr(tab, "leader") == Some("dot")));
            }
        } else if is(n, "spacing") {
            self.before = int(n, "before").or(self.before);
            self.after = int(n, "after").or(self.after);
            self.line = int(n, "line").or(self.line);
            if let Some(rule) = attr(n, "lineRule") {
                self.fixed = rule != "auto";
            }
        } else {
            self.left = int(n, "start")
                .or_else(|| int(n, "left"))
                .unwrap_or(self.left);
            self.right = int(n, "end")
                .or_else(|| int(n, "right"))
                .unwrap_or(self.right);
            for (k, negative, chars) in [
                ("firstLine", false, false),
                ("hanging", true, false),
                ("firstLineChars", false, true),
                ("hangingChars", true, true),
            ] {
                if let Some(v) = int(n, k) {
                    self.first = if negative { v.saturating_neg() } else { v };
                    self.chars = chars;
                }
            }
        }
    }
    pub(super) fn tabs(&mut self, s: &str, step: u32) -> String {
        let start = self
            .left
            .saturating_add(if self.chars { 0 } else { self.first });
        let mut stops = self.stops.clone();
        if start < self.left {
            stops.entry(self.left).or_insert(("0", false));
        }
        self.first = 0;
        self.left = 0;
        let slots = stops
            .iter()
            .map(|(pos, (factor, dots))| format!("({}, {factor}, {dots}),", pt(*pos)))
            .collect::<String>();
        let fields = s
            .split('\0')
            .map(|s| format!("[{s}]"))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "#word-tabs({}pt, {}, ({slots}), {fields})",
            step as f64 / 20.,
            pt(start)
        )
    }
    pub(super) fn wrap(
        &self,
        mut s: String,
        size: u32,
        first: bool,
        in_cell: bool,
        cjk: bool,
    ) -> String {
        if s.contains("#pagebreak(") {
            return s;
        }
        let mut args = vec![];
        if let Some(v) = self.before {
            args.push(format!("above: {}", pt(v)));
        }
        if let Some(v) = self.after {
            args.push(format!("below: {}", pt(v)));
        }
        let mut par = vec![];
        if self.first != 0 {
            let v = self.first.saturating_abs();
            let length = if self.chars {
                format!("{}em", v as f64 / 100.)
            } else {
                pt(v)
            };
            if self.first < 0 {
                par.push(format!("hanging-indent: {length}"));
            } else {
                par.push(format!("first-line-indent: (amount: {length}, all: true)"));
            }
        }
        // Word measures baselines. Estimate the CJK line box in em and subtract
        // the text height before assigning the remaining gap to Typst leading.
        let mut gap = 0.;
        let height = if self.word_metrics { 1.22 } else { 0.73 };
        if let Some(line) = self.line.filter(|v| *v > 0) {
            let em = size as f64 / 2.;
            let leading = if self.fixed {
                gap =
                    (line as f64 / 20. - em * if self.word_metrics { height } else { 0.7 }).max(0.);
                format!("{gap:.3}pt")
            } else {
                let single = if self.word_metrics && self.heavy {
                    1.41
                } else if self.word_metrics {
                    height
                } else if !cjk {
                    1.17
                } else if self.word_cjk || (in_cell && line == 240) {
                    1.34
                } else {
                    1.65
                };
                let relative = (line as f64 / 240. * single - height).max(0.);
                gap = relative * em;
                format!("{relative:.3}em")
            };
            par.push(format!("leading: {leading}"));
        }
        // Half the gap belongs at each edge, even for single-line paragraphs.
        let top = gap / 2.
            + if first {
                self.before.unwrap_or(0) as f64 / 20.
            } else {
                0.
            };
        let bottom = gap / 2.
            + if in_cell {
                self.after.unwrap_or(0) as f64 / 20.
            } else {
                0.
            };
        if self.left != 0 || self.right != 0 || top != 0. || bottom != 0. {
            args.push(format!(
                "inset: (left: {}, right: {}, top: {top:.3}pt, bottom: {bottom:.3}pt)",
                pt(self.left),
                pt(self.right)
            ));
        }
        if !par.is_empty() {
            s = format!("#[#set par({})\n{s}#parbreak()]", par.join(", "));
        }
        if self.sticky && args.is_empty() {
            return format!("#block(sticky: true)[{s}]");
        }
        if self.sticky {
            args.push("sticky: true".into());
        }
        if !args.is_empty() {
            s = format!("#block(width: 100%, {})[{s}]", args.join(", "));
        }
        s
    }
}

pub(super) fn relationships(doc: &Document) -> HashMap<String, String> {
    doc.root_element()
        .children()
        .filter_map(|n| Some((attr(n, "Id")?.into(), attr(n, "Target")?.into())))
        .collect()
}

impl<R: Read + Seek> Renderer<'_, '_, R> {
    pub(super) fn part_blocks(&mut self, path: &str, note: Option<bool>) -> Result<Option<String>> {
        if self.in_part || !path.starts_with("word/") || path.contains("..") {
            return Ok(None);
        }
        let xml = self.package.xml(path)?;
        let doc = Document::parse(&xml)?;
        let root = doc.root_element();
        if is(root, "empty") {
            return Ok(None);
        }
        check_depth(root)?;
        let (dir, file) = path.rsplit_once('/').unwrap();
        let rels = self.package.xml(&format!("{dir}/_rels/{file}.rels"))?;
        let saved = std::mem::replace(&mut self.rels, relationships(&Document::parse(&rels)?));
        let counters = std::mem::take(&mut self.counters);
        self.in_part = true;
        self.running_part = note.is_none();
        let content = if let Some(end) = note {
            for item in root.children().filter(Node::is_element) {
                if attr(item, "type").is_some_and(|v| v != "normal") {
                    continue;
                }
                if let Some(id) = attr(item, "id") {
                    let body = self.blocks(item)?;
                    self.notes.insert((end, id.to_owned()), body);
                }
            }
            Ok(String::new())
        } else {
            self.blocks(root)
        };
        self.in_part = false;
        self.running_part = false;
        self.counters = counters;
        self.rels = saved;
        content.map(Some)
    }
    pub(super) fn note(&mut self, n: Node) -> Result<String> {
        let end = is(n, "endnoteReference");
        if !self.in_part
            && let Some(id) = attr(n, "id")
            && let Some(content) = self.notes.get(&(end, id.to_owned()))
        {
            if end {
                let index = self.endnotes.len() + 1;
                let mark = format!("#numbering(\"{}\", {index})", self.end_format);
                self.endnotes.push(format!("{mark}{content}"));
                return Ok(format!("#super[{mark}]"));
            }
            return Ok(format!("#footnote[{content}]"));
        }
        self.out.warnings.push("找不到脚注或尾注内容".into());
        Ok("【缺失注释】".into())
    }
    pub(super) fn sections(&mut self, body: Node) -> Result<String> {
        let mut output = String::new();
        let mut running = HashMap::new();
        let mut previous = vec![];
        let mut index = 0;
        let mut pending = vec![];
        for n in body
            .children()
            .filter(Node::is_element)
            .map(Some)
            .chain([None])
        {
            let section = match n {
                Some(n) if is(n, "sectPr") => Some(n),
                Some(n) => {
                    pending.push(n);
                    let Some(sec) = child(n, "pPr").and_then(|p| child(p, "sectPr")) else {
                        continue;
                    };
                    Some(sec)
                }
                None if pending.is_empty() => break,
                None => None,
            };
            index += 1;
            let mut args = page(section);
            let continuous = section.and_then(|n| val(n, "type")) == Some("continuous");
            let title = section
                .and_then(|n| child(n, "titlePg"))
                .is_some_and(enabled);
            self.end_format = match section
                .and_then(|n| child(n, "endnotePr"))
                .and_then(|n| val(n, "numFmt"))
            {
                Some("decimal") => "1",
                Some("upperRoman") => "I",
                Some("lowerLetter") => "a",
                Some("upperLetter") => "A",
                _ => "i",
            };
            if let Some(sec) = section {
                if index > 1
                    && let Some(kind @ ("oddPage" | "evenPage")) = val(sec, "type")
                {
                    if self.word_layout {
                        let target = if kind == "oddPage" { "odd" } else { "even" };
                        output.push_str(&format!("#pagebreak(to: \"{target}\")\n"));
                    } else {
                        self.out
                            .warnings
                            .push("奇偶分节按普通分页处理，可用 --word-layout 保留奇偶页".into());
                    }
                }
                for reference in sec
                    .children()
                    .filter(|n| is(*n, "headerReference") || is(*n, "footerReference"))
                {
                    let kind = if is(reference, "headerReference") {
                        "header"
                    } else {
                        "footer"
                    };
                    let variant = attr(reference, "type").unwrap_or("default");
                    let target = attr(reference, "id")
                        .and_then(|id| self.rels.get(id))
                        .cloned()
                        .unwrap_or_default();
                    let path = if let Some(relative) = target.strip_prefix('/') {
                        relative.to_owned()
                    } else {
                        format!("word/{target}")
                    };
                    if let Some(text) = self.part_blocks(&path, None)? {
                        running.insert((kind, variant), text);
                    } else {
                        running.remove(&(kind, variant));
                        self.out.warnings.push(format!("缺少 {kind} 部件"));
                    }
                }
            }
            let mut mark = false;
            for kind in ["header", "footer"] {
                let get = |variant| {
                    running
                        .get(&(kind, variant))
                        .map(String::as_str)
                        .unwrap_or("")
                };
                let default = get("default");
                let even = if self.even_headers {
                    get("even")
                } else {
                    default
                };
                let first = get("first");
                if default.is_empty() && even.is_empty() && (!title || first.is_empty()) {
                    continue;
                }
                let mut content = default.to_owned();
                if default != even {
                    content =
                        format!("#context if calc.even(here().page()) [{even}] else [{default}]");
                }
                if title && (first != default || first != even) {
                    mark = true;
                    content = format!(
                        "#context if here().page() == locate(<section-{index}>).page() [{first}] else [{content}]"
                    );
                }
                if let Some(offset) = section
                    .and_then(|n| child(n, "pgMar"))
                    .and_then(|m| number(m, kind))
                {
                    let (edge, property) = if kind == "header" {
                        ("top", "header-ascent")
                    } else {
                        ("bottom", "footer-descent")
                    };
                    args.push(format!("{property}: 0pt"));
                    content = format!(
                        "#align({edge})[#pad({edge}: {}pt)[{content}]]",
                        offset as f64 / 20.
                    );
                }
                args.push(format!("{kind}: [{content}]"));
            }
            if !continuous || previous != args {
                output.push_str(&format!("#set page({})\n\n", args.join(", ")));
                previous = args;
            }
            if mark {
                output.push_str(&format!("#metadata({index})<section-{index}>\n"));
            }
            self.line_grid = section
                .filter(|_| self.word_layout && self.cjk)
                .and_then(|n| child(n, "docGrid"))
                .filter(|n| matches!(attr(*n, "type"), Some("lines" | "linesAndChars")))
                .and_then(|n| number(n, "linePitch"))
                .filter(|n| (1..=32760).contains(n))
                .map(|v| v as f64 / 20.);
            let mut empty = true;
            for item in pending.drain(..) {
                let content = self.block(item)?;
                if !content.is_empty() {
                    empty = false;
                    output.push_str(&content);
                    output.push_str("\n\n");
                }
            }
            // Typst coalesces successive page settings without intervening content.
            if self.word_layout && empty && !continuous {
                output.push_str("#text(\"\u{200b}\")\n\n");
            }
        }
        Ok(output)
    }
}
