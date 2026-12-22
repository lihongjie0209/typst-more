//! Recover the evaluated formula before visual glyph order loses script structure.
use super::{Run, escape};
use crate::math::{FractionKind, Math};
use typst::{
    foundations::{Content, SequenceElem, StyledElem, SymbolElem, Value},
    introspection::{Location, Tag},
    layout::{BoxElem, HElem},
    math::{
        AccentElem, AttachElem, BinomElem, CancelElem, ClassElem, DelimiterPair, EquationElem,
        FracElem, LimitsElem, LrElem, MatElem, MidElem, OpElem, OverbraceElem, OverlineElem,
        RootElem, StretchElem, UnderbraceElem, UnderlineElem, VecElem,
    },
    text::{SpaceElem, TextElem},
};

const NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";

impl Math {
    fn from_typst(c: &Content) -> Option<Self> {
        let opt = |key: &str| match c.field_by_name(key) {
            Ok(Value::Content(value)) => Some(Some(Box::new(Self::from_typst(&value)?))),
            Ok(Value::None) | Err(_) => Some(None),
            _ => None,
        };
        if let Some(seq) = c.to_packed::<SequenceElem>() {
            let items = seq
                .children
                .iter()
                .filter(|e| {
                    !(e.is::<SpaceElem>()
                        || (e.is::<HElem>()
                            && matches!(e.field_by_name("weak"), Ok(Value::Bool(true)))))
                })
                .map(Self::from_typst)
                .collect::<Option<Vec<_>>>()?;
            return Some(Self::bind_operators(items));
        }
        if let Some(t) = c.to_packed::<TextElem>() {
            return Some(Self::Atom(t.text.to_string()));
        }
        if let Some(t) = c.to_packed::<SymbolElem>() {
            if Self::nary_symbol(t.text.as_str()) {
                return Some(Self::Nary {
                    symbol: t.text.to_string(),
                    sub: None,
                    sup: None,
                    body: vec![],
                });
            }
            return Some(Self::Atom(t.text.to_string()));
        }
        if let Some(op) = c.to_packed::<OpElem>() {
            return Some(Self::Operator(
                op.text.to_packed::<TextElem>()?.text.to_string(),
            ));
        }
        if let Some(acc) = c.to_packed::<AccentElem>() {
            return Some(Self::Accent(
                acc.accent.0,
                Box::new(Self::from_typst(&acc.base)?),
            ));
        }
        if let Some(bar) = c.to_packed::<OverlineElem>() {
            return Some(Self::Bar(true, Box::new(Self::from_typst(&bar.body)?)));
        }
        if let Some(bar) = c.to_packed::<UnderlineElem>() {
            return Some(Self::Bar(false, Box::new(Self::from_typst(&bar.body)?)));
        }
        if let Some(body) = c
            .to_packed::<OverbraceElem>()
            .map(|v| &v.body)
            .or_else(|| c.to_packed::<UnderbraceElem>().map(|v| &v.body))
        {
            let upper = c.is::<OverbraceElem>();
            let base = Self::Brace(upper, Box::new(Self::from_typst(body)?));
            return Some(if let Some(value) = opt("annotation")? {
                Self::Bound {
                    upper,
                    base: Box::new(base),
                    value,
                }
            } else {
                base
            });
        }
        if let Some(v) = c.to_packed::<VecElem>() {
            let pair = c
                .field_by_name("delim")
                .ok()?
                .cast::<DelimiterPair>()
                .ok()?;
            if pair.open().is_some() || pair.close().is_some() {
                return None;
            }
            // Two tightly stacked entries represent an OMML fraction without a rule.
            if let [a, b] = v.children.as_slice()
                && c.field_by_name("gap")
                    .ok()
                    .and_then(|v| v.cast::<typst::layout::Rel<typst::layout::Length>>().ok())
                    .is_some_and(|gap| gap == Default::default())
            {
                return Some(Self::Fraction(
                    FractionKind::NoBar,
                    Box::new(Self::from_typst(a)?),
                    Box::new(Self::from_typst(b)?),
                ));
            }
            return Some(Self::Array(
                v.children
                    .iter()
                    .map(Self::from_typst)
                    .collect::<Option<_>>()?,
            ));
        }
        if let Some(cancel) = c.to_packed::<CancelElem>() {
            if !matches!(c.field_by_name("angle"),Ok(Value::Angle(a)) if a.to_deg().abs()==90.)
                || matches!(c.field_by_name("cross"), Ok(Value::Bool(true)))
            {
                return None;
            }
            return Some(Self::Border {
                visible: [false; 4],
                strike: true,
                body: Box::new(Self::from_typst(&cancel.body)?),
            });
        }
        if c.is::<BoxElem>() {
            let Value::Content(v) = c.field_by_name("body").ok()? else {
                return None;
            };
            let eq = v.to_packed::<EquationElem>()?;
            let sides = c
                .field_by_name("stroke")
                .ok()?
                .cast::<typst::layout::Sides<Option<Option<typst::visualize::Stroke>>>>()
                .ok()?;
            let visible =
                [sides.top, sides.bottom, sides.left, sides.right].map(|v| v.flatten().is_some());
            let inner = Self::from_typst(&eq.body)?;
            let (body, strike) = match inner {
                Self::Border {
                    visible: [false, false, false, false],
                    strike: true,
                    body,
                } => (body, true),
                v => (Box::new(v), false),
            };
            return Some(Self::Border {
                visible,
                strike,
                body,
            });
        }
        if let Some(mat) = c.to_packed::<MatElem>() {
            if !matches!(c.field_by_name("augment"), Ok(Value::None) | Err(_)) {
                return None;
            }
            let (open, close) = match c.field_by_name("delim") {
                Ok(v) => {
                    let d = v.cast::<DelimiterPair>().ok()?;
                    let render = |ch: Option<char>| ch.map(|c| c.to_string()).unwrap_or_default();
                    (render(d.open()), render(d.close()))
                }
                Err(_) => ("(".into(), ")".into()),
            };
            let rows = mat
                .rows
                .iter()
                .map(|row| row.iter().map(Self::from_typst).collect::<Option<Vec<_>>>())
                .collect::<Option<Vec<_>>>()?;
            return Some(Self::Matrix { open, close, rows });
        }
        if let Some(class) = c.to_packed::<ClassElem>()
            && let Some(styled) = class.body.to_packed::<StyledElem>()
            && let Some(sym) = styled.child.to_packed::<SymbolElem>()
            && matches!(sym.text.as_str(), "d" | "D")
        {
            return Some(Self::Differential(sym.text.to_string()));
        }
        if let Some(bin) = c.to_packed::<BinomElem>() {
            let [lower] = bin.lower.as_slice() else {
                return None;
            };
            let pair = Self::Fraction(
                FractionKind::NoBar,
                Box::new(Self::from_typst(&bin.upper)?),
                Box::new(Self::from_typst(lower)?),
            );
            return Some(Self::Fenced {
                open: "(".into(),
                close: ")".into(),
                sep: String::new(),
                args: vec![pair],
            });
        }
        if let Some(f) = c.to_packed::<FracElem>() {
            let kind = match c.field_by_name("style") {
                Ok(Value::Str(v)) if v.as_str() == "horizontal" => FractionKind::Linear,
                Ok(Value::Str(v)) if v.as_str() == "skewed" => FractionKind::Skewed,
                _ => FractionKind::Bar,
            };
            return Some(Self::Fraction(
                kind,
                Box::new(Self::from_typst(&f.num)?),
                Box::new(Self::from_typst(&f.denom)?),
            ));
        }
        if let Some(r) = c.to_packed::<RootElem>() {
            return Some(Self::Radical {
                index: opt("index")?,
                body: Box::new(Self::from_typst(&r.radicand)?),
            });
        }
        if let Some(a) = c.to_packed::<AttachElem>() {
            let (tl, bl) = (opt("tl")?, opt("bl")?);
            if let Some(limits) = a.base.to_packed::<LimitsElem>() {
                for (upper, key, other) in [(true, "t", "b"), (false, "b", "t")] {
                    if let Ok(Value::Content(mark)) = c.field_by_name(key)
                        && let Some(stretch) = mark.to_packed::<StretchElem>()
                        && let Self::Atom(s) = Self::from_typst(&stretch.body)?
                        && s == "→"
                        && opt(other)?.is_none()
                        && tl.is_none()
                        && bl.is_none()
                        && opt("tr")?.is_none()
                        && opt("br")?.is_none()
                    {
                        return Some(Self::Arrow(
                            upper,
                            Box::new(Self::from_typst(&limits.body)?),
                        ));
                    }
                }
            }
            let side = |auto, right| match (opt(auto)?, opt(right)?) {
                (Some(_), Some(_)) => None,
                (a, b) => Some(a.or(b)),
            };
            let sub = side("b", "br")?;
            let sup = side("t", "tr")?;
            if let Some(limits) = a.base.to_packed::<LimitsElem>() {
                if tl.is_some() || bl.is_some() {
                    return None;
                }
                let mut base = Self::from_typst(&limits.body)?;
                for (upper, v) in [(true, sup), (false, sub)] {
                    if let Some(value) = v {
                        base = Self::Bound {
                            upper,
                            base: Box::new(base),
                            value,
                        };
                    }
                }
                return Some(base);
            }
            if let Some(op) = a.base.to_packed::<OpElem>()
                && op.text.to_packed::<TextElem>()?.text.as_str() == "lim"
                && sup.is_none()
            {
                return Some(Self::Limit(sub?));
            }
            let mut base = Self::from_typst(&a.base)?;
            if tl.is_some() || bl.is_some() {
                base = Self::Pre {
                    base: Box::new(base),
                    sub: bl,
                    sup: tl,
                };
            }
            if let Self::Nary {
                symbol,
                sub: None,
                sup: None,
                body,
            } = base
            {
                return Some(Self::Nary {
                    symbol,
                    sub,
                    sup,
                    body,
                });
            }
            if sub.is_none() && sup.is_none() {
                return Some(base);
            }
            return Some(Self::Script {
                base: Box::new(base),
                sub,
                sup,
            });
        }
        if let Some(lr) = c.to_packed::<LrElem>() {
            return Self::grouped(&lr.body);
        }
        None
    }

