mod complex;
mod ir;
mod layout;

#[cfg(not(test))]
use crate::compiler::has_font;
// Unit tests use a small deterministic inventory instead of scanning system fonts.
#[cfg(test)]
fn has_font(family: &str) -> bool {
    matches!(
        family,
        "Symbol"
            | "Microsoft YaHei"
            | "Arial"
            | "DejaVu Sans"
            | "DejaVu Serif"
            | "Noto Serif CJK SC"
    )
}

fn enabled(n: Node) -> bool {
    !matches!(attr(n, "val"), Some("false" | "0" | "off"))
}

use crate::{Conversion, Package};
use anyhow::{Context, Result};
use roxmltree::{Document, Node};
use std::{
    collections::HashMap,
    io::{Read, Seek},
};

fn is(n: Node, tag: &str) -> bool {
    n.is_element() && n.tag_name().name() == tag
}
fn child<'a>(n: Node<'a, 'a>, tag: &str) -> Option<Node<'a, 'a>> {
    n.children().find(|x| is(*x, tag))
}
fn attr<'a>(n: Node<'a, 'a>, key: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == key).map(|a| a.value())
}
fn val<'a>(n: Node<'a, 'a>, tag: &str) -> Option<&'a str> {
    attr(child(n, tag)?, "val")
}
fn number(n: Node, key: &str) -> Option<u32> {
    attr(n, key)?.parse().ok()
}

fn quoted(s: &str) -> String {
    format!(
        "\"{}\"",
        s.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
            .replace('\r', "\\r")
            .replace('\t', "\\t")
    )
}

fn literal(s: &str) -> String {
    if s.chars()
        .any(|c| c.is_ascii_punctuation() || c.is_control())
        || s.trim() != s
        || s.contains("  ")
    {
        format!("#text({})", quoted(s))
    } else {
        s.to_string()
    }
}

#[derive(Default, Clone)]
struct Style {
    paragraph: layout::Paragraph,
    contextual: bool,
    page_break: bool,
    highlight: Option<&'static str>,
    baseline: Option<&'static str>,
    bold: bool,
    black: bool,
    keep_next: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    size: Option<u32>,
    color: Option<String>,
    fonts: Vec<String>,
    align: Option<String>,
    heading: Option<u8>,
    list: Option<u32>,
    level: u8,
}

