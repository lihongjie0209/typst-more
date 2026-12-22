use super::*;
pub(super) struct Level {
    start: u32,
    fmt: String,
    pattern: String,
    symbol: bool,
    pub indent: Option<u32>,
    pub hanging: Option<u32>,
    pub group: u32,
}
pub(super) fn numbering(doc: &Document, styles: &Document) -> HashMap<(u32, u8), Level> {
    let root = doc.root_element();
    let defs: HashMap<_, _> = root
        .children()
        .filter(|n| is(*n, "abstractNum"))
        .filter_map(|n| Some((attr(n, "abstractNumId")?, n)))
        .collect();
    let links: HashMap<_, _> = styles
        .root_element()
        .children()
        .filter_map(|n| {
            Some((
                attr(n, "styleId")?,
                val(child(child(n, "pPr")?, "numPr")?, "numId")?,
            ))
        })
        .collect();
    let instances: HashMap<_, _> = root
        .children()
        .filter_map(|n| Some((attr(n, "numId")?, val(n, "abstractNumId")?)))
        .collect();
    let mut result = HashMap::new();
    for n in root.children().filter(|n| is(*n, "num")) {
        let Some(id) = number(n, "numId") else {
            continue;
        };
        let Some(def) = val(n, "abstractNumId").and_then(|id| defs.get(id)) else {
            continue;
        };
        let def = val(*def, "numStyleLink")
            .and_then(|name| links.get(name))
            .and_then(|num| instances.get(num))
            .and_then(|abstract_id| defs.get(abstract_id))
            .unwrap_or(def);
        for base in def.children().filter(|x| is(*x, "lvl")) {
            let i = number(base, "ilvl").unwrap_or(0).min(8) as u8;
            let over = n
                .children()
                .find(|x| is(*x, "lvlOverride") && number(*x, "ilvl") == Some(i.into()));
            let lvl = over.and_then(|x| child(x, "lvl")).unwrap_or(base);
            let start = over
                .and_then(|x| val(x, "startOverride"))
                .or_else(|| val(lvl, "start"))
                .and_then(|v| v.parse().ok())
                .unwrap_or(1);
            let pattern = val(lvl, "lvlText")
                .map(String::from)
                .unwrap_or_else(|| format!("%{}.", i + 1));
            result.insert(
                (id, i),
                Level {
                    group: number(*def, "abstractNumId").unwrap_or(id),
                    hanging: child(lvl, "pPr")
                        .and_then(|n| child(n, "ind"))
                        .and_then(|n| number(n, "hanging")),
                    indent: child(lvl, "pPr")
                        .and_then(|n| child(n, "ind"))
                        .and_then(|n| number(n, "left").or_else(|| number(n, "start"))),
                    start,
                    fmt: val(lvl, "numFmt").unwrap_or("decimal").into(),
                    pattern,
                    symbol: child(lvl, "rPr")
                        .and_then(|n| child(n, "rFonts"))
                        .and_then(|n| attr(n, "ascii"))
                        == Some("Symbol"),
                },
            );
        }
    }
    result
}

