use super::ImageMode;
use crate::{
    Conversion,
    compiler::{self, literal, quoted},
};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use percent_encoding::percent_decode_str;
use pulldown_cmark::{Alignment, CodeBlockKind, Event, Options, Parser, Tag};
use std::{collections::BTreeMap, fmt::Write};
use typst::visualize::{ExchangeFormat, ImageFormat, RasterFormat, VectorFormat};

/// Import Markdown and validate the generated project by compiling it in memory.
/// Images are resolved exclusively from data URLs and the supplied resource map.
/// Missing references are kept as text with a warning. Invalid embedded data fails.
pub fn import(
    markdown: &str,
    assets: &BTreeMap<String, Vec<u8>>,
    mode: ImageMode,
) -> Result<Conversion> {
    let opts = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_MATH;
    let nodes = parse(&mut Parser::new_ext(markdown, opts), 0)?;
    let mut writer = Writer {
        mode,
        assets,
        definitions: BTreeMap::new(),
        references: BTreeMap::new(),
        note_depth: 0,
        images: BTreeMap::new(),
        prelude: String::new(),
        out: Conversion::default(),
    };
    writer.collect_notes(&nodes);
    let body = writer.render(&nodes)?;
    writer.out.source = writer.prelude;
    writer.out.source.push_str(body.trim());
    writer.out.source.push('\n');
    let mut out = writer.out;
    compiler::compile(&out.source, &out.assets, false, &mut out.warnings)?;
    Ok(out)
}

struct Node<'a> {
    event: Event<'a>,
    children: Vec<Node<'a>>,
}

fn parse<'a>(parser: &mut Parser<'a>, depth: usize) -> Result<Vec<Node<'a>>> {
    ensure!(depth <= 96, "Markdown nesting exceeds 96 levels");
    let mut nodes = vec![];
    while let Some(event) = parser.next() {
        let children = match event {
            Event::End(_) => break,
            Event::Start(_) => parse(parser, depth + 1)?,
            _ => vec![],
        };
        nodes.push(Node { event, children });
    }
    Ok(nodes)
}

fn plain(nodes: &[Node]) -> String {
    let mut s = String::new();
    for n in nodes {
        match &n.event {
            Event::Code(v)
            | Event::Text(v)
            | Event::Html(v)
            | Event::InlineHtml(v)
            | Event::InlineMath(v)
            | Event::DisplayMath(v) => s.push_str(v),
            Event::SoftBreak | Event::HardBreak => s.push(' '),
            _ => s.push_str(&plain(&n.children)),
        }
    }
    s
}

struct Writer<'a> {
    mode: ImageMode,
    assets: &'a BTreeMap<String, Vec<u8>>,
    definitions: BTreeMap<String, &'a [Node<'a>]>,
    references: BTreeMap<String, usize>,
    note_depth: usize,
    images: BTreeMap<Vec<u8>, String>,
    prelude: String,
    out: Conversion,
}