impl Style {
    fn apply(&mut self, props: Node) {
        for n in props.children().filter(Node::is_element) {
            let value = attr(n, "val").unwrap_or("");
            let on = !matches!(value, "0" | "false" | "none" | "off");
            match n.tag_name().name() {
                "spacing" | "tabs" | "ind" if is(props, "pPr") => self.paragraph.apply(n),
                "keepNext" => self.keep_next = on,
                "pageBreakBefore" => self.page_break = on,
                "vertAlign" => {
                    self.baseline = match value {
                        "superscript" => Some("super"),
                        "subscript" => Some("sub"),
                        _ => None,
                    }
                }
                "highlight" => {
                    self.highlight = match value {
                        "yellow" => Some("FFFF00"),
                        "green" => Some("00FF00"),
                        "cyan" => Some("00FFFF"),
                        "magenta" => Some("FF00FF"),
                        "red" => Some("FF0000"),
                        "blue" => Some("0000FF"),
                        "black" => Some("000000"),
                        "white" => Some("FFFFFF"),
                        "darkBlue" => Some("000080"),
                        "darkCyan" => Some("008080"),
                        "darkGreen" => Some("008000"),
                        "darkMagenta" => Some("800080"),
                        "darkRed" => Some("800000"),
                        "darkYellow" => Some("808000"),
                        "darkGray" => Some("808080"),
                        "lightGray" => Some("C0C0C0"),
                        _ => None,
                    }
                }
                "contextualSpacing" => self.contextual = on,
                "b" => self.bold = on,
                "i" => self.italic = on,
                "u" => self.underline = on,
                "strike" => self.strike = on,
                "rFonts" => {
                    self.black = attr(n, "ascii") == Some("Arial Black") && has_font("Arial");
                    let fonts = ["ascii", "hAnsi", "eastAsia"]
                        .into_iter()
                        .filter_map(|k| attr(n, k))
                        .map(|f| {
                            if f == "微软雅黑" {
                                "Microsoft YaHei"
                            } else if f == "宋体" {
                                "SimSun"
                            } else if f == "Arial Black" && self.black {
                                "Arial"
                            } else {
                                f
                            }
                        })
                        .filter(|f| has_font(f))
                        .map(quoted)
                        .collect::<Vec<_>>();
                    if !fonts.is_empty() {
                        self.fonts = fonts;
                        self.fonts.dedup();
                    }
                }
                "sz" => self.size = number(n, "val").filter(|v| (1..=3276).contains(v)),
                "color" => {
                    self.color = (value.len() == 6 && value.bytes().all(|c| c.is_ascii_hexdigit()))
                        .then(|| value.into())
                }
                "jc" => self.align = Some(value.into()),
                "outlineLvl" => {
                    self.heading = value.parse::<u8>().ok().filter(|v| *v < 9).map(|v| v + 1)
                }
                "numPr" => {
                    self.list = val(n, "numId")
                        .and_then(|v| v.parse().ok())
                        .filter(|v| *v != 0);
                    self.level = val(n, "ilvl")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0)
                        .min(8);
                }
                _ => {}
            }
        }
    }

    fn format(&self, mut s: String) -> String {
        if s.is_empty() {
            return s;
        }
        let mut args = vec![];
        if !self.fonts.is_empty() {
            args.push(format!("font: ({},)", self.fonts.join(", ")));
        }
        if self.black {
            args.push("weight: 900".into());
        } else if self.bold {
            args.push("weight: \"bold\"".into());
        }
        if self.italic {
            args.push("style: \"italic\"".into());
        }
        if let Some(size) = self.size {
            args.push(format!("size: {}pt", size as f64 / 2.));
        }
        if let Some(color) = &self.color {
            args.push(format!("fill: rgb(\"#{color}\")"));
        }
        if !args.is_empty() {
            s = format!("#text({})[{s}]", args.join(", "));
        }
        if let Some(kind) = self.baseline {
            s = format!("#{kind}[{s}]");
        }
        if let Some(fill) = self.highlight {
            s = format!("#highlight(fill: rgb(\"#{fill}\"))[{s}]");
        }
        if self.underline {
            s = format!("#underline[{s}]");
        }
        if self.strike {
            s = format!("#strike[{s}]");
        }
        s
    }
}

struct Renderer<'a, 'r, R> {
    package: &'r mut Package<R>,
    out: Conversion,
    styles: HashMap<&'a str, Node<'a, 'a>>,
    default_style: Option<&'a str>,
    rels: HashMap<String, String>,
    in_part: bool,
    running_part: bool,
    accent: String,
    line_grid: Option<f64>,
    word_layout: bool,
    properties: HashMap<String, String>,
    list_overrides: HashMap<String, u32>,
    even_headers: bool,
    tab_step: u32,
    cjk: bool,
    endnotes: Vec<String>,
    end_format: &'static str,
    notes: HashMap<(bool, String), String>,
    defaults: Style,
    numbering: HashMap<(u32, u8), complex::Level>,
    counters: HashMap<(u32, u8), u32>,
    images: HashMap<String, String>,
}