impl<R: Read + Seek> Renderer<'_, '_, R> {
    pub(super) fn list(&mut self, id: u32, i: u8, s: String) -> String {
        let key = (id, i);
        let lvl = self.numbering.get(&key);
        self.counters.retain(|(list, l), _| *list != id || *l <= i);
        let count = self
            .counters
            .entry(key)
            .or_insert_with(|| lvl.map_or(1, |l| l.start));
        let value = *count;
        *count = count.saturating_add(1);
        match lvl {
            Some(l) if self.word_layout && l.fmt == "bullet" => {
                if l.symbol && l.pattern == "\u{f0de}" && has_font("Symbol") {
                    return format!(
                        "#list(marker: [#text(font: \"Symbol\")[{}]], [{s}])",
                        l.pattern
                    );
                }
                let marker = match l.pattern.as_str() {
                    "\u{f0b7}" | "•" => "•",
                    "\u{f0a7}" => "▪",
                    "\u{f0de}" => "⇒",
                    "\u{f0a8}" => "♦",
                    other if other.chars().count() == 1 => other,
                    _ => "•",
                };
                format!("#list(marker: [{}], [{s}])", literal(marker))
            }
            Some(l) if self.word_layout && l.fmt == "none" => {
                format!("#h({}pt){s}", l.hanging.unwrap_or(0) as f64 / 20.)
            }
            Some(l) if l.fmt == "bullet" => format!("#list([{s}])"),
            Some(l) if l.fmt == "none" => s,
            Some(l) if l.pattern != format!("%{}.", i + 1) || l.fmt != "decimal" => {
                let mut text = String::new();
                let mut parts = l.pattern.split('%');
                text.push_str(&literal(parts.next().unwrap_or_default()));
                for segment in parts {
                    let Some(digit @ b'1'..=b'9') = segment.as_bytes().first().copied() else {
                        text.push_str(&literal(&format!("%{segment}")));
                        continue;
                    };
                    let j = digit - b'1';
                    let part = self.numbering.get(&(id, j));
                    let v = self
                        .counters
                        .get(&(id, j))
                        .map(|v| v.saturating_sub(1))
                        .unwrap_or_else(|| part.map_or(1, |p| p.start));
                    let fmt = match part.map_or("decimal", |p| p.fmt.as_str()) {
                        "lowerRoman" => "i",
                        "upperRoman" => "I",
                        "lowerLetter" => "a",
                        "upperLetter" => "A",
                        "decimal" => "1",
                        other => {
                            self.out
                                .warnings
                                .push(format!("编号格式 {other} 按十进制处理"));
                            "1"
                        }
                    };
                    let label = if v == 0 || v > 9999 || fmt == "1" {
                        v.to_string()
                    } else {
                        format!("#numbering(\"{fmt}\", {v})")
                    };
                    text.push_str(&label);
                    text.push_str(&literal(&segment[1..]));
                }
                if l.indent.is_none() {
                    format!(
                        "#list(marker: box(width: 36pt)[#align(left)[{text}]], body-indent: 0pt, [{s}])"
                    )
                } else {
                    format!("#list(marker: [{text}], [{s}])")
                }
            }
            Some(l) if l.indent.is_none() => format!(
                "#enum(start: {value}, numbering: n => box(width: 36pt)[#align(left)[#n.]], body-indent: 0pt, [{s}])"
            ),
            _ => format!("#enum(start: {value}, [{s}])"),
        }
    }
}

use crate::math::{FractionKind, Math};