impl<'a> Writer<'a> {
    fn collect_notes(&mut self, nodes: &'a [Node<'a>]) {
        for node in nodes {
            if let Event::Start(Tag::FootnoteDefinition(id)) = &node.event {
                self.definitions.insert(id.to_lowercase(), &node.children);
            }
            self.collect_notes(&node.children);
        }
    }

    fn render(&mut self, nodes: &[Node]) -> Result<String> {
        let mut s = String::new();
        for node in nodes {
            let children = &node.children;
            match &node.event {
                Event::Start(tag) => s.push_str(&self.container(tag, children)?),
                Event::Text(t) => s.push_str(&literal(t)),
                Event::Code(t) => s.push_str(&format!("#raw({})", quoted(t))),
                Event::SoftBreak => s.push(' '),
                Event::HardBreak => s.push_str("#linebreak()"),
                Event::Rule => s.push_str("\n\n#line(length: 100%)\n\n"),
                Event::TaskListMarker(done) => s.push_str(if *done { "☑ " } else { "☐ " }),
                Event::FootnoteReference(id) => s.push_str(&self.note(&id.to_lowercase())?),
                Event::Html(t) | Event::InlineHtml(t) => s.push_str(&self.html(t)?),
                Event::InlineMath(t) | Event::DisplayMath(t) => {
                    s.push_str(&self.math(t, matches!(node.event, Event::DisplayMath(_))))
                }
                Event::End(_) => unreachable!("parser consumes closing tags"),
            }
        }
        Ok(s)
    }

    fn container(&mut self, tag: &Tag, children: &[Node]) -> Result<String> {
        Ok(match tag {
            Tag::FootnoteDefinition(_) => String::new(),
            Tag::Paragraph => format!("{}\n\n", self.render(children)?),
            Tag::Heading { level, .. } => format!(
                "#heading(level: {})[{}]\n\n",
                *level as u8,
                self.render(children)?
            ),
            Tag::BlockQuote(_) => {
                format!("#quote(block:true)[{}]\n\n", self.render(children)?.trim())
            }
            Tag::Strong => format!("#strong[{}]", self.render(children)?),
            Tag::Emphasis => format!("#emph[{}]", self.render(children)?),
            Tag::Strikethrough => format!("#strike[{}]", self.render(children)?),
            Tag::Link { dest_url, .. } => {
                format!("#link({})[{}]", quoted(dest_url), self.render(children)?)
            }
            Tag::Image { dest_url, .. } => self.image(dest_url, &plain(children))?,
            Tag::CodeBlock(kind) => {
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => {
                        info.split([',', ' ', '\t']).next().unwrap_or_default()
                    }
                    _ => "",
                };
                let body = plain(children);
                format!(
                    "#raw({},block:true,lang:{})\n\n",
                    quoted(body.strip_suffix('\n').unwrap_or(&body)),
                    quoted(lang)
                )
            }
            Tag::List(start) => {
                let mut list = if let Some(n) = start {
                    format!("#enum(start:{n},")
                } else {
                    "#list(".into()
                };
                for item in children {
                    let body = self.render(&item.children)?;
                    list.push_str(&format!("[{}],", body.trim()));
                }
                list.push_str(")\n\n");
                list
            }
            Tag::Table(align) => {
                let aligns = align
                    .iter()
                    .map(|a| match a {
                        Alignment::Right => "right",
                        Alignment::Center => "center",
                        _ => "left",
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                let mut table = format!("#table(columns:{},align:({aligns},),\n", align.len());
                for row in children {
                    let header = matches!(row.event, Event::Start(Tag::TableHead));
                    if header {
                        table.push_str("table.header(")
                    }
                    for cell in &row.children {
                        table.push_str(&format!("[{}],", self.render(&cell.children)?));
                    }
                    if header {
                        table.push_str("),")
                    }
                    table.push('\n');
                }
                table.push_str(")\n\n");
                table
            }
            Tag::HtmlBlock => self.html(&plain(children))?,
            _ => self.render(children)?,
        })
    }

    fn note(&mut self, id: &str) -> Result<String> {
        if let Some(n) = self.references.get(id) {
            return Ok(format!("#footnote(<md-note-{n}>)"));
        }
        let Some(&nodes) = self.definitions.get(id) else {
            return Ok(literal(&format!("[^{id}]")));
        };
        let n = self.references.len() + 1;
        self.references.insert(id.to_owned(), n);
        ensure!(self.note_depth < 16, "Footnote nesting exceeds 16 levels");
        self.note_depth += 1;
        let body = self.render(nodes)?;
        self.note_depth -= 1;
        Ok(format!("#footnote[{}]<md-note-{n}>", body.trim()))
    }

    fn math(&mut self, input: &str, display: bool) -> String {
        // Keep converted math inside its delimiters. Never allow an escape to Typst code.
        if let Ok(expr) = mitex::convert_math_no_macro(input, None) {
            let expr = expr.trim();
            if !expr.is_empty()
                && !expr.contains(['#', '$'])
                && !expr.contains("//")
                && !expr.contains("/*")
            {
                return if display {
                    format!("\n\n$ {expr} $\n\n")
                } else {
                    format!("${expr}$")
                };
            }
        }
        self.out
            .warnings
            .push("Unsupported LaTeX preserved as raw text".into());
        format!("#raw({},block:{display})", quoted(input))
    }

    fn html(&mut self, html: &str) -> Result<String> {
        let text = html.trim();
        if matches!(text, "<br>" | "<br/>" | "<br />") {
            return Ok("#linebreak()".into());
        }
        if text.starts_with("<img ") {
            let mut xml = text.to_owned();
            if xml.ends_with('>') && !xml.ends_with("/>") {
                xml.insert(xml.len() - 1, '/')
            }
            if let Ok(doc) = roxmltree::Document::parse(&xml) {
                let img = doc.root_element();
                if let Some(src) = img.attribute("src") {
                    return self.image(src, img.attribute("alt").unwrap_or_default());
                }
            }
        }
        if text.starts_with("<!--") && text.ends_with("-->") {
            return Ok(String::new());
        }
        Ok(literal(html))
    }

    fn image(&mut self, url: &str, alt: &str) -> Result<String> {
        let data = if let Some(uri) = url.strip_prefix("data:") {
            let (meta, payload) = uri.split_once(',').context("Missing data URL payload")?;
            ensure!(meta.starts_with("image/"), "Expected image data URL");
            let payload = percent_decode_str(payload).collect::<Vec<_>>();
            if meta.ends_with(";base64") {
                STANDARD.decode(payload).context("Invalid Base64 image")?
            } else {
                payload
            }
        } else {
            let key = percent_decode_str(url.trim_start_matches("./")).decode_utf8()?;
            let Some(data) = self
                .assets
                .get(url)
                .or_else(|| self.assets.get(key.as_ref()))
            else {
                self.out.warnings.push(format!("Missing image: {url}"));
                return Ok(literal(&format!("![{alt}]({url})")));
            };
            data.clone()
        };
        let src = if let Some(src) = self.images.get(&data) {
            src.clone()
        } else {
            let ext = match ImageFormat::detect(&data) {
                Some(ImageFormat::Vector(VectorFormat::Svg)) => "svg",
                Some(ImageFormat::Raster(RasterFormat::Exchange(fmt))) => match fmt {
                    ExchangeFormat::Png => "png",
                    ExchangeFormat::Jpg => "jpg",
                    ExchangeFormat::Webp => "webp",
                    ExchangeFormat::Gif => "gif",
                },
                _ => bail!("Unsupported image format"),
            };
            let n = self.images.len() + 1;
            let src = match self.mode {
                ImageMode::Inline => {
                    let var = format!("md-image-{n}");
                    if ext == "svg"
                        && let Ok(svg) = std::str::from_utf8(&data)
                    {
                        writeln!(self.prelude, "#let {var} = bytes({})", quoted(svg))?;
                    } else {
                        write!(self.prelude, "#let {var} = bytes((")?;
                        for byte in &data {
                            write!(self.prelude, "{byte},")?;
                        }
                        self.prelude.push_str("))\n");
                    }
                    var
                }
                ImageMode::Separate => {
                    let path = format!("assets/image-{n}.{ext}");
                    self.out.assets.insert(path.clone(), data.clone());
                    quoted(&path)
                }
            };
            self.images.insert(data, src.clone());
            src
        };
        Ok(format!("#image({src},alt:{})", quoted(alt)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_image_in_table_keeps_its_bytes() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"/>"#;
        let files = BTreeMap::from([("img/ferris/icon.svg".into(), svg.to_vec())]);
        let doc = import(
            "| Image |\n| --- |\n| <img src=\"img/ferris/icon.svg\" alt=\"icon\"/> |",
            &files,
            ImageMode::Separate,
        )
        .unwrap();
        assert_eq!(doc.assets["assets/image-1.svg"], svg);
        assert!(doc.source.contains("#image("));
    }

    #[test]
    fn text_cannot_execute_typst() {
        let doc = import(
            r#"前缀 #panic("not code") ] #include "missing.typ" **粗体**"#,
            &Default::default(),
            ImageMode::Separate,
        )
        .unwrap();
        assert!(doc.source.contains("#strong[粗体]"));
    }

    #[test]
    fn task_markers_and_repeated_note() {
        let doc = import(
            "- [x] done\n- [ ] todo\n\nA[^n] B[^n]\n\n[^n]: one",
            &Default::default(),
            ImageMode::Inline,
        )
        .unwrap();
        for token in ["☑", "☐", "#footnote[one]", "#footnote(<md-note-1>)"] {
            assert!(doc.source.contains(token), "{}", doc.source);
        }
    }

    #[test]
    fn invalid_data_is_reported_and_remote_refs_do_not_fetch() {
        assert!(
            import(
                "![bad](data:image/png;base64,%%%)",
                &Default::default(),
                ImageMode::Separate
            )
            .is_err()
        );
        let doc = import(
            "![remote](https://example.org/image.png)",
            &Default::default(),
            ImageMode::Inline,
        )
        .unwrap();
        assert!(doc.assets.is_empty() && doc.warnings.iter().any(|s| s.contains("Missing image")));
        assert!(doc.source.contains("remote"));
    }

    #[test]
    fn unrecognized_math_keeps_the_latex() {
        let doc = import(
            r"$\doesnotexist{z}$",
            &Default::default(),
            ImageMode::Separate,
        )
        .unwrap();
        assert!(
            doc.source.contains("doesnotexist") && doc.source.contains("#raw"),
            "{}",
            doc.source
        );
    }
}
