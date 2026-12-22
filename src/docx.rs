//! Export final Typst page frames as editable WordprocessingML.
mod drawing;
mod equation;
mod flow;
mod native;
mod numbering;
mod structure;
mod styles;
use anyhow::{Result, ensure};
use native::NoteFlow;
use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, Write},
    path::Path,
};
use structure::Structure;
use styles::Styles;
use typst::{
    layout::{Frame, FrameItem, Transform},
    syntax::Source,
    text::TextItem,
    visualize::{Geometry, ImageKind, Paint},
};
use typst_layout::PagedDocument;
use zip::{ZipWriter, write::SimpleFileOptions};

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;

pub struct Export {
    pub bytes: Vec<u8>,
    pub warnings: Vec<String>,
}

fn escape(s: &str) -> String {
    s.chars()
        .filter(|&c|matches!(c, '\t' | '\n' | '\r' | ' '..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}'))
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn color(p: &Paint) -> String {
    match p {
        Paint::Solid(c) => c.to_hex().trim_start_matches('#').chars().take(6).collect(),
        _ => "000000".into(),
    }
}
fn tw(pt: f64) -> i32 {
    (pt * 20.).round() as i32
}

struct Run<'a> {
    x: f64,
    y: f64,
    item: &'a TextItem,
    heading: Option<i64>,
    ordered: Option<bool>,
    paragraph: Option<usize>,
    hard_break: bool,
    mark: native::Mark,
    equation: Option<Box<equation::Equation>>,
}
#[derive(Default)]
struct Package {
    images: Vec<(String, Vec<u8>)>,
    warnings: Vec<String>,
    shape_id: usize,
    native: native::Native,
    numbering: numbering::Numbering,
    paragraphs: flow::Paragraphs,
}

impl Package {
    fn collect<'a>(
        &mut self,
        frame: &'a Frame,
        ts: Transform,
        runs: &mut Vec<Run<'a>>,
        art: &mut String,
        tags: &mut Structure,
    ) -> Result<()> {
        for (pos, item) in frame.items() {
            if let Some(skip) = tags.skip {
                if matches!(item, FrameItem::Tag(typst::introspection::Tag::End(id,..)) if *id==skip)
                {
                    tags.skip = None;
                }
                continue;
            }
            let p = pos.transform(ts);
            let (x, y) = (p.x.to_pt(), p.y.to_pt());
            if tags.equation.is_none()
                && !self.native.separator()
                && let Some((offset, page)) = crate::vector::word_page(item, ts)
            {
                self.vector_picture(p + offset, page, art)?;
                continue;
            }
            match item {
                FrameItem::Group(g) => {
                    let t = ts
                        .pre_concat(Transform::translate(pos.x, pos.y))
                        .pre_concat(g.transform);
                    self.collect(&g.frame, t, runs, art, tags)?;
                }
                FrameItem::Text(t) if !t.text.is_empty() => runs.push(Run {
                    x,
                    y,
                    item: t,
                    paragraph: self.paragraphs.record(),
                    hard_break: false,
                    equation: None,
                    mark: self.native.mark(&t.text),
                    ordered: tags.lists.last().map(|(_, ordered)| *ordered),
                    heading: tags.heading.map(|(_, n)| n),
                }),
                FrameItem::Link(dest, _) => self.native.link(dest, runs),
                FrameItem::Tag(tag) => {
                    use typst::introspection::Tag;
                    if tags.continuation
                        && let Tag::Start(c, _) = tag
                        && c.elem().name() == "artifact"
                        && matches!(c.field_by_name("kind"),Ok(typst::foundations::Value::Str(k)) if matches!(k.as_str(),"header"|"footer"))
                    {
                        tags.skip = Some(tag.location());
                        continue;
                    }
                    if let Tag::Start(c, _) = tag
                        && c.is::<typst::math::EquationElem>()
                        && tags.equation.is_none()
                    {
                        tags.equation =
                            equation::Capture::start(c, tag.location(), runs.len(), x, y);
                        if tags.equation.is_none() {
                            self.warnings
                                .push("不支持的公式结构或编号，保留定位文字与图形".into());
                        }
                    } else if tags.equation.as_ref().is_some_and(|eq| eq.matches(tag))
                        && let Some(eq) = tags.equation.take()
                    {
                        eq.finish(runs, Some((x, y)), tags.width);
                    }
                    self.native.tag(tag, runs.len());
                    self.paragraphs.tag(tag, frame.width().to_pt());
                    let count = tags.tables.len();
                    tags.tag(tag, x, y, runs, &mut self.warnings, &mut self.numbering);
                    if tags.tables.len() > count
                        && let Some(objects) = self.native.objects()
                    {
                        objects.tables.extend(tags.tables.drain(count..));
                    }
                }
                FrameItem::Image(image, size, _) => {
                    let ImageKind::Raster(r) = image.kind() else {
                        self.warnings.push("无法导出 PDF 或零尺寸矢量图".into());
                        continue;
                    };
                    let data = r.data().as_slice();
                    let ext = if data.starts_with(b"\x89PNG") {
                        "png"
                    } else if data.starts_with(&[255, 216]) {
                        "jpg"
                    } else if data.starts_with(b"GIF") {
                        "gif"
                    } else {
                        self.warnings.push("暂未导出此位图格式".into());
                        continue;
                    };
                    let id = self.media(ext, data.to_vec());
                    let (w, h) = (size.x.to_pt(), size.y.to_pt());
                    self.shape_id += 1;
                    let drawing = self
                        .native
                        .objects()
                        .map_or(&mut *art, |objects| &mut objects.drawing);
                    drawing.push_str(&format!(r#"<w:r><w:pict><v:rect id="s{}" style="position:absolute;margin-left:{x:.3}pt;margin-top:{y:.3}pt;width:{w:.3}pt;height:{h:.3}pt;mso-position-horizontal-relative:page;mso-position-vertical-relative:page" stroked="f"><v:imagedata r:id="rId{id}"/></v:rect></w:pict></w:r>"#,self.shape_id));
                }
                FrameItem::Shape(_, _) if tags.equation.is_some() || self.native.separator() => {
                    continue;
                }
                FrameItem::Shape(s, _) => {
                    let (w, h) = match s.geometry {
                        Geometry::Rect(size) => (size.x.to_pt(), size.y.to_pt()),
                        Geometry::Line(to) => (to.x.to_pt(), to.y.to_pt()),
                        _ => {
                            self.warnings.push("忽略无可见面积的曲线".into());
                            continue;
                        }
                    };
                    let fill = s.fill.as_ref().map_or_else(
                        || r#"filled="f""#.into(),
                        |p| format!("fillcolor=\"#{}\"", color(p)),
                    );
                    let stroke = s.stroke.as_ref().map_or_else(
                        || r#"stroked="f""#.into(),
                        |p| {
                            format!(
                                "strokecolor=\"#{}\" strokeweight=\"{:.3}pt\"",
                                color(&p.paint),
                                p.thickness.to_pt()
                            )
                        },
                    );
                    self.shape_id += 1;
                    let style = "position:absolute;mso-position-horizontal-relative:page;mso-position-vertical-relative:page;z-index:-1";
                    let id = self.shape_id;
                    let obj = if matches!(s.geometry, Geometry::Line(_)) {
                        format!(
                            r#"<v:line id="s{id}" style="{style}" from="{x:.3}pt,{y:.3}pt" to="{:.3}pt,{:.3}pt" {stroke}/>"#,
                            x + w,
                            y + h
                        )
                    } else {
                        format!(
                            r#"<v:rect id="s{id}" style="{style};margin-left:{x:.3}pt;margin-top:{y:.3}pt;width:{w:.3}pt;height:{h:.3}pt" {fill} {stroke}/>"#
                        )
                    };
                    let start = art.len();
                    let drawing = self.native.objects().map_or(&mut *art, |o| &mut o.drawing);
                    drawing.push_str(&format!("<w:r><w:pict>{obj}</w:pict></w:r>"));
                    if art.len() > start && matches!(s.geometry, Geometry::Line(_)) {
                        tags.line(start..art.len());
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

struct Page<'a> {
    w: i32,
    h: i32,
    art: String,
    tables: Vec<structure::Table>,
    blocks: Vec<flow::Block<'a>>,
    margins: Option<(i32, i32)>,
    section: usize,
    first_key: usize,
    continue_section: bool,
    page_break: bool,
}

fn prepare<'a>(
    pkg: &mut Package,
    frames: &[(usize, &'a Frame)],
    index: &mut usize,
) -> Result<Page<'a>> {
    let start = *index;
    let (number, frame) = frames[start];
    pkg.native.begin(number, start);
    let (w, h) = (tw(frame.width().to_pt()), tw(frame.height().to_pt()));
    ensure!(
        (1..=31680).contains(&w) && (1..=31680).contains(&h),
        "页面尺寸超出 Word 支持范围"
    );
    let mut runs = Vec::new();
    let mut art = String::new();
    let mut tags = Structure::default();
    tags.width = frame.width().to_pt();
    let first_key = pkg.paragraphs.next_key();
    // Keep an open grid alive until the final fragment. Offsetting each page
    // keeps surrounding paragraphs in reading order while Word paginates rows.
    loop {
        let offset = frame.height() * ((*index - start) as f64);
        pkg.collect(
            frames[*index].1,
            Transform::translate(typst::layout::Abs::zero(), offset),
            &mut runs,
            &mut art,
            &mut tags,
        )?;
        *index += 1;
        if !tags.open() {
            break;
        }
        if !frames
            .get(*index)
            .is_some_and(|(_, next)| next.size() == frame.size())
            || !pkg.native.can_flow(*index - 1)
            || !pkg.native.can_flow(*index)
        {
            pkg.warnings
                .push("表格跨越不同纸张或脚注区域，保留定位文字".into());
            break;
        }
        tags.next_page(runs.len());
    }
    if !tags.discarded_lines.is_empty() {
        let mut retained = String::new();
        let mut from = 0;
        for range in tags.discarded_lines {
            retained.push_str(&art[from..range.start]);
            from = range.end;
        }
        retained.push_str(&art[from..]);
        art = retained;
    }
    // The last display on a page can have its closing tag at the top
    // of the next frame. Its glyphs and fraction rules are already here.
    if let Some(eq) = tags.equation.take() {
        eq.finish(&mut runs, None, tags.width);
    }
    pkg.native.extract(&mut runs, h);
    tags.tables.sort_by_key(|t| t.top);

    runs.sort_by(|a, b| a.y.total_cmp(&b.y));
    let mut lines: Vec<Vec<Run>> = vec![];
    for r in runs {
        if let Some(line) = lines.last_mut()
            && r.y - line[0].y < 1.
        {
            line.push(r);
        } else {
            lines.push(vec![r]);
        }
    }
    if lines.is_empty() || !tags.tables.is_empty() {
        lines.push(vec![]);
    }
    let blocks = pkg.paragraphs.group(lines, w);
    Ok(Page {
        w,
        h,
        art,
        tables: tags.tables,
        first_key,
        continue_section: false,
        page_break: false,
        section: pkg.native.sections.len() - 1,
        margins: None,
        blocks,
    })
}

// A section break after a footnote marker forces Word to finish the note
// before starting the next page. Keep the section open across note fragments.
fn connect_notes(pages: &mut [Page], sections: &mut [native::Section]) {
    for i in 1..pages.len() {
        let (before, after) = pages.split_at_mut(i);
        let prev = &mut before[i - 1];
        let next = &mut after[0];
        let current = &sections[next.section];
        let previous = &sections[prev.section];
        if current.note_flow == NoteFlow::Separate
            || next.section != prev.section + 1
            || (prev.w, prev.h) != (next.w, next.h)
            || !current.refs.is_empty()
            || current.title
            || previous.title
            || current.distances != previous.distances
            || prev.margins.is_some()
            || next.margins.is_some()
            || !next.tables.is_empty()
            || !next.art.is_empty()
        {
            continue;
        }
        prev.continue_section = true;
        next.page_break = current.note_flow == NoteFlow::Continued
            && next.blocks.iter().any(|b| !b.runs.is_empty());
        let refs = std::mem::take(&mut sections[prev.section].refs);
        sections[next.section].refs = refs;
    }
}

fn page(pkg: &mut Package, page: Page, styles: &Styles, last: bool) -> String {
    let Page {
        w,
        h,
        mut art,
        tables,
        blocks,
        margins,
        section,
        continue_section,
        page_break,
        ..
    } = page;
    let running = &pkg.native.sections[section];
    let [header, footer] = running.distances;
    let refs = &running.refs;
    let title = if running.title { "<w:titlePg/>" } else { "" };
    let (top, bottom_margin) = margins.unwrap_or((running.margins[0], running.margins[1]));
    let mut tables = tables.into_iter().peekable();
    let mut body = String::new();
    let mut prev = top;
    let count = blocks.len();
    let orient = if w > h { r#"w:orient="landscape""# } else { "" };
    let section = format!(
        r#"<w:sectPr>{refs}<w:type w:val="nextPage"/><w:pgSz w:w="{w}" w:h="{h}" {orient}/><w:pgMar w:top="{top}" w:right="0" w:bottom="{bottom_margin}" w:left="0" w:header="{header}" w:footer="{footer}" w:gutter="0"/>{title}</w:sectPr>"#
    );
    for (
        i,
        flow::Block {
            runs: mut line,
            layout,
        },
    ) in blocks.into_iter().enumerate()
    {
        let y = line.first().map_or(i32::MAX, |r| tw(r.y));
        while tables.peek().is_some_and(|t| t.top <= y) {
            if let Some(t) = tables.next() {
                let gap = (t.top - prev).max(1);
                body.push_str(&format!(r#"<w:p><w:pPr><w:spacing w:line="{gap}" w:lineRule="exact" w:after="0"/></w:pPr>{art}</w:p>"#));
                art.clear();
                body.push_str(&t.xml);
                prev = t.bottom;
            }
        }
        let (style, base) = styles.paragraph(&line);
        let outline = line
            .iter()
            .find_map(|r| r.heading)
            .map(|n| format!(r#"<w:outlineLvl w:val="{n}"/>"#))
            .unwrap_or_default();
        let size = line.iter().map(|r| r.item.size.to_pt()).fold(1., f64::max);
        let math_height = line
            .iter()
            .filter_map(|r| r.equation.as_ref().map(|e| e.height))
            .fold(0., f64::max);
        let (numbering, start, hanging) = pkg
            .numbering
            .paragraph(&mut line)
            .unwrap_or_else(|| (String::new(), line.first().map_or(0, |r| tw(r.x)), 0));
        let bottom = line.first().map_or(20, |r| {
            let y = tw(r.y + size * 0.22);
            if prev >= h { y } else { y.min(h - 10) }
        });
        let gap = (bottom - prev).max(1);
        let (height, ind) = if let Some(l) = &layout {
            let kind = if l.first < 0 { "hanging" } else { "firstLine" };
            (
                l.step,
                format!(
                    r#"w:left="{}" w:right="{}" w:{kind}="{}""#,
                    l.left,
                    l.right,
                    l.first.abs()
                ),
            )
        } else {
            (
                gap.min(tw(size * 1.22).max(1)),
                format!(r#"w:left="{start}" w:hanging="{hanging}""#),
            )
        };
        let height = height.max(tw(math_height));
        let (line_size, rule) = if math_height > 0. {
            (240, "auto")
        } else {
            (height, "exact")
        };
        let before = (gap - height).max(0);
        prev = bottom + layout.as_ref().map_or(0, |l| l.extra_height);
        let mut tabs = String::new();
        let mut content = std::mem::take(&mut art);
        let mut end = None;
        for run in line {
            if run.hard_break {
                content.push_str("<w:r><w:br/></w:r>");
            }
            if layout.is_none() && end.is_some_and(|x: f64| run.x - x > 1.5) {
                tabs.push_str(&format!(r#"<w:tab w:val="left" w:pos="{}"/>"#, tw(run.x)));
                content.push_str("<w:r><w:tab/></w:r>");
            }
            content.push_str(&run.xml(base));
            end = Some(
                run.equation
                    .as_ref()
                    .map_or_else(|| run.x + run.item.width().to_pt(), |e| e.end),
            );
        }
        let jump = if page_break && i == 0 {
            "<w:pageBreakBefore/>"
        } else {
            ""
        };
        let break_here = if i + 1 == count && !last && !continue_section {
            section.as_str()
        } else {
            ""
        };
        body.push_str(&format!(r#"<w:p><w:pPr>{style}{jump}<w:widowControl w:val="0"/>{numbering}<w:tabs>{tabs}</w:tabs><w:snapToGrid w:val="0"/><w:spacing w:before="{before}" w:after="0" w:line="{line_size}" w:lineRule="{rule}"/><w:ind {ind}/>{outline}<w:rPr><w:sz w:val="2"/></w:rPr>{break_here}</w:pPr>{content}</w:p>"#));
    }
    if last {
        body.push_str(&section);
    }
    body
}

/// Compile in an isolated Typst world and return a standalone DOCX.
pub fn export(source: &str, assets: &BTreeMap<String, Vec<u8>>) -> Result<Export> {
    let mut warnings = Vec::new();
    let (doc, parsed) = crate::compiler::layout(source, assets, &mut warnings)?;
    write_document(&doc, parsed, warnings)
}

/// Export an already compiled Typst preview without compiling it again.
///
/// Pass the entry source from the same compilation, including its original
/// FileId and syntax tree. Layout, fonts, images and evaluated content come
/// from `doc`. Source-based field detection is limited to the entry file.
/// Warnings cover DOCX conversion only. The caller owns compiler diagnostics.
pub fn export_document(doc: &PagedDocument, source: Source) -> Result<Export> {
    write_document(doc, source, Vec::new())
}

fn write_document(doc: &PagedDocument, source: Source, warnings: Vec<String>) -> Result<Export> {
    let mut pkg = Package {
        warnings,
        ..Default::default()
    };
    let mut body = String::new();
    for p in doc.pages() {
        pkg.native.index_page(&p.frame);
    }
    if !pkg.native.pair_notes() {
        pkg.warnings
            .push("脚注配对或续页分隔位置无法确认，保留定位文字及原编号".into());
    }
    pkg.native.total = doc.pages().len();
    pkg.native.source = Some(source);
    let frames: Vec<_> = doc
        .pages()
        .iter()
        .map(|p| (p.number as usize, &p.frame))
        .collect();
    let mut pages = Vec::new();
    let mut index = 0;
    while index < frames.len() {
        pages.push(prepare(&mut pkg, &frames, &mut index)?);
    }
    pkg.native.finish();
    let mut pages = pkg.paragraphs.join_pages(pages, &pkg.native.sections);
    connect_notes(&mut pages, &mut pkg.native.sections);
    let count = pages.len();
    let styles = Styles::infer(
        pages
            .iter()
            .flat_map(|p| p.blocks.iter().map(|b| b.runs.as_slice())),
    );
    for (i, p) in pages.into_iter().enumerate() {
        body.push_str(&page(&mut pkg, p, &styles, i + 1 == count));
    }
    let mut zip = ZipWriter::new(Cursor::new(vec![]));
    let mut put = |name: &str, data: &[u8]| -> Result<()> {
        zip.start_file(name, SimpleFileOptions::default())?;
        zip.write_all(data)?;
        Ok(())
    };
    put("[Content_Types].xml",format!(r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="svg" ContentType="image/svg+xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="jpg" ContentType="image/jpeg"/><Default Extension="gif" ContentType="image/gif"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>{}</Types>"#,pkg.native.types).as_bytes())?;
    for (name, xml) in pkg.native.files {
        put(&name, xml.as_bytes())?;
    }
    put("_rels/.rels",format!(r#"<Relationships xmlns="{PKG}"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="word/document.xml"/></Relationships>"#).as_bytes())?;
    let mut rels = format!(r#"<Relationships xmlns="{PKG}">"#);
    for (i, (name, data)) in pkg.images.iter().enumerate() {
        put(&format!("word/media/{name}"), data)?;
        rels.push_str(&format!(
            r#"<Relationship Id="rId{}" Type="{REL}/image" Target="media/{name}"/>"#,
            i + 1
        ));
    }
    rels.push_str(&pkg.native.rels);
    rels.push_str(&format!(
        r#"<Relationship Id="rStyles" Type="{REL}/styles" Target="styles.xml"/><Relationship Id="rNum" Type="{REL}/numbering" Target="numbering.xml"/></Relationships>"#
    ));
    put("word/styles.xml", styles.xml().as_bytes())?;
    put("word/numbering.xml", pkg.numbering.xml().as_bytes())?;
    put("word/_rels/document.xml.rels", rels.as_bytes())?;
    put("word/document.xml",format!(r#"{XML}<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="{REL}" xmlns:v="urn:schemas-microsoft-com:vml"><w:body>{body}</w:body></w:document>"#).as_bytes())?;
    pkg.warnings.sort();
    pkg.warnings.dedup();
    Ok(Export {
        bytes: zip.finish()?.into_inner(),
        warnings: pkg.warnings,
    })
}

/// Read the main file and the adjacent generated assets folder.
pub fn from_path(path: &Path) -> Result<Export> {
    let source = fs::read_to_string(path)?;
    let mut assets = BTreeMap::new();
    let dir = path.with_file_name("assets");
    if dir.is_dir() && !dir.is_symlink() {
        let mut total = 0u64;
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            if entry.file_type()?.is_file() {
                total = total.saturating_add(entry.metadata()?.len());
                ensure!(total <= 128 << 20, "资源大小超过 128 MiB");
                assets.insert(
                    format!("assets/{}", entry.file_name().to_string_lossy()),
                    fs::read(entry.path())?,
                );
            }
        }
    }
    export(&source, &assets)
}