fn page(section: Option<Node>) -> Vec<String> {
    let mut args = vec![];
    if let Some(section) = section {
        if let Some(size) = child(section, "pgSz") {
            for (key, name) in [("w", "width"), ("h", "height")] {
                if let Some(v) = number(size, key).filter(|v| *v > 0) {
                    args.push(format!("{name}: {}pt", v as f64 / 20.));
                }
            }
        }
        if let Some(m) = child(section, "pgMar") {
            let margins: Vec<_> = ["top", "right", "bottom", "left"]
                .iter()
                .filter_map(|k| {
                    number(m, k).map(|v| {
                        let gutter = if *k == "left" {
                            number(m, "gutter").unwrap_or(0)
                        } else {
                            0
                        };
                        format!("{k}: {}pt", v.saturating_add(gutter) as f64 / 20.)
                    })
                })
                .collect();
            if !margins.is_empty() {
                args.push(format!("margin: ({},)", margins.join(", ")));
            }
        }
    }
    if section.and_then(|s| child(s, "pgSz")).is_none() {
        args.insert(0, quoted("us-letter"));
    }
    args
}
fn preamble(styles: &Document, theme: &Document, cjk: bool, word_layout: bool) -> String {
    let props = styles
        .descendants()
        .find(|n| is(*n, "rPrDefault"))
        .and_then(|n| child(n, "rPr"));
    let lang = props
        .and_then(|n| val(n, "lang"))
        .and_then(|l| l.split('-').next())
        .filter(|l| (2..=3).contains(&l.len()) && l.bytes().all(|c| c.is_ascii_alphabetic()))
        .unwrap_or("en");
    let lang = if cjk && lang == "en" { "zh" } else { lang };
    let family = props.and_then(|n| child(n, "rFonts")).and_then(|n| {
        let group = match attr(n, "asciiTheme").or_else(|| attr(n, "hAnsiTheme")) {
            Some("minorHAnsi" | "minorAscii") => Some("minorFont"),
            Some("majorHAnsi" | "majorAscii") => Some("majorFont"),
            _ => None,
        };
        group
            .and_then(|g| theme.descendants().find(|n| is(*n, g)))
            .and_then(|n| child(n, "latin"))
            .and_then(|n| attr(n, "typeface"))
            .or_else(|| attr(n, "ascii"))
    });
    let fallback = match family {
        Some("Calibri" | "Arial" | "Aptos") => "DejaVu Sans",
        Some("Cambria" | "Times New Roman") => "DejaVu Serif",
        _ => "Libertinus Serif",
    };
    let normal = styles
        .root_element()
        .children()
        .find(|n| attr(*n, "type") == Some("paragraph") && attr(*n, "default") == Some("1"))
        .and_then(|n| child(n, "rPr"));
    let family = if word_layout {
        normal
            .and_then(|n| child(n, "rFonts"))
            .and_then(|n| attr(n, "ascii"))
            .or(family)
    } else {
        family
    };
    let primary = family.filter(|f| has_font(f)).unwrap_or_else(|| {
        if !cjk && has_font(fallback) {
            fallback
        } else {
            "Libertinus Serif"
        }
    });
    let mut fonts = vec![quoted(primary)];
    if let Some(cjk) = [
        "Noto Serif CJK SC",
        "SimSun",
        "Songti SC",
        "Microsoft YaHei",
        "Noto Sans CJK SC",
    ]
    .into_iter()
    .find(|f| has_font(f))
    {
        fonts.push(quoted(cjk));
    }
    let default_size = styles
        .descendants()
        .find(|n| is(*n, "rPrDefault"))
        .and_then(|n| child(n, "rPr"))
        .and_then(|n| child(n, "sz"))
        .and_then(|n| number(n, "val"))
        .filter(|v| (1..=3276).contains(v))
        .unwrap_or(22);
    let size = if word_layout {
        normal
            .and_then(|n| child(n, "sz"))
            .and_then(|n| number(n, "val"))
            .filter(|v| (1..=3276).contains(v))
            .unwrap_or(default_size)
    } else {
        default_size
    };
    let spacing = if word_layout && !cjk && primary == "Arial" {
        "#set text(top-edge: 0.91em, bottom-edge: -0.24em)\n#set par(spacing: 0pt, leading: 0pt)\n\n"
    } else if word_layout && !cjk {
        "#set text(top-edge: 0.92em, bottom-edge: -0.3em)\n#set par(spacing: 0pt, leading: 0pt)\n\n"
    } else if cjk {
        ""
    } else {
        "#set par(spacing: 0.44em, leading: 0.44em)\n\n"
    };
    let notes = if word_layout && !cjk {
        format!(
            "#show footnote.entry: set text(size: {}pt)\n#show footnote.entry: set par(leading: 0pt)\n#set footnote.entry(indent: 0pt)\n",
            size as f64 / 2.
        )
    } else {
        String::new()
    };
    format!(
        "#set text(lang: \"{lang}\", size: {}pt, font: ({},))\n\n{spacing}{notes}",
        size as f64 / 2.,
        fonts.join(", ")
    )
}