impl Math {
    fn from_omml(n: Node) -> Option<Self> {
        let part = |k: &str| child(n, k).and_then(Self::from_omml).map(Box::new);
        Some(match n.tag_name().name() {
            "t" => Self::Atom(n.text().unwrap_or("").into()),
            "m" => {
                let rows = n
                    .children()
                    .filter(|r| is(*r, "mr"))
                    .map(|r| {
                        r.children()
                            .filter(|v| is(*v, "e"))
                            .map(Self::from_omml)
                            .collect::<Option<Vec<_>>>()
                    })
                    .collect::<Option<Vec<_>>>()?;
                if rows.is_empty() || rows[0].is_empty() {
                    return None;
                }
                Self::Matrix {
                    open: String::new(),
                    close: String::new(),
                    rows,
                }
            }
            "d" => {
                let props = child(n, "dPr");
                let prop = |k, default| props.and_then(|p| val(p, k)).unwrap_or(default).to_owned();
                let open = prop("begChr", "(");
                let close = prop("endChr", ")");
                let sep = prop("sepChr", "|");
                let mut args = n
                    .children()
                    .filter(|x| is(*x, "e"))
                    .map(Self::from_omml)
                    .collect::<Option<Vec<_>>>()?;
                if args.is_empty() {
                    return None;
                }
                if let [Self::Row(row)] = args.as_mut_slice()
                    && let [
                        Self::Matrix {
                            open: lo,
                            close: hi,
                            rows,
                        },
                    ] = row.as_mut_slice()
                    && lo.is_empty()
                    && hi.is_empty()
                    && [&open, &close].iter().all(|v| {
                        v.is_empty()
                            || v.parse()
                                .ok()
                                .and_then(|c| typst::math::Delimiter::char(c).ok())
                                .is_some()
                    })
                {
                    return Some(Self::Matrix {
                        open,
                        close,
                        rows: std::mem::take(rows),
                    });
                }
                Self::Fenced {
                    open,
                    close,
                    sep,
                    args,
                }
            }
            "func" => {
                let name = child(n, "fName")?;
                let op = if let Some(limit) = child(name, "limLow") {
                    Self::from_omml(limit)?
                } else {
                    Self::Operator(
                        name.descendants()
                            .filter(|v| is(*v, "t"))
                            .filter_map(|v| v.text())
                            .collect(),
                    )
                };
                Self::Function(Box::new(op), part("e")?)
            }
            "acc" => Self::Accent(
                child(n, "accPr")
                    .and_then(|p| val(p, "chr"))
                    .unwrap_or("̂")
                    .parse()
                    .ok()?,
                part("e")?,
            ),
            "bar" => Self::Bar(
                child(n, "barPr").and_then(|p| val(p, "pos")) == Some("top"),
                part("e")?,
            ),
            "groupChr" => match child(n, "groupChrPr")
                .and_then(|p| val(p, "chr"))
                .unwrap_or("⏟")
            {
                "→" => Self::Arrow(
                    child(n, "groupChrPr").and_then(|p| val(p, "pos")) == Some("top"),
                    part("e")?,
                ),
                "⏞" => Self::Brace(true, part("e")?),
                "⏟" => Self::Brace(false, part("e")?),
                _ => return None,
            },
            "eqArr" => Self::Array(
                n.children()
                    .filter(|c| is(*c, "e"))
                    .map(Self::from_omml)
                    .collect::<Option<_>>()?,
            ),
            "borderBox" => {
                let flag = |key| {
                    child(n, "borderBoxPr")
                        .and_then(|p| child(p, key))
                        .is_some_and(enabled)
                };
                if ["strikeV", "strikeBLTR", "strikeTLBR"]
                    .into_iter()
                    .any(flag)
                {
                    return None;
                }
                Self::Border {
                    visible: ["hideTop", "hideBot", "hideLeft", "hideRight"].map(|k| !flag(k)),
                    strike: flag("strikeH"),
                    body: part("e")?,
                }
            }
            "sPre" => Self::Pre {
                base: part("e")?,
                sub: part("sub"),
                sup: part("sup"),
            },
            "nary" => {
                let props = child(n, "naryPr");
                let symbol = props.and_then(|p| val(p, "chr")).unwrap_or("∫");
                if !Self::nary_symbol(symbol) {
                    return None;
                }
                let bound = |key, hide| {
                    if props.and_then(|p| child(p, hide)).is_some_and(enabled)
                        || child(n, key).is_none_or(|c| !c.children().any(|v| v.is_element()))
                    {
                        Some(None)
                    } else {
                        Some(Some(part(key)?))
                    }
                };
                Self::Nary {
                    symbol: symbol.to_owned(),
                    sub: bound("sub", "subHide")?,
                    sup: bound("sup", "supHide")?,
                    body: vec![*part("e")?],
                }
            }
            "limLow"
                if child(n, "e")?
                    .descendants()
                    .filter(|v| is(*v, "t"))
                    .filter_map(|v| v.text())
                    .collect::<String>()
                    == "lim" =>
            {
                Self::Limit(part("lim")?)
            }
            "limLow" | "limUpp" => Self::Bound {
                upper: is(n, "limUpp"),
                base: part("e")?,
                value: part("lim")?,
            },
            "r" if child(n, "rPr").and_then(|p| val(p, "sty")) == Some("p")
                && matches!(child(n, "t")?.text(), Some("d" | "D")) =>
            {
                Self::Differential(child(n, "t")?.text()?.into())
            }
            "f" => Self::Fraction(
                match child(n, "fPr").and_then(|p| val(p, "type")) {
                    Some("noBar") => FractionKind::NoBar,
                    Some("lin") => FractionKind::Linear,
                    Some("skw") => FractionKind::Skewed,
                    _ => FractionKind::Bar,
                },
                part("num")?,
                part("den")?,
            ),
            "sSup" | "sSub" | "sSubSup" => Self::Script {
                base: part("e")?,
                sub: if is(n, "sSup") {
                    None
                } else {
                    Some(part("sub")?)
                },
                sup: if is(n, "sSub") {
                    None
                } else {
                    Some(part("sup")?)
                },
            },
            "rad" => Self::Radical {
                index: if child(n, "radPr")
                    .and_then(|p| child(p, "degHide"))
                    .is_some_and(enabled)
                {
                    None
                } else if let Some(deg) = child(n, "deg").filter(|v| {
                    v.children()
                        .any(|x| x.is_element() && !x.tag_name().name().ends_with("Pr"))
                }) {
                    Some(Box::new(Self::from_omml(deg)?))
                } else {
                    None
                },
                body: part("e")?,
            },
            "oMathPara" | "oMath" | "lim" | "r" | "num" | "den" | "e" | "sub" | "sup" | "deg" => {
                Self::Row(
                    n.children()
                        .filter(|x| x.is_element() && !x.tag_name().name().ends_with("Pr"))
                        .map(Self::from_omml)
                        .collect::<Option<_>>()?,
                )
            }
            _ => return None,
        })
    }

