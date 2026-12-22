//! Convert between Markdown and Typst.
mod import;
pub use import::import;
mod math;

use anyhow::{Context, Result, bail};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::collections::BTreeMap;
use typst_html::{HtmlAttr, HtmlDocument, HtmlElement, HtmlNode, attr, tag};

/// Prepend to the entry source before compiling an editor's HTML target to
/// retain drawings as frames. The standalone [`export`] does this automatically.
pub const DRAWING_RULES: &str = include_str!("markdown/drawings.typ");

/// How to include image data in the output.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImageMode {
    /// Write relative paths and return the corresponding files in the assets map.
    #[default]
    Separate,
    /// Embed image bytes in Typst or Base64 data URLs in Markdown.
    Inline,
}

#[derive(Debug, Default)]
pub struct Export {
    pub markdown: String,
    pub assets: BTreeMap<String, Vec<u8>>,
    pub warnings: Vec<String>,
}

/// Compile a standalone Typst source with its in-memory resources.
pub fn export(source: &str, assets: &BTreeMap<String, Vec<u8>>, mode: ImageMode) -> Result<Export> {
    let mut warnings = vec![];
    let doc = crate::compiler::html(source, assets, &mut warnings)?;
    let mut out = export_document(&doc, mode)?;
    warnings.append(&mut out.warnings);
    out.warnings = warnings;
    Ok(out)
}

/// Convert an editor's existing HTML target without compiling again.
pub fn export_document(doc: &HtmlDocument, mode: ImageMode) -> Result<Export> {
    let mut writer = Writer {
        mode,
        out: Export::default(),
        images: BTreeMap::new(),
        notes: BTreeMap::new(),
    };
    let md = writer.children(doc.root())?;
    writer.out.markdown = md.trim().to_owned();
    if !writer.out.markdown.is_empty() {
        writer.out.markdown.push('\n')
    }
    Ok(writer.out)
}

struct Writer {
    mode: ImageMode,
    out: Export,
    images: BTreeMap<String, String>,
    notes: BTreeMap<String, usize>,
}

fn get(e: &HtmlElement, key: HtmlAttr) -> &str {
    e.attrs.get(key).map_or("", |v| v.as_str())
}

fn elements(e: &HtmlElement) -> impl Iterator<Item = &HtmlElement> {
    e.children.iter().filter_map(|n| {
        if let HtmlNode::Element(el) = n {
            Some(el)
        } else {
            None
        }
    })
}

fn plain(e: &HtmlElement) -> String {
    let mut s = String::new();
    for n in &e.children {
        match n {
            HtmlNode::Text(t, _) => s.push_str(t),
            HtmlNode::Element(el) => s.push_str(&plain(el)),
            _ => {}
        }
    }
    s
}

fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '&' => out.push_str("&amp;"),
            '\\' | '*' | '_' | '[' | ']' | '`' | '~' | '$' | '#' | '>' => {
                out.push('\\');
                out.push(c)
            }
            _ => out.push(c),
        }
    }
    out
}

fn destination(s: &str) -> String {
    s.replace(' ', "%20")
        .replace('(', "%28")
        .replace(')', "%29")
        .replace('<', "%3C")
        .replace('>', "%3E")
        .replace('\n', "%0A")
        .replace('\r', "%0D")
}

fn block(s: &str) -> String {
    if s.trim().is_empty() {
        String::new()
    } else {
        format!("\n\n{}\n\n", s.trim())
    }
}

fn code(s: &str, language: Option<&str>) -> String {
    let longest = s.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    if let Some(lang) = language {
        let fence = "`".repeat(3.max(longest + 1));
        let lang = lang.split(['`', '\n', '\r']).next().unwrap_or_default();
        block(&format!("{fence}{lang}\n{s}\n{fence}"))
    } else {
        let fence = "`".repeat(longest + 1);
        let pad = if s.starts_with('`')
            || s.ends_with('`')
            || s.starts_with(' ') && s.ends_with(' ') && !s.trim().is_empty()
        {
            " "
        } else {
            ""
        };
        format!("{fence}{pad}{s}{pad}{fence}")
    }
}

impl Writer {
    fn image(&mut self, src: &str, alt: &str) -> Result<String> {
        let url = if let Some((mime, data)) = src
            .strip_prefix("data:")
            .and_then(|s| s.split_once(";base64,"))
        {
            let ext = match mime {
                "image/png" => "png",
                "image/jpeg" => "jpg",
                "image/svg+xml" => "svg",
                "image/gif" => "gif",
                "image/webp" => "webp",
                _ => bail!("Unsupported image MIME type: {mime}"),
            };
            if self.mode == ImageMode::Inline {
                src.to_owned()
            } else if let Some(path) = self.images.get(src) {
                path.clone()
            } else {
                let path = format!("assets/image-{}.{ext}", self.images.len() + 1);
                self.out.assets.insert(
                    path.clone(),
                    STANDARD.decode(data).context("Invalid image data")?,
                );
                self.images.insert(src.to_owned(), path.clone());
                path
            }
        } else if self.mode == ImageMode::Inline {
            bail!("Cannot embed an external image. Supply image bytes through Typst image().")
        } else {
            self.out
                .warnings
                .push("External image reference retained".into());
            destination(src)
        };
        Ok(format!("![{}]({url})", escape(alt)))
    }