fn check_depth(n: Node) -> Result<()> {
    anyhow::ensure!(
        !n.descendants().any(|n| n.ancestors().nth(96).is_some()),
        "DOCX 嵌套层级过深"
    );
    Ok(())
}

pub(super) fn render<R: Read + Seek>(
    package: &mut Package<R>,
    layout: crate::Layout,
) -> Result<Conversion> {
    let xml = String::from_utf8(package.part("word/document.xml")?)?;
    let styles = package.xml("word/styles.xml")?;
    let rels = package.xml("word/_rels/document.xml.rels")?;
    let nums = package.xml("word/numbering.xml")?;
    let settings = package.xml("word/settings.xml")?;
    let settings = Document::parse(&settings)?;
    let theme = package.xml("word/theme/theme1.xml")?;
    let theme = Document::parse(&theme)?;
    let doc = Document::parse(&xml)?;
    let styles = Document::parse(&styles)?;
    let rels = Document::parse(&rels)?;
    let nums = Document::parse(&nums)?;
    let body = child(doc.root_element(), "body").context("DOCX 缺少正文 body")?;
    check_depth(body)?;
    let mut defaults = Style::default();
    if let Some(n) = styles
        .descendants()
        .find(|n| is(*n, "pPrDefault"))
        .and_then(|n| child(n, "pPr"))
    {
        defaults.apply(n);
    }
    let cjk = body
        .descendants()
        .filter(|n| is(*n, "t"))
        .filter_map(|n| n.text())
        .any(|s| {
            s.chars()
                .any(|c| matches!(c,'\u{3040}'..='\u{9fff}'|'\u{ac00}'..='\u{d7af}'))
        });
    let word_layout = layout == crate::Layout::Word;
    let properties = if word_layout
        && body
            .descendants()
            .any(|n| is(n, "headerReference") || is(n, "footerReference"))
    {
        ir::properties(&Document::parse(&package.xml("docProps/custom.xml")?)?)
    } else {
        HashMap::new()
    };
    let mut r = Renderer {
        word_layout,
        properties,
        running_part: false,
        line_grid: None,
        accent: theme
            .descendants()
            .find(|n| is(*n, "accent1"))
            .and_then(|n| val(n, "srgbClr"))
            .filter(|v| v.len() == 6 && v.bytes().all(|b| b.is_ascii_hexdigit()))
            .unwrap_or("4472C4")
            .into(),
        list_overrides: HashMap::new(),
        cjk,
        tab_step: val(settings.root_element(), "defaultTabStop")
            .and_then(|v| v.parse().ok())
            .filter(|v| *v > 0)
            .unwrap_or(720),
        package,
        out: Conversion::default(),
        styles: styles
            .root_element()
            .children()
            .filter(|n| is(*n, "style"))
            .filter_map(|n| Some((attr(n, "styleId")?, n)))
            .collect(),
        default_style: styles
            .root_element()
            .children()
            .find(|n| attr(*n, "type") == Some("paragraph") && attr(*n, "default") == Some("1"))
            .and_then(|n| attr(n, "styleId")),
        rels: layout::relationships(&rels),
        in_part: false,
        even_headers: child(settings.root_element(), "evenAndOddHeaders").is_some_and(enabled),
        endnotes: vec![],
        end_format: "i",
        notes: HashMap::new(),
        defaults,
        numbering: complex::numbering(&nums, &styles),
        counters: HashMap::new(),
        images: HashMap::new(),
    };
    for (end, tag, path) in [
        (false, "footnoteReference", "word/footnotes.xml"),
        (true, "endnoteReference", "word/endnotes.xml"),
    ] {
        if body.descendants().any(|n| is(n, tag)) {
            r.part_blocks(path, Some(end))?;
        }
    }
    r.out.source = format!(
        "{}{}",
        preamble(&styles, &theme, cjk, word_layout),
        r.sections(body)?
    );
    if !r.endnotes.is_empty() {
        r.out.source.push_str("#pagebreak(weak: true)\n");
        r.out.source.push_str(&r.endnotes.join("\n\n"));
        r.out.source.push('\n');
    }
    if r.out.source.contains("#word-tabs(") {
        r.out.source.insert_str(0, include_str!("word/tabs.typ"));
        r.out.source.insert_str(
            0,
            if word_layout {
                "#let word-layout = true\n"
            } else {
                "#let word-layout = false\n"
            },
        );
    }
    if body.descendants().any(|n| is(n, "sectPrChange")) {
        r.out.warnings.push("暂未还原节修订".into());
    }
    Ok(r.out)
}