    fn typst(&self) -> String {
        match self {
            Self::Atom(t) if t.len() == 1 && t.as_bytes()[0].is_ascii_alphanumeric() => t.clone(),
            Self::Atom(t) => quoted(t),
            Self::Row(row) => row.iter().map(Self::typst).collect::<Vec<_>>().join(" "),
            Self::Fenced {
                open,
                close,
                sep,
                args,
            } => {
                if open == "("
                    && close == ")"
                    && let [Self::Row(row)] = args.as_slice()
                    && let [Self::Fraction(FractionKind::NoBar, a, b)] = row.as_slice()
                {
                    return format!("binom({}, {})", a.typst(), b.typst());
                }
                let middle = format!(" mid({}) ", quoted(sep));
                let body = args
                    .iter()
                    .map(Self::typst)
                    .collect::<Vec<_>>()
                    .join(&middle);
                format!("lr({} {body} {})", quoted(open), quoted(close))
            }
            Self::Operator(name) => format!("op({})", quoted(name)),
            Self::Function(name, arg) => format!("lr({} {})", name.typst(), arg.typst()),
            Self::Accent(mark, base) => {
                format!("accent({}, {})", base.typst(), quoted(&mark.to_string()))
            }
            Self::Arrow(top, body) => format!(
                "attach(limits({}), {}: stretch(→))",
                body.typst(),
                if *top { "t" } else { "b" }
            ),
            Self::Border {
                visible,
                strike,
                body,
            } => {
                let mut expr = body.typst();
                if *strike {
                    expr = format!("cancel({expr}, angle: #90deg)");
                }
                let sides = ["top", "bottom", "left", "right"]
                    .into_iter()
                    .zip(visible)
                    .filter(|(_, v)| **v)
                    .map(|(name, _)| format!("{name}: 0.5pt"))
                    .collect::<Vec<_>>()
                    .join(", ");
                if sides.is_empty() {
                    expr
                } else {
                    format!("#box(stroke: ({sides}), inset: 2pt, ${expr}$)")
                }
            }
            Self::Array(rows) => format!(
                "vec(delim: #none, {})",
                rows.iter().map(Self::typst).collect::<Vec<_>>().join(", ")
            ),
            Self::Bar(top, base) => format!(
                "{}line({})",
                if *top { "over" } else { "under" },
                base.typst()
            ),
            Self::Brace(top, base) => format!(
                "{}brace({})",
                if *top { "over" } else { "under" },
                base.typst()
            ),
            Self::Bound { upper, base, value } => {
                if let Self::Row(row) = base.as_ref()
                    && let [Self::Brace(top, body)] = row.as_slice()
                    && top == upper
                {
                    return format!(
                        "{}brace({}, {})",
                        if *top { "over" } else { "under" },
                        body.typst(),
                        value.typst()
                    );
                }
                format!(
                    "attach(limits({}), {}: {})",
                    base.typst(),
                    if *upper { "t" } else { "b" },
                    value.typst()
                )
            }
            Self::Pre { base, sub, sup } => {
                let mut expr = format!("attach({}", base.typst());
                for (key, v) in [("bl", sub), ("tl", sup)] {
                    if let Some(v) = v
                        && !v.typst().is_empty()
                    {
                        expr.push_str(&format!(", {key}: {}", v.typst()));
                    }
                }
                expr.push(')');
                expr
            }
            Self::Matrix { open, close, rows } => {
                let delim = |s: &str| {
                    if s.is_empty() {
                        "none".to_owned()
                    } else {
                        quoted(s)
                    }
                };
                let cells = rows
                    .iter()
                    .map(|row| row.iter().map(Self::typst).collect::<Vec<_>>().join(", "))
                    .collect::<Vec<_>>()
                    .join("; ");
                format!("mat(delim: #({}, {}), {cells})", delim(open), delim(close))
            }
            Self::Nary {
                symbol,
                sub,
                sup,
                body,
            } => {
                let name = match symbol.as_str() {
                    "∑" => "sum",
                    "∏" => "product",
                    "∫" => "integral",
                    other => other,
                };
                let mut expr = format!("attach({name}");
                if let Some(v) = sub {
                    expr.push_str(&format!(", b: {}", v.typst()));
                }
                if let Some(v) = sup {
                    expr.push_str(&format!(", t: {}", v.typst()));
                }
                expr.push(')');
                for term in body {
                    expr.push(' ');
                    expr.push_str(&term.typst());
                }
                format!("lr({expr})")
            }
            Self::Limit(lower) => format!("attach(lim, b: {})", lower.typst()),
            Self::Differential(d) => {
                if d == "d" {
                    "dif".into()
                } else {
                    "Dif".into()
                }
            }
            Self::Fraction(kind, a, b) => {
                let (a, b) = (a.typst(), b.typst());
                match kind {
                    FractionKind::Bar => format!("frac({a}, {b})"),
                    FractionKind::NoBar => format!("vec(delim: #none, gap: #0pt, {a}, {b})"),
                    FractionKind::Linear => format!(r#"frac({a}, {b}, style: "horizontal")"#),
                    FractionKind::Skewed => format!(r#"frac({a}, {b}, style: "skewed")"#),
                }
            }
            Self::Radical {
                index: Some(i),
                body,
            } => format!("root({}, {})", i.typst(), body.typst()),
            Self::Radical { index: None, body } => format!("sqrt({})", body.typst()),
            Self::Script { base, sub, sup } => {
                let mut expr = format!("attach({}", base.typst());
                if let Some(s) = sub {
                    expr.push_str(&format!(", br: {}", s.typst()));
                }
                if let Some(s) = sup {
                    expr.push_str(&format!(", tr: {}", s.typst()));
                }
                expr.push(')');
                expr
            }
        }
    }
}
pub(super) fn equation(n: Node, warnings: &mut Vec<String>) -> String {
    if let Some(expr) = Math::from_omml(n)
        .map(|m| m.typst())
        .filter(|v| !v.is_empty())
    {
        if is(n, "oMathPara") {
            format!("$ {expr} $")
        } else {
            format!("${expr}$")
        }
    } else {
        warnings.push("不支持的公式结构已转为纯文本".into());
        n.descendants()
            .filter(|x| is(*x, "t"))
            .map(|x| literal(x.text().unwrap_or("")))
            .collect()
    }
}

pub(super) fn anchor(n: Node, image: String, warnings: &mut Vec<String>) -> String {
    let Some(anchor) = child(n, "anchor") else {
        return image;
    };
    let mut args = vec![];
    let mut alignment = "left";
    for (tag, axis) in [("positionH", "dx"), ("positionV", "dy")] {
        let Some(pos) = child(anchor, tag) else {
            continue;
        };
        if let Some(v) = child(pos, "posOffset")
            .and_then(|x| x.text())
            .and_then(|v| v.parse::<i32>().ok())
        {
            args.push(format!("{axis}: {:.3}pt", v as f64 / 12700.));
        }
        if axis == "dx" {
            alignment = match child(pos, "align").and_then(|x| x.text()) {
                Some("right") => "right",
                Some("center") => "center",
                _ => "left",
            };
        }
    }
    warnings.push("浮动图片按正文锚点定位，环绕与层叠效果可能有差异".into());
    if child(anchor, "wrapNone").is_none() {
        return format!("#align({alignment})[{image}]");
    }
    args.insert(0, alignment.to_owned());
    format!("#place({})[{image}]", args.join(", "))
}

// Read cached category/value pairs only. External workbooks are never opened.
fn chart_table(root: Node) -> Option<String> {
    use std::collections::BTreeMap;
    fn points<'a>(group: Node<'a, 'a>, key: &str) -> BTreeMap<u32, &'a str> {
        child(group, key)
            .into_iter()
            .flat_map(|n| n.descendants())
            .filter(|n| is(*n, "pt"))
            .filter_map(|n| Some((number(n, "idx")?, child(n, "v")?.text()?)))
            .collect()
    }
    let series: Vec<_> = root.descendants().filter(|n| is(*n, "ser")).collect();
    if series.is_empty() || series.len() > 128 {
        return None;
    }
    let mut table = format!("#table(columns: {},\n  []", series.len() + 1);
    let mut labels = BTreeMap::new();
    let mut columns = vec![];
    for group in series {
        let name = child(group, "tx")
            .and_then(|n| n.descendants().find(|e| is(*e, "v")))
            .and_then(|v| v.text())
            .unwrap_or("");
        table.push_str(&format!(", [{}]", literal(name)));
        labels.extend(points(group, "cat"));
        let values = points(group, "val");
        for index in values.keys() {
            labels.entry(*index).or_insert("");
        }
        columns.push(values);
    }
    if labels.is_empty() || labels.len() * columns.len() > 200_000 {
        return None;
    }
    for (index, label) in labels {
        table.push_str(&format!(",\n  [{}]", literal(label)));
        for values in &columns {
            table.push_str(&format!(
                ", [{}]",
                literal(values.get(&index).copied().unwrap_or(""))
            ));
        }
    }
    table.push_str(",\n)");
    Some(table)
}

impl<R: Read + Seek> Renderer<'_, '_, R> {
    fn basic_blocks(&mut self, drawing: Node, links: Node, data: &Document) -> Option<String> {
        let path = self.rels.get(attr(links, "lo")?)?;
        let path = path.strip_prefix("/word/").unwrap_or(path);
        if !path.starts_with("diagrams/") || path.contains("..") {
            return None;
        }
        let xml = self.package.xml(&format!("word/{path}")).ok()?;
        let layout = Document::parse(&xml).ok()?;
        if !attr(layout.root_element(), "uniqueId")?.ends_with("/layout/default") {
            return None;
        }
        let nodes = data
            .descendants()
            .filter(|n| is(*n, "pt") && matches!(attr(*n, "type"), None | Some("node")))
            .count();
        if !(1..=256).contains(&nodes) {
            return None;
        }
        let extent = drawing.descendants().find(|n| is(*n, "extent"))?;
        let w = number(extent, "cx")? as f64 / 12700.;
        let h = number(extent, "cy")? as f64 / 12700.;
        if w <= 0. || h <= 0. {
            return None;
        }
        let rows = nodes.div_ceil(3);
        let cols = nodes.min(3);
        let width = w / (cols as f64 * 1.1 - 0.1);
        let height = (width * 0.6).min(h / (rows as f64 * 1.17 - 0.17));
        let top = (h - height * (rows as f64 * 1.17 - 0.17)) / 2.;
        let mut result = format!("#block(width: {w}pt, height: {h}pt)[");
        for i in 0..nodes {
            let row = i / cols;
            let count = (nodes - row * cols).min(cols);
            let x = (w - width * (count as f64 * 1.1 - 0.1)) / 2. + (i % cols) as f64 * width * 1.1;
            let y = top + row as f64 * height * 1.17;
            result.push_str(&format!("#place(top+left, dx: {x:.3}pt, dy: {y:.3}pt)[#rect(width: {width:.3}pt, height: {height:.3}pt, fill: rgb(\"#{}\"), stroke: 1pt + white)]", self.accent));
        }
        result.push(']');
        self.out
            .warnings
            .push("SmartArt 基本块列表使用近似布局".into());
        Some(result)
    }
    pub(super) fn drawing_data(&mut self, n: Node) -> Option<String> {
        let node = n
            .descendants()
            .find(|x| is(*x, "chart") || is(*x, "relIds"))?;
        let chart = is(node, "chart");
        let id = attr(node, if chart { "id" } else { "dm" })?;
        let target = self.rels.get(id)?;
        let path = target.strip_prefix("/word/").unwrap_or(target);
        if !path.starts_with(if chart { "charts/" } else { "diagrams/" }) || path.contains("..") {
            return None;
        }
        let xml = self.package.xml(&format!("word/{path}")).ok()?;
        let doc = Document::parse(&xml).ok()?;
        if chart {
            let table = chart_table(doc.root_element())?;
            self.out
                .warnings
                .push("图表按缓存数据转为可编辑表格".into());
            Some(table)
        } else {
            let items = doc
                .descendants()
                .filter(|x| is(*x, "t"))
                .filter_map(|x| x.text())
                .filter(|t| !t.trim().is_empty())
                .map(literal)
                .collect::<Vec<_>>();
            if items.is_empty() {
                return self.basic_blocks(n, node, &doc);
            }
            self.out.warnings.push("SmartArt 仅保留节点文字".into());
            Some(items.join("#linebreak()"))
        }
    }
}

#[cfg(test)]
mod operator_tests {
    use super::*;

    #[test]
    fn hidden_bounds_do_not_reappear_in_typst() {
        let xml = r#"<nary><naryPr><chr val="∫"/><subHide val="1"/><supHide val="0"/></naryPr>
          <sub><r><t>0</t></r></sub><sup><r><t>1</t></r></sup><e><r><t>x</t></r></e></nary>"#;
        let doc = Document::parse(xml).unwrap();
        let expr = Math::from_omml(doc.root_element()).unwrap();
        assert_eq!(expr.typst(), "lr(attach(integral, t: 1) x)");
    }
}