    fn children(&mut self, e: &HtmlElement) -> Result<String> {
        let mut result = String::new();
        for node in &e.children {
            let part = match node {
                HtmlNode::Tag(_) => continue,
                HtmlNode::Text(t, _) => escape(t),
                HtmlNode::Element(el) => self.element(el)?,
                HtmlNode::Frame(f) => {
                    let svg = crate::vector::html_svg(&f.inner);
                    let image = self.image(
                        &format!("data:image/svg+xml;base64,{}", STANDARD.encode(svg)),
                        "",
                    )?;
                    if f.css
                        .iter()
                        .any(|p| p.name == "display" && p.value == "block")
                    {
                        block(&image)
                    } else {
                        image
                    }
                }
            };
            if result.ends_with("\n\n") {
                result.push_str(part.trim_start_matches('\n'))
            } else {
                result.push_str(&part)
            }
        }
        Ok(result)
    }

    fn note(&mut self, id: &str) -> usize {
        let next = self.notes.len() + 1;
        *self.notes.entry(id.to_owned()).or_insert(next)
    }

    fn element(&mut self, e: &HtmlElement) -> Result<String> {
        let role = get(e, attr::role);
        if role == "doc-noteref" {
            let id = elements(e)
                .next()
                .map(|a| get(a, attr::href).trim_start_matches('#'))
                .unwrap_or_default();
            return Ok(format!("[^{}]", self.note(id)));
        }
        if role == "doc-backlink" {
            return Ok(String::new());
        }
        if role == "doc-endnotes" {
            let mut notes = vec![];
            for item in elements(e)
                .flat_map(elements)
                .filter(|el| el.tag == tag::li)
            {
                let number = self.note(get(item, attr::id));
                let body = self.children(item)?;
                notes.push(format!(
                    "[^{number}]: {}",
                    body.trim().replace('\n', "\n    ")
                ));
            }
            return Ok(block(&notes.join("\n\n")));
        }
        let name = e.tag.resolve();
        match name.as_str() {
            "head" | "style" | "script" | "template" => return Ok(String::new()),
            "img" => return self.image(get(e, attr::src), get(e, attr::alt)),
            "br" => return Ok("  \n".into()),
            "hr" => return Ok(block("---")),
            "code" => return Ok(code(&plain(e), None)),
            "pre" => {
                let lang = elements(e)
                    .next()
                    .and_then(|c| {
                        c.attrs
                            .0
                            .iter()
                            .find(|(k, _)| k.resolve().as_str() == "data-lang")
                    })
                    .map_or("", |(_, v)| v.as_str());
                return Ok(code(&plain(e), Some(lang)));
            }
            "ul" | "ol" => return self.list(e),
            "table" => return self.table(e),
            "math" => return Ok(math::render(e, &mut self.out.warnings)),
            _ => {}
        }
        let s = self.children(e)?;
        let body = s.trim();
        Ok(match name.as_str() {
            "p" | "figure" | "figcaption" | "section" | "div" | "article" => block(body),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level = (name.as_bytes()[1] - b'1').max(1);
                let id = get(e, attr::id);
                let anchor = if id.is_empty() {
                    String::new()
                } else {
                    format!(
                        "<a id=\"{}\"></a>\n\n",
                        id.replace('&', "&amp;")
                            .replace('"', "&quot;")
                            .replace('<', "&lt;")
                            .replace('>', "&gt;")
                    )
                };
                block(&format!("{anchor}{} {body}", "#".repeat(level.into())))
            }
            "strong" | "b" => format!("**{s}**"),
            "em" | "i" => format!("*{s}*"),
            "s" | "del" => format!("~~{s}~~"),
            "a" if !get(e, attr::href).is_empty() => {
                format!("[{body}]({})", destination(get(e, attr::href)))
            }
            "blockquote" => block(&format!("> {}", body.replace('\n', "\n> "))),
            _ => s,
        })
    }

    fn list(&mut self, e: &HtmlElement) -> Result<String> {
        let mut items = vec![];
        let mut index = get(e, attr::start).parse::<usize>().unwrap_or(1);
        for li in elements(e).filter(|el| el.tag == tag::li) {
            let marker = if e.tag == tag::ol {
                index = get(li, attr::value).parse().unwrap_or(index);
                format!("{index}. ")
            } else {
                "- ".into()
            };
            let indent = format!("\n{}", " ".repeat(marker.len()));
            let content = self.children(li)?;
            items.push(format!("{marker}{}", content.trim().replace('\n', &indent)));
            index = index.saturating_add(1);
        }
        Ok(block(&items.join("\n")))
    }

    fn table(&mut self, e: &HtmlElement) -> Result<String> {
        let mut rows = vec![];
        // For each column, track the first row below a spanning cell.
        let mut occupied_until = Vec::new();
        for row in elements(e).flat_map(|el| {
            if el.tag == tag::tr {
                vec![el]
            } else {
                elements(el).filter(|r| r.tag == tag::tr).collect()
            }
        }) {
            let mut cells = vec![];
            for cell in elements(row).filter(|el| el.tag == tag::td || el.tag == tag::th) {
                while occupied_until
                    .get(cells.len())
                    .is_some_and(|&end| end > rows.len())
                {
                    cells.push(String::new());
                }
                let span = |key| get(cell, key).parse::<usize>().unwrap_or(1).max(1);
                let width = span(attr::colspan);
                let height = span(attr::rowspan);
                anyhow::ensure!(width <= 1000, "HTML colspan exceeds 1000");
                let end = cells.len() + width;
                if width > 1 || height > 1 {
                    self.out
                        .warnings
                        .push("Merged table cell flattened for Markdown".into());
                    occupied_until.resize(occupied_until.len().max(end), 0);
                    occupied_until[cells.len()..end].fill(rows.len().saturating_add(height));
                }
                cells.push(
                    self.children(cell)?
                        .trim()
                        .replace('|', "\\|")
                        .replace('\n', "<br>"),
                );
                cells.resize(end, String::new());
            }
            rows.push(cells);
        }
        let width = rows.iter().map(Vec::len).max().unwrap_or(0);
        if width == 0 {
            return Ok(String::new());
        }
        rows.insert(1, vec!["---".into(); width]);
        let lines = rows
            .into_iter()
            .map(|mut cells| {
                cells.resize(width, String::new());
                format!("| {} |", cells.join(" | "))
            })
            .collect::<Vec<_>>();
        Ok(block(&lines.join("\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merged_cells_keep_following_columns_aligned() {
        let result = export(
            "#table(columns:3,table.cell(colspan:2,rowspan:2)[A],[B],[C])",
            &Default::default(),
            ImageMode::Inline,
        )
        .unwrap();
        assert_eq!(
            result.markdown,
            "| A |  | B |\n| --- | --- | --- |\n|  |  | C |\n"
        );
    }

    #[test]
    fn remote_images_are_never_fetched() {
        let img = HtmlElement::new(tag::img).with_attr(attr::src, "https://example.org/a.png");
        let mut doc = crate::compiler::html("", &Default::default(), &mut vec![]).unwrap();
        doc.root_mut().children.push(HtmlNode::Element(img));
        assert!(export_document(&doc, ImageMode::Inline).is_err());
        assert!(
            export_document(&doc, ImageMode::Separate)
                .unwrap()
                .markdown
                .contains("https://example.org/a.png")
        );
    }

    #[test]
    fn code_blocks_and_inline_formatting() {
        let md = export(
            "*bold* _em_ #strike[del] `inline`\n\n```rust\nlet x = 1;\n```",
            &Default::default(),
            ImageMode::Inline,
        )
        .unwrap()
        .markdown;
        assert_eq!(
            md,
            "**bold** *em* ~~del~~ `inline`\n\n```rust\nlet x = 1;\n```\n"
        );
    }

    #[test]
    fn floating_images_keep_their_content() {
        let source = r#"#place(right)[#image(bytes("<svg xmlns='http://www.w3.org/2000/svg' width='2' height='2'/>"),format:"svg")]"#;
        let md = export(source, &Default::default(), ImageMode::Inline).unwrap();
        assert!(md.markdown.contains("data:image/svg+xml;base64,"));
    }

    #[test]
    fn code_preserves_backticks() {
        assert_eq!(code("a`b", None), "``a`b``");
        assert_eq!(code("```", Some("typ")).trim(), "````typ\n```\n````");
    }

    #[test]
    fn tables_escape_pipes_and_lists_indent() {
        let md = export(
            r#"#table(columns:2,table.header([A],[B]),[a|b],[*c*])

- top
  - nested
+ first
+ second"#,
            &Default::default(),
            ImageMode::Separate,
        )
        .unwrap()
        .markdown;
        assert!(
            md.contains("| A | B |\n| --- | --- |\n| a\\|b | **c** |"),
            "{md}"
        );
        assert!(md.contains("  - nested"), "{md}");
        assert!(md.contains("1. first\n2. second"), "{md}");
    }

    #[test]
    fn separate_drawing_blocks_do_not_run_together() {
        let out = export(
            "#circle(radius:5pt)\n\n#rect(width:8pt,height:6pt)",
            &Default::default(),
            ImageMode::Separate,
        )
        .unwrap();
        assert_eq!(
            out.markdown,
            "![](assets/image-1.svg)\n\n![](assets/image-2.svg)\n"
        );
    }
}