    fn grouped(c: &Content) -> Option<Self> {
        let Some(seq) = c.to_packed::<SequenceElem>() else {
            return Self::from_typst(c);
        };
        let mut parts = seq.children.iter().filter(|e| !e.is::<SpaceElem>());
        let first = parts.next()?;
        let head = Self::from_typst(first)?;
        // A grouped Word operator carries an explicit operand boundary.
        if let Self::Nary {
            symbol, sub, sup, ..
        } = head
        {
            let items = parts.map(Self::from_typst).collect::<Option<Vec<_>>>()?;
            return Some(Self::Row(vec![Self::Nary {
                symbol,
                sub,
                sup,
                body: vec![Self::bind_operators(items)],
            }]));
        }
        if matches!(head, Self::Operator(_) | Self::Limit(_)) {
            let args = parts.map(Self::from_typst).collect::<Option<Vec<_>>>()?;
            return Some(Self::Function(
                Box::new(head),
                Box::new(Self::bind_operators(args)),
            ));
        }
        let Some(last) = parts.next_back() else {
            return Some(head);
        };
        let (Self::Atom(open), Self::Atom(close)) = (head, Self::from_typst(last)?) else {
            return Self::from_typst(c);
        };
        if !matches!(
            open.as_str(),
            "(" | "[" | "{" | "⟦" | "|" | "∥" | "‖" | "〈" | "⟨" | "⌊" | "⌈" | ""
        ) {
            return Self::from_typst(c);
        }
        let mut sep = None;
        let mut args = Vec::new();
        let mut current = Vec::new();
        for part in parts {
            if let Some(mid) = part.to_packed::<MidElem>() {
                let Self::Atom(mark) = Self::from_typst(&mid.body)? else {
                    return None;
                };
                if sep.as_ref().is_some_and(|s| s != &mark) {
                    return None;
                }
                sep = Some(mark);
                args.push(Self::bind_operators(std::mem::take(&mut current)));
            } else {
                current.push(Self::from_typst(part)?);
            }
        }
        args.push(Self::bind_operators(current));
        Some(Self::Fenced {
            open,
            close,
            sep: sep.unwrap_or_default(),
            args,
        })
    }
    fn omml(&self, sz: i32, out: &mut String) {
        let slot = |name: &str, m: &Self, s: &mut String| {
            s.push_str(&format!("<m:{name}>"));
            m.omml(sz, s);
            s.push_str(&format!("</m:{name}>"));
        };
        match self {
            Self::Atom(t) => {
                out.push_str(&format!(
                    r#"<m:r><w:rPr><w:rFonts w:ascii="Cambria Math" w:hAnsi="Cambria Math"/><w:sz w:val="{sz}"/></w:rPr><m:t xml:space="preserve">{}</m:t></m:r>"#,
                    escape(t)
                ));
            }
            Self::Row(row) => {
                for child in row {
                    child.omml(sz, out);
                }
            }
            Self::Fenced {
                open,
                close,
                sep,
                args,
            } => {
                out.push_str(&format!(
                    r#"<m:d><m:dPr><m:begChr m:val="{}"/>"#,
                    escape(open)
                ));
                if args.len() > 1 {
                    out.push_str(&format!(r#"<m:sepChr m:val="{}"/>"#, escape(sep)));
                }
                out.push_str(&format!(r#"<m:endChr m:val="{}"/></m:dPr>"#, escape(close)));
                for arg in args {
                    slot("e", arg, out);
                }
                out.push_str("</m:d>");
            }
            Self::Operator(name) => out.push_str(&format!(
                r#"<m:r><m:rPr><m:sty m:val="p"/></m:rPr><m:t>{}</m:t></m:r>"#,
                escape(name)
            )),
            Self::Function(name, arg) => {
                out.push_str("<m:func>");
                slot("fName", name, out);
                slot("e", arg, out);
                out.push_str("</m:func>");
            }
            Self::Accent(mark, base) => {
                out.push_str(&format!(
                    r#"<m:acc><m:accPr><m:chr m:val="{}"/></m:accPr>"#,
                    escape(&mark.to_string())
                ));
                slot("e", base, out);
                out.push_str("</m:acc>");
            }
            Self::Border {
                visible,
                strike,
                body,
            } => {
                out.push_str("<m:borderBox><m:borderBoxPr>");
                for (side, shown) in ["Top", "Bot", "Left", "Right"].iter().zip(visible) {
                    if !shown {
                        out.push_str(&format!(r#"<m:hide{side} m:val="1"/>"#));
                    }
                }
                if *strike {
                    out.push_str(r#"<m:strikeH m:val="1"/>"#);
                }
                out.push_str("</m:borderBoxPr>");
                slot("e", body, out);
                out.push_str("</m:borderBox>");
            }
            Self::Array(rows) => {
                out.push_str("<m:eqArr>");
                for row in rows {
                    slot("e", row, out);
                }
                out.push_str("</m:eqArr>");
            }
            Self::Arrow(top, base) => {
                let pos = if *top { "top" } else { "bot" };
                out.push_str(&format!(r#"<m:groupChr><m:groupChrPr><m:chr m:val="→"/><m:pos m:val="{pos}"/></m:groupChrPr>"#));
                slot("e", base, out);
                out.push_str("</m:groupChr>");
            }
            Self::Bar(top, base) => {
                let pos = if *top { "top" } else { "bot" };
                out.push_str(&format!(
                    r#"<m:bar><m:barPr><m:pos m:val="{pos}"/></m:barPr>"#
                ));
                slot("e", base, out);
                out.push_str("</m:bar>");
            }
            Self::Brace(top, base) => {
                let (mark, pos, jc) = if *top {
                    ("⏞", "top", "bot")
                } else {
                    ("⏟", "bot", "top")
                };
                out.push_str(&format!(r#"<m:groupChr><m:groupChrPr><m:chr m:val="{mark}"/><m:pos m:val="{pos}"/><m:vertJc m:val="{jc}"/></m:groupChrPr>"#));
                slot("e", base, out);
                out.push_str("</m:groupChr>");
            }
            Self::Bound { upper, base, value } => {
                let tag = if *upper { "limUpp" } else { "limLow" };
                out.push_str(&format!("<m:{tag}>"));
                slot("e", base, out);
                slot("lim", value, out);
                out.push_str(&format!("</m:{tag}>"));
            }
            Self::Pre { base, sub, sup } => {
                out.push_str("<m:sPre>");
                for (key, v) in [("sub", sub), ("sup", sup)] {
                    if let Some(v) = v {
                        slot(key, v, out);
                    } else {
                        out.push_str(&format!("<m:{key}/>"));
                    }
                }
                slot("e", base, out);
                out.push_str("</m:sPre>");
            }
            Self::Matrix { open, close, rows } => {
                let wrapped = !open.is_empty() || !close.is_empty();
                if wrapped {
                    out.push_str(&format!(
                        r#"<m:d><m:dPr><m:begChr m:val="{}"/><m:endChr m:val="{}"/></m:dPr><m:e>"#,
                        escape(open),
                        escape(close)
                    ));
                }
                out.push_str("<m:m>");
                for row in rows {
                    out.push_str("<m:mr>");
                    for cell in row {
                        slot("e", cell, out);
                    }
                    out.push_str("</m:mr>");
                }
                out.push_str("</m:m>");
                if wrapped {
                    out.push_str("</m:e></m:d>");
                }
            }
            Self::Nary {
                symbol,
                sub,
                sup,
                body,
            } => {
                let loc = if !matches!(symbol.as_str(), "∑" | "∏") {
                    "subSup"
                } else {
                    "undOvr"
                };
                out.push_str(&format!(
                    r#"<m:nary><m:naryPr><m:chr m:val="{}"/><m:limLoc m:val="{loc}"/>"#,
                    escape(symbol)
                ));
                if sub.is_none() {
                    out.push_str(r#"<m:subHide m:val="1"/>"#);
                }
                if sup.is_none() {
                    out.push_str(r#"<m:supHide m:val="1"/>"#);
                }
                out.push_str("</m:naryPr>");
                for (name, value) in [("sub", sub), ("sup", sup)] {
                    if let Some(v) = value {
                        slot(name, v, out);
                    } else {
                        out.push_str(&format!("<m:{name}/>"));
                    }
                }
                out.push_str("<m:e>");
                for child in body {
                    child.omml(sz, out);
                }
                out.push_str("</m:e></m:nary>");
            }
            Self::Limit(lower) => {
                out.push_str(r#"<m:limLow><m:e><m:r><m:rPr><m:sty m:val="p"/></m:rPr><m:t>lim</m:t></m:r></m:e>"#);
                slot("lim", lower, out);
                out.push_str("</m:limLow>");
            }
            Self::Differential(d) => {
                out.push_str(&format!(
                    r#"<m:r><m:rPr><m:sty m:val="p"/></m:rPr><m:t>{}</m:t></m:r>"#,
                    escape(d)
                ));
            }
            Self::Fraction(kind, a, b) => {
                out.push_str("<m:f>");
                let value = match kind {
                    FractionKind::Bar => None,
                    FractionKind::NoBar => Some("noBar"),
                    FractionKind::Linear => Some("lin"),
                    FractionKind::Skewed => Some("skw"),
                };
                if let Some(value) = value {
                    out.push_str(&format!(r#"<m:fPr><m:type m:val="{value}"/></m:fPr>"#));
                }
                slot("num", a, out);
                slot("den", b, out);
                out.push_str("</m:f>");
            }
            Self::Radical { index, body } => {
                out.push_str("<m:rad>");
                if let Some(i) = index {
                    slot("deg", i, out);
                } else {
                    out.push_str(r#"<m:radPr><m:degHide m:val="1"/></m:radPr><m:deg/>"#);
                }
                slot("e", body, out);
                out.push_str("</m:rad>");
            }
            Self::Script { base, sub, sup } => {
                let tag = match (sub, sup) {
                    (Some(_), Some(_)) => "sSubSup",
                    (Some(_), _) => "sSub",
                    _ => "sSup",
                };
                out.push_str(&format!("<m:{tag}>"));
                slot("e", base, out);
                if let Some(v) = sub {
                    slot("sub", v, out);
                }
                if let Some(v) = sup {
                    slot("sup", v, out);
                }
                out.push_str(&format!("</m:{tag}>"));
            }
        }
    }
}

pub(super) struct Equation {
    pub xml: String,
    pub end: f64,
    pub height: f64,
}

pub(super) struct Capture {
    location: Location,
    start: usize,
    x: f64,
    y: f64,
    display: bool,
    math: Math,
}

impl Capture {
    pub fn start(c: &Content, location: Location, start: usize, x: f64, y: f64) -> Option<Self> {
        let eq = c.to_packed::<EquationElem>()?;
        if !matches!(c.field_by_name("numbering"), Ok(Value::None) | Err(_)) {
            return None;
        }
        let display = matches!(c.field_by_name("block"), Ok(Value::Bool(true)));
        let math = Math::from_typst(&eq.body)?;
        Some(Self {
            location,
            start,
            x,
            y,
            display,
            math,
        })
    }

    pub fn matches(&self, tag: &Tag) -> bool {
        matches!(tag,Tag::End(id,..) if *id==self.location)
    }

    pub fn finish(self, runs: &mut Vec<Run>, end: Option<(f64, f64)>, page_width: f64) {
        let (x, y) = end.unwrap_or((self.x, self.y));
        let Some(slice) = runs.get_mut(self.start..) else {
            return;
        };
        let Some(main) = slice.iter().max_by_key(|r| r.item.size) else {
            return;
        };
        let item = main.item;
        let size = item.size.to_pt();
        let left = slice.iter().map(|r| r.x).fold(f64::INFINITY, f64::min);
        let right = slice
            .iter()
            .map(|r| r.x + r.item.width().to_pt())
            .fold(x, f64::max);
        let top = slice
            .iter()
            .map(|r| r.y - r.item.size.to_pt())
            .fold(self.y, f64::min);
        let bottom = slice
            .iter()
            .map(|r| r.y + r.item.size.to_pt() * 0.3)
            .fold(y, f64::max);
        let mut content = String::new();
        self.math
            .omml((size * 2.).round().clamp(2., 1638.) as i32, &mut content);
        let centered = self.display && (left + right - page_width).abs() < size * 0.45;
        let align = if centered { "center" } else { "left" };
        let xml = if self.display {
            format!(
                r#"<m:oMathPara xmlns:m="{NS}"><m:oMathParaPr><m:jc m:val="{align}"/></m:oMathParaPr><m:oMath>{content}</m:oMath></m:oMathPara>"#
            )
        } else {
            format!(r#"<m:oMath xmlns:m="{NS}">{content}</m:oMath>"#)
        };
        let first = &mut slice[0];
        first.item = item;
        first.x = if centered {
            0.
        } else if self.display {
            left
        } else {
            self.x
        };
        first.y = if self.display {
            bottom - size * 0.22
        } else {
            self.y
        };
        first.equation = Some(Box::new(Equation {
            xml,
            end: right,
            height: bottom - top,
        }));
        runs.truncate(self.start + 1);
    }
}