impl<R: Read + Seek> Renderer<'_, '_, R> {
    fn inherit(&self, style: &mut Style, id: Option<&str>) {
        let mut chain = vec![];
        let mut id = id;
        while let Some(&n) = id.and_then(|s| self.styles.get(s)) {
            if chain.contains(&n) || chain.len() >= 32 {
                break;
            }
            chain.push(n);
            id = val(n, "basedOn");
        }
        for n in chain.into_iter().rev() {
            for props in n.children().filter(|p| is(*p, "pPr") || is(*p, "rPr")) {
                style.apply(props);
            }
        }
    }

    fn blocks(&mut self, parent: Node) -> Result<String> {
        Ok(parent
            .children()
            .filter(Node::is_element)
            .map(|n| self.block(n))
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n"))
    }

    fn block(&mut self, n: Node) -> Result<String> {
        match n.tag_name().name() {
            "p" => self.paragraph(n),
            "tbl" => self.table(n),
            "sdt" | "sdtContent" | "customXml" => self.blocks(n),
            "altChunk" => {
                self.out.warnings.push("未导入外部文档片段".into());
                Ok(String::new())
            }
            _ => Ok(String::new()),
        }
    }
    fn paragraph(&mut self, p: Node) -> Result<String> {
        let ir::Paragraph { mut style, items } = self.parse_paragraph(p);
        let in_cell = p.ancestors().any(|n| is(n, "tc"));
        let mut s = self.emit_inline(items, in_cell)?;
        if s.contains('\0') {
            s = style.paragraph.tabs(&s, self.tab_step);
        }
        if self.word_layout && !self.in_part && s.is_empty() {
            if child(p, "pPr").and_then(|n| child(n, "sectPr")).is_some() {
                return Ok(String::new());
            }
            if !self.cjk || self.line_grid.is_some() {
                s = "#text(\"\u{200b}\")".into();
            }
        }
        if s.is_empty() {
            return Ok(if self.cjk {
                "#v(1em)"
            } else {
                "#text(\"\u{200b}\")"
            }
            .into());
        }
        if let Some(pitch) = self.line_grid
            && !self.in_part
        {
            let tall = p.descendants().any(|n| {
                is(n, "rFonts")
                    && attr(n, "ascii").is_some_and(|f| matches!(f, "微软雅黑" | "Microsoft YaHei"))
            });
            let step = if tall { pitch * 2. } else { pitch };
            s = format!(
                "#block(above: 0pt, below: 0pt)[#let pitch = {step}pt\n#set par(leading: 0pt)\n#set text(top-edge: 0.75 * pitch, bottom-edge: -0.25 * pitch)\n{s}]"
            );
        }
        if let Some(id) = style.list {
            s = self.list(id, style.level, s);
        }
        if let Some(level) = style.heading {
            s = format!("#heading(level: {level})[{s}]");
        }
        match style.align.as_deref() {
            Some("center") => s = format!("#align(center)[{s}]"),
            Some("right" | "end") => s = format!("#align(right)[{s}]"),
            Some("both") => s = format!("#[#set par(justify: true)\n{s}]"),
            _ => {}
        }
        if self.word_layout
            && self.running_part
            && let Some(align @ ("right" | "center" | "left")) = child(p, "pPr")
                .and_then(|n| child(n, "framePr"))
                .and_then(|f| attr(f, "xAlign"))
        {
            s = format!("#place({align})[{s}]");
        }
        if !self.in_part {
            style.paragraph.sticky = self.word_layout && style.keep_next;
            style.paragraph.word_cjk = self.word_layout && self.cjk;
            let first = style.page_break || p.prev_sibling_element().is_none();
            let cell = p.parent().is_some_and(|n| is(n, "tc"));
            s = style
                .paragraph
                .wrap(s, style.size.unwrap_or(22), first, cell, self.cjk);
        }
        if style.page_break && !in_cell {
            s.insert_str(0, "#pagebreak(weak: true)\n");
        }
        Ok(s)
    }
    fn emit_inline(&mut self, items: Vec<ir::Inline>, in_cell: bool) -> Result<String> {
        use ir::Inline::*;
        let mut s = String::new();
        for item in items {
            match item {
                Text(value, style) => s.push_str(&style.format(literal(&value))),
                PageBreak if in_cell => {
                    self.out.warnings.push("单元格内分页符已转为换行".into());
                    s.push_str("#linebreak()");
                }
                PageBreak => s.push_str("#pagebreak()"),
                LineBreak => s.push_str("#linebreak()"),
                Tab(true) => s.push('\0'),
                Tab(false) => s.push_str("#h(2em)"),
                PageNumber => s.push_str("#context counter(page).display(\"1\")"),
                PageCount => s.push_str("#context str(counter(page).final().first())"),
                Note(n) => s.push_str(&self.note(n)?),
                Equation(n) => s.push_str(&complex::equation(n, &mut self.out.warnings)),
                Link(url, body) => {
                    let text = self.emit_inline(body, in_cell)?;
                    if let Some(url) = url {
                        s.push_str(&format!("#link({})[{text}]", quoted(&url)));
                    } else {
                        s.push_str(&text);
                    }
                }
                Drawing(n) => {
                    if let Some(content) = n.descendants().find(|x| is(*x, "txbxContent")) {
                        let width = n
                            .descendants()
                            .find(|x| is(*x, "extent"))
                            .and_then(|x| number(x, "cx"))
                            .map(|v| format!("width: {:.3}pt, ", v as f64 / 12700.))
                            .unwrap_or_default();
                        let text = self.blocks(content)?;
                        let frame = format!(
                            "#block({width}inset: (x: 7.2pt, y: 3.6pt))[#align(left)[{text}]]"
                        );
                        s.push_str(&complex::anchor(n, frame, &mut self.out.warnings));
                    } else if is(n, "drawing") {
                        s.push_str(&self.image(n)?);
                    } else {
                        self.out.warnings.push("暂未还原 VML 图形".into());
                    }
                }
            }
        }
        Ok(s)
    }
    fn image(&mut self, n: Node) -> Result<String> {
        if let Some(content) = self.drawing_data(n) {
            return Ok(content);
        }
        let target = n
            .descendants()
            .find(|x| is(*x, "blip"))
            .and_then(|x| attr(x, "embed"))
            .and_then(|id| self.rels.get(id));
        let path = target
            .map(|s| {
                if let Some(absolute) = s.strip_prefix('/') {
                    absolute.to_owned()
                } else {
                    format!("word/{s}")
                }
            })
            .unwrap_or_default();
        let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        if !path.starts_with("word/media/")
            || path.contains("..")
            || !matches!(
                ext.as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp"
            )
        {
            self.out
                .warnings
                .push("无法还原绘图或图片，已插入占位符".into());
            return Ok("【图片】".into());
        }
        let name = if let Some(name) = self.images.get(&path) {
            name.clone()
        } else {
            let name = format!("assets/image-{}.{}", self.images.len() + 1, ext);
            self.out
                .assets
                .insert(name.clone(), self.package.part(&path)?);
            self.images.insert(path, name.clone());
            name
        };
        let mut args = vec![quoted(&name)];
        if let Some(size) = n.descendants().find(|x| is(*x, "extent")) {
            for (key, dim) in [("cx", "width"), ("cy", "height")] {
                if let Some(v) = number(size, key).filter(|v| *v > 0) {
                    args.push(format!("{dim}: {:.3}pt", v as f64 / 12700.));
                }
            }
        }
        Ok(complex::anchor(
            n,
            format!("#image({})", args.join(", ")),
            &mut self.out.warnings,
        ))
    }

    fn table(&mut self, t: Node) -> Result<String> {
        struct Cell {
            span: usize,
            height: usize,
            preferred: Option<u32>,
            body: String,
        }
        let mut cells: Vec<Cell> = vec![];
        let mut rows = vec![];
        let mut heights = vec![];
        let mut active: HashMap<(usize, usize), usize> = HashMap::new();
        let mut cols = 0;
        // Unwrap content controls without crossing into a nested table.
        fn members<'a>(parent: Node<'a, 'a>, name: &str) -> Vec<Node<'a, 'a>> {
            let mut result = Vec::new();
            for n in parent.children().filter(Node::is_element) {
                if is(n, name) {
                    result.push(n);
                } else if matches!(n.tag_name().name(), "sdt" | "sdtContent" | "customXml") {
                    result.extend(members(n, name));
                }
            }
            result
        }
        let mut omissions = Vec::new();
        let mut headers = 0;
        for row in members(t, "tr") {
            let mut next = HashMap::new();
            let props = child(row, "trPr");
            if rows.len() == headers
                && props
                    .and_then(|p| child(p, "tblHeader"))
                    .is_some_and(enabled)
            {
                headers += 1;
            }
            let omitted = |k: &str| {
                props
                    .and_then(|n| val(n, k))
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0)
                    .min(512)
            };
            let before = omitted("gridBefore");
            let mut width = before;
            let height = props
                .and_then(|n| child(n, "trHeight"))
                .filter(|n| attr(*n, "hRule") != Some("auto"));
            let value = height.and_then(|n| number(n, "val")).filter(|v| *v > 0);
            let exact = height.is_some_and(|n| attr(n, "hRule") == Some("exact"));
            heights.push(if exact {
                value
                    .map(|v| format!("{}pt", v as f64 / 20.))
                    .unwrap_or("auto".into())
            } else {
                "auto".into()
            });
            let first = cells.len();
            for cell in members(row, "tc") {
                let props = child(cell, "tcPr");
                let span = props
                    .and_then(|n| val(n, "gridSpan"))
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(1)
                    .clamp(1, 256);
                let key = (width, span);
                width += span;
                if let Some(merge) = props.and_then(|p| child(p, "vMerge")) {
                    if attr(merge, "val") != Some("restart") {
                        if let Some(&index) = active.get(&key) {
                            cells[index].height += 1;
                            if cell.descendants().any(|x| is(x, "t") || is(x, "drawing")) {
                                cells[index].body.push_str("\n\n");
                                cells[index].body.push_str(&self.blocks(cell)?);
                            }
                            next.insert(key, index);
                            continue;
                        }
                        self.out
                            .warnings
                            .push("纵向合并缺少匹配的起始单元格".into());
                    }
                    next.insert(key, cells.len());
                }
                let mut body = self.blocks(cell)?;
                if !exact && let Some(v) = value {
                    body = format!("#box(width: 0pt, height: {}pt)[]{body}", v as f64 / 20.);
                }
                cells.push(Cell {
                    span,
                    height: 1,
                    preferred: props
                        .and_then(|p| child(p, "tcW"))
                        .filter(|n| attr(*n, "type") == Some("dxa"))
                        .and_then(|n| number(n, "w"))
                        .filter(|w| *w > 0),
                    body,
                });
            }
            let after = omitted("gridAfter");
            omissions.push(after);
            cols = cols.max(width + after);
            active = next;
            rows.push((before, width, first..cells.len()));
        }
        if cols == 0 {
            return Ok(String::new());
        }
        anyhow::ensure!(cols <= 512 && rows.len() * cols <= 200_000, "表格过大");
        let widths: Option<Vec<_>> = child(t, "tblGrid")
            .into_iter()
            .flat_map(|g| g.children())
            .filter(|n| is(*n, "gridCol"))
            .map(|n| number(n, "w").filter(|w| *w > 0))
            .collect();
        let widths = widths.filter(|w| w.len() == cols);
        // A partial grid cannot be compacted without changing column identities.
        // Prefer the first complete, unmerged row with absolute cell widths.
        let inferred = widths.is_none();
        let widths = widths.or_else(|| {
            rows.iter().find_map(|(_, _, range)| {
                let row = &cells[range.clone()];
                if row.len() != cols || row.iter().any(|cell| cell.span != 1) {
                    return None;
                }
                row.iter().map(|cell| cell.preferred).collect()
            })
        });
        let auto = self.word_layout
            && child(t, "tblPr").is_none()
            && rows
                .iter()
                .any(|(before, width, _)| *before > 0 || *width < cols);
        let spec = if auto {
            format!("({},)", vec!["auto"; cols].join(", "))
        } else if let Some(widths) = &widths {
            let lengths: Vec<_> = widths
                .iter()
                .map(|w| format!("{}pt", *w as f64 / 20.))
                .collect();
            format!("({},)", lengths.join(", "))
        } else {
            cols.to_string()
        };
        let props = child(t, "tblPr");
        let grid = props.is_some_and(|n| {
            val(n, "tblStyle") == Some("TableGrid") || child(n, "tblBorders").is_some()
        });
        let stroke = if grid { "0.5pt" } else { "none" };
        // Plain Latin cells have no paragraph wrapper to supply interline space.
        let use_margins = self.word_layout
            && inferred
            && widths.is_some()
            && grid
            && props
                .is_some_and(|n| child(n, "tblInd").is_none() && child(n, "tblCellMar").is_none());
        let inset = if auto || use_margins {
            "(x: 5.4pt, y: 0pt)"
        } else if !self.word_layout
            && !self.cjk
            && !cells.iter().any(|c| c.body.contains("#block("))
        {
            "(x: 0pt, y: 0.20em)"
        } else {
            "0pt"
        };
        let mut s = format!("#table(\n  columns: {spec},\n  inset: {inset}, stroke: {stroke},\n");
        if heights.iter().any(|v| v != "auto") {
            s.push_str(&format!("  rows: ({},),\n", heights.join(", ")));
        }
        if headers > 0 {
            s.push_str("  table.header(\n");
        }
        for (index, (before, width, range)) in rows.into_iter().enumerate() {
            // Mark omitted grid slots explicitly. An empty Word cell is distinct.
            let mut items = vec![
                r#"table.cell(stroke: none, metadata("typst-more:gridBefore"))"#
                    .to_owned();
                before
            ];
            for cell in &cells[range] {
                let mut args = vec![];
                if cell.span > 1 {
                    args.push(format!("colspan: {}", cell.span));
                }
                if cell.height > 1 {
                    args.push(format!("rowspan: {}", cell.height));
                }
                let prefix = if args.is_empty() {
                    String::new()
                } else {
                    format!("table.cell({})", args.join(", "))
                };
                items.push(format!("{prefix}[{}]", cell.body));
            }
            let after = omissions[index];
            items.extend((width + after..cols).map(|_| "[]".to_owned()));
            items.extend((0..after).map(|_| {
                r#"table.cell(stroke: none, metadata("typst-more:gridAfter"))"#.to_owned()
            }));
            if !items.is_empty() {
                s.push_str(&format!("  {},\n", items.join(", ")));
            }
            if index + 1 == headers {
                s.push_str("  ),\n");
            }
        }
        s.push(')');
        if use_margins {
            s = format!("#pad(left: -5.4pt, right: -5.4pt)[{s}]");
        }
        Ok(s)
    }
}

#[cfg(test)]
mod tests;
