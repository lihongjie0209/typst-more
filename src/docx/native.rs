//! Translate Typst's tagged stories before the body is sorted by baseline.
use super::{PKG, REL, Run, XML, escape, tw};
use std::collections::{BTreeMap, HashMap};
use typst::{
    foundations::Value,
    introspection::{Location, Tag},
    model::{Destination, FootnoteEntry},
    syntax::{Source, SyntaxKind},
};

const NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Story {
    #[default]
    Body,
    Header,
    Footer,
    Note(usize),
    Marker(usize),
    Skip,
}

#[derive(Default)]
pub(super) struct Mark {
    story: Story,
    link: String,
    bookmark: Option<usize>,
    fields: Vec<&'static str>,
}

#[derive(Default)]
pub(super) struct Native {
    pub source: Option<Source>,
    active: Option<(Location, Story)>,
    link_start: Option<(Location, usize)>,
    anchors: HashMap<Location, usize>,
    pending: Option<usize>,
    ids: HashMap<Location, usize>,
    notes: BTreeMap<usize, Note>,
    note_index: NoteIndex,
    separator: Option<Location>,
    resume: Option<Location>,
    urls: Vec<(Story, String)>,
    contexts: Vec<(Location, Vec<&'static str>)>,
    counter: Option<Location>,
    pub page: usize,
    pub total: usize,
    pub sections: Vec<Section>,
    other: Option<Location>,
    pub files: Vec<(String, String)>,
    pub types: String,
    pub rels: String,
}

#[derive(Default)]
pub(super) struct Section {
    edges: [Option<Edge>; 2],
    objects: [Objects; 2],
    pub refs: String,
    pub note_flow: NoteFlow,
    pub title: bool,
    pub distances: [i32; 2],
    pub margins: [i32; 2],
    pub variants: [Option<(usize, bool, bool)>; 2],
}
#[derive(Default)]
struct NoteIndex {
    refs: Vec<Location>,
    entries: Vec<Location>,
    open: Option<Location>,
    regions: Vec<Region>,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum NoteFlow {
    #[default]
    Separate,
    Delayed,
    Continued,
}

#[derive(Default)]
struct Region {
    flow: NoteFlow,
    resume: Option<Location>,
    separator: Option<Location>,
    has_entry: bool,
}

#[derive(Default)]
struct Note {
    text: String,
    left: i32,
    baseline: Option<f64>,
    step: i32,
    size: i32,
}
#[derive(Default)]
pub(super) struct Objects {
    pub drawing: String,
    pub images: String,
    pub tables: Vec<super::structure::Table>,
}
struct Edge {
    xml: String,
    key: String,
}

impl Edge {
    // A cached PAGE result changes on every physical page. Keep the first
    // cached value in the part, but compare templates without that value.
    fn new(xml: String) -> Self {
        let mut key = String::new();
        let mut rest = xml.as_str();
        while let Some((prefix, field)) = rest.split_once(r#"<w:fldSimple w:instr=" PAGE ">"#) {
            key.push_str(prefix);
            key.push_str("<PAGE>");
            let Some((style, value)) = field.split_once(r#"<w:t xml:space="preserve">"#) else {
                break;
            };
            key.push_str(style);
            let Some((_, suffix)) = value.split_once("</w:t>") else {
                break;
            };
            rest = suffix;
        }
        key.push_str(rest);
        Self { xml, key }
    }
}

impl Native {
    // Index the whole document before exporting. Typst can lay out the
    // start of an entry on an earlier page than the corresponding marker.
    pub fn index_page(&mut self, frame: &typst::layout::Frame) {
        let idx = &self.note_index;
        let flow = if idx.refs.len() > idx.entries.len() {
            NoteFlow::Delayed
        } else if idx.open.is_some() && idx.refs.len() == idx.entries.len() {
            NoteFlow::Continued
        } else {
            NoteFlow::Separate
        };
        let mut region = Region {
            flow,
            resume: self.note_index.open,
            ..Region::default()
        };
        self.scan(frame, &mut region);
        self.note_index.regions.push(region);
    }

    fn scan(&mut self, frame: &typst::layout::Frame, region: &mut Region) {
        use typst::layout::FrameItem;
        for (_, item) in frame.items() {
            match item {
                FrameItem::Group(g) => self.scan(&g.frame, region),
                FrameItem::Tag(Tag::Start(c, _)) => {
                    let Some(loc) = c.location() else { continue };
                    if c.label().is_some() {
                        self.anchor(loc);
                    }
                    let idx = &mut self.note_index;
                    if c.elem().name() == "footnote" {
                        idx.refs.push(loc.variant(1));
                    } else if c.is::<FootnoteEntry>() {
                        idx.entries.push(loc);
                        idx.open = Some(loc);
                        region.has_entry = true;
                    } else if !region.has_entry
                        && c.elem().name() == "artifact"
                        && matches!(c.field_by_name("kind"),Ok(Value::Str(kind)) if kind.as_str() == "other")
                    {
                        region.separator = Some(loc);
                    }
                }
                FrameItem::Tag(Tag::End(loc, ..)) if self.note_index.open == Some(*loc) => {
                    self.note_index.open = None;
                    region.has_entry = true;
                }
                _ => {}
            }
        }
    }

    pub fn pair_notes(&mut self) -> bool {
        let idx = &self.note_index;
        if idx.refs != idx.entries
            || idx.open.is_some()
            || idx
                .regions
                .iter()
                .any(|r| r.resume.is_some() && r.separator.is_none())
        {
            return false;
        }
        self.ids.extend(
            idx.refs
                .iter()
                .copied()
                .enumerate()
                .map(|(i, key)| (key, i + 1)),
        );
        true
    }

    pub fn can_flow(&self, index: usize) -> bool {
        let r = &self.note_index.regions[index];
        !r.has_entry && r.resume.is_none() && r.flow == NoteFlow::Separate
    }
    pub fn begin(&mut self, page: usize, index: usize) {
        self.page = page;
        let region = &self.note_index.regions[index];
        self.separator = region
            .separator
            .filter(|_| !self.ids.is_empty() && (region.has_entry || region.resume.is_some()));
        self.resume = region.resume;
        let note_flow = if self.ids.is_empty() {
            NoteFlow::Separate
        } else {
            region.flow
        };
        self.sections.push(Section {
            note_flow,
            ..Default::default()
        });
        self.active = None;
        self.link_start = None;
        self.pending = None;
    }
    fn anchor(&mut self, id: Location) -> usize {
        let next = self.anchors.len() + 1;
        *self.anchors.entry(id).or_insert(next)
    }
    pub fn tag(&mut self, tag: &Tag, index: usize) {
        let loc = tag.location();
        if let Tag::End(..) = tag {
            if self.active.is_some_and(|a| a.0 == loc) {
                self.active = None;
            }
            if self.link_start.is_some_and(|a| a.0 == loc) {
                self.link_start = None;
            }
            if self.counter == Some(loc) {
                self.counter = None;
            }
            if self.other == Some(loc) {
                self.other = None;
                // The top of a continuation page contains ordinary body
                // text. Resume only below its footnote separator.
                if self.separator == Some(loc)
                    && let Some(entry) = self.resume.take()
                    && let Some(&id) = self.ids.get(&entry)
                {
                    self.active = Some((entry, Story::Note(id)));
                }
            }
            if self.contexts.last().is_some_and(|a| a.0 == loc) {
                self.contexts.pop();
            }
            return;
        }
        let Tag::Start(c, _) = tag else { return };
        if c.label().is_some() {
            self.pending = Some(self.anchor(loc));
        }
        match c.elem().name() {
            "artifact" => {
                if let Ok(Value::Str(kind)) = c.field_by_name("kind") {
                    let story = match kind.as_str() {
                        "header" => Story::Header,
                        "footer" => Story::Footer,
                        "other" => {
                            self.other = Some(loc);
                            return;
                        }
                        _ => return,
                    };
                    self.active = Some((loc, story));
                }
            }
            "footnote" => {
                if let Some(&n) = self.ids.get(&loc.variant(1)) {
                    self.notes.entry(n).or_default();
                    self.active = Some((loc, Story::Marker(n)));
                }
            }
            "entry" if c.is::<FootnoteEntry>() => {
                if let Some(&n) = self.ids.get(&loc) {
                    self.active = Some((loc, Story::Note(n)));
                }
            }
            "link-marker" => self.link_start = Some((loc, index)),
            "counter-display" => self.counter = Some(loc),
            "context" if matches!(self.active, Some((_, Story::Header | Story::Footer))) => {
                let Some(src) = self.source.as_ref() else {
                    return;
                };
                // Span numbers are local to a file. An included module can
                // have the same span number as an unrelated entry expression.
                let span = c.span();
                if span.id() != Some(src.id()) {
                    return;
                }
                let Some(node) = src.find(span) else {
                    return;
                };
                let mut expr = &node;
                while expr.kind() != SyntaxKind::Contextual {
                    let Some(parent) = expr.parent() else { break };
                    expr = parent;
                }
                let code = &src.text()[expr.range()];
                let compact: String = code.chars().filter(|c| !c.is_whitespace()).collect();
                let even = compact.contains("calc.even(") || compact.contains("calc.odd(");
                let first = compact.contains("here().page()==")
                    || compact.contains("counter(page).get().first()==1");
                if first || even {
                    let i = usize::from(matches!(self.active, Some((_, Story::Footer))));
                    self.sections.last_mut().unwrap().variants[i].get_or_insert((
                        expr.range().start,
                        first,
                        even,
                    ));
                }
                let fields = compact
                    .split("counter(page)")
                    .skip(1)
                    .filter_map(|s| {
                        if s.starts_with(".final(") {
                            Some("NUMPAGES")
                        } else if s.starts_with(".display(") || s.starts_with(".get(") {
                            Some("PAGE")
                        } else {
                            None
                        }
                    })
                    .collect();
                self.contexts.push((loc, fields));
            }
            _ => {}
        }
    }
    pub fn objects(&mut self) -> Option<&mut Objects> {
        let i = match self.active?.1 {
            Story::Header => 0,
            Story::Footer => 1,
            _ => return None,
        };
        Some(&mut self.sections.last_mut()?.objects[i])
    }

    pub fn separator(&self) -> bool {
        self.other.is_some() && self.other == self.separator
    }
    pub fn mark(&mut self, text: &str) -> Mark {
        let story = self.active.map_or(Story::Body, |a| a.1);
        let mut fields = Vec::new();
        if matches!(story, Story::Header | Story::Footer) {
            let digits: Vec<_> = text
                .split(|c: char| !c.is_ascii_digit())
                .filter(|s| !s.is_empty())
                .collect();
            if self.counter.is_some() {
                fields.push("PAGE");
                if digits.len() == 2 {
                    fields.push("NUMPAGES");
                }
            } else if let Some((_, ctx)) = self.contexts.last_mut()
                && !digits.is_empty()
                && digits.len() <= ctx.len()
            {
                fields.extend(ctx.drain(..digits.len()));
            }
            if digits.len() != fields.len()
                || digits.iter().zip(&fields).any(|(v, k)| {
                    v.parse::<usize>().ok()
                        != Some(if *k == "PAGE" { self.page } else { self.total })
                })
            {
                fields.clear();
            }
        }
        Mark {
            story,
            bookmark: self.pending.take(),
            fields,
            ..Default::default()
        }
    }
    pub fn link(&mut self, dest: &Destination, runs: &mut [Run]) {
        let Some((_, start)) = self.link_start else {
            return;
        };
        let Some(slice) = runs.get_mut(start..) else {
            return;
        };
        let Some(first) = slice.first() else { return };
        let story = first.mark.story;
        if matches!(story, Story::Marker(_)) {
            return;
        }
        if let (Story::Note(n), Destination::Location(loc)) = (story, dest)
            && self.ids.get(&loc.variant(1)) == Some(&n)
        {
            self.notes.entry(n).or_default().left = tw(first.x);
            for r in slice {
                r.mark.story = Story::Skip;
            }
            return;
        }
        let attr = match dest {
            Destination::Url(url) => {
                let url = url.to_string();
                if !["http://", "https://", "mailto:"]
                    .iter()
                    .any(|s| url.to_ascii_lowercase().starts_with(s))
                {
                    return;
                }
                let index = self
                    .urls
                    .iter()
                    .position(|(s, u)| *s == story && u == &url)
                    .unwrap_or_else(|| {
                        self.urls.push((story, url));
                        self.urls.len() - 1
                    });
                format!(r#"r:id="rLink{index}""#)
            }
            Destination::Location(loc) if self.anchors.contains_key(loc) => {
                format!(r#"w:anchor="Target{}""#, self.anchor(*loc))
            }
            _ => return,
        };
        for r in slice {
            r.mark.link = attr.clone();
        }
    }
}
impl Mark {
    pub fn is_running(&self) -> bool {
        matches!(self.story, Story::Header | Story::Footer)
    }

    pub fn wrap(&self, text: &str, props: &str) -> String {
        if let Story::Marker(n) = self.story {
            return format!(
                r#"<w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:footnoteReference w:id="{n}"/></w:r>"#
            );
        }
        let plain = |s: &str| {
            let mut run = format!("<w:r>{props}");
            for (index, part) in s.split('\u{ad}').enumerate() {
                if index > 0 {
                    run.push_str("<w:softHyphen/>");
                }
                if !part.is_empty() {
                    run.push_str(r#"<w:t xml:space="preserve">"#);
                    run.push_str(&escape(part));
                    run.push_str("</w:t>");
                }
            }
            run.push_str("</w:r>");
            run
        };
        let mut xml = String::new();
        let mut rest = text;
        for field in &self.fields {
            let Some(start) = rest.find(|c: char| c.is_ascii_digit()) else {
                break;
            };
            if start > 0 {
                xml.push_str(&plain(&rest[..start]));
            }
            rest = &rest[start..];
            let end = rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len());
            xml.push_str(&format!(
                r#"<w:fldSimple w:instr=" {field} ">{}</w:fldSimple>"#,
                plain(&rest[..end])
            ));
            rest = &rest[end..];
        }
        if !rest.is_empty() {
            xml.push_str(&plain(rest));
        }
        self.decorate(xml)
    }
    pub fn decorate(&self, mut xml: String) -> String {
        if !self.link.is_empty() {
            xml = format!("<w:hyperlink {}>{xml}</w:hyperlink>", self.link);
        }
        if let Some(n) = self.bookmark {
            xml = format!(
                r#"<w:bookmarkStart w:id="{n}" w:name="Target{n}"/>{xml}<w:bookmarkEnd w:id="{n}"/>"#
            );
        }
        xml
    }
}

impl Native {
    pub fn extract(&mut self, runs: &mut Vec<Run>, h: i32) {
        let mut edges: [Vec<_>; 2] = Default::default();
        let mut kept = Vec::new();
        let section = self.sections.last_mut().unwrap();
        for r in runs.drain(..) {
            match r.mark.story {
                Story::Header => edges[0].push(r),
                Story::Footer => edges[1].push(r),
                Story::Note(n) => {
                    let note = self.notes.entry(n).or_default();
                    if note.baseline.is_some_and(|y| r.y - y > 1.) {
                        note.text.push_str("<w:r><w:br/></w:r>");
                    }
                    note.baseline = Some(r.y);
                    note.size = note.size.max((r.item.size.to_pt() * 2.).round() as i32);
                    note.step = note.step.max(tw(r.item.size.to_pt() * 1.22));
                    note.text.push_str(&r.xml(None));
                    let gap = h - tw(r.y + r.item.size.to_pt() * 0.22);
                    if section.margins[1] == 0 || gap < section.margins[1] {
                        section.margins[1] = gap.max(1);
                    }
                }
                Story::Skip => {}
                _ => kept.push(r),
            }
        }
        *runs = kept;
        for (i, mut rows) in edges.into_iter().enumerate() {
            let objects = &section.objects[i];
            if rows.is_empty() && objects.drawing.is_empty() && objects.tables.is_empty() {
                continue;
            }
            rows.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
            let mut xml = String::new();
            let mut height = 0;
            let mut first = 0;
            let mut last = 0;
            let mut tables = objects.tables.iter().peekable();
            let mut lines = rows.as_slice();
            while !lines.is_empty() || tables.peek().is_some() {
                if let Some(table) =
                    tables.next_if(|t| lines.first().is_none_or(|r| t.top <= tw(r.y)))
                {
                    if last == 0 {
                        first = table.top;
                    }
                    xml.push_str(&table.xml);
                    height += table.bottom - table.top;
                    last = table.bottom;
                    continue;
                }
                let head = &lines[0];
                let len = lines.iter().take_while(|r| r.y - head.y < 1.).count();
                let (line, tail) = lines.split_at(len);
                lines = tail;
                let size = line.iter().map(|r| r.item.size.to_pt()).fold(1., f64::max);
                let bottom = tw(head.y + size * 0.22);
                let step = tw(size * 1.22).max(1);
                let gap = if last == 0 {
                    first = bottom - step;
                    0
                } else {
                    (bottom - last - step).max(0)
                };
                let mut tabs = String::new();
                let mut content = String::new();
                let mut end = head.x;
                for r in line {
                    if r.x - end > 1.5 {
                        tabs.push_str(&format!(r#"<w:tab w:val="left" w:pos="{}"/>"#, tw(r.x)));
                        content.push_str("<w:r><w:tab/></w:r>");
                    }
                    content.push_str(&r.xml(None));
                    end = r.x + r.item.width().to_pt();
                }
                xml.push_str(&format!(r#"<w:p><w:pPr><w:tabs>{tabs}</w:tabs><w:spacing w:before="{gap}" w:after="0" w:line="{step}" w:lineRule="exact"/><w:ind w:left="{}"/></w:pPr>{content}</w:p>"#,tw(head.x)));
                height += step + gap;
                last = bottom;
            }
            if !objects.drawing.is_empty() || xml.ends_with("</w:tbl>") {
                let drawing = &objects.drawing;
                xml.push_str(&format!(r#"<w:p><w:pPr><w:spacing w:line="20" w:lineRule="exact" w:before="0" w:after="0"/></w:pPr>{drawing}</w:p>"#));
                height += 20;
                if last == 0 && i == 1 {
                    last = h;
                } else {
                    last += 20;
                }
            }
            let distance = if i == 0 { first } else { h - last }.max(0);
            section.distances[i] = distance;
            section.margins[i] = section.margins[i].max(distance + height);
            section.edges[i] = Some(Edge::new(xml));
        }
    }

    fn part(&mut self, kind: &str, name: &str, body: String) {
        self.types.push_str(&format!(r#"<Override PartName="/word/{name}.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.{kind}+xml"/>"#));
        self.rels.push_str(&format!(
            r#"<Relationship Id="r{name}" Type="{REL}/{kind}" Target="{name}.xml"/>"#
        ));
        self.files
            .push((format!("word/{name}.xml"), format!(r#"{XML}{body}"#)));
    }
    fn links(&self, story: Story) -> String {
        let mut result = String::new();
        for (i, (owner, url)) in self.urls.iter().enumerate() {
            if *owner == story || matches!((owner, story), (Story::Note(_), Story::Note(_))) {
                result.push_str(&format!(r#"<Relationship Id="rLink{i}" Type="{REL}/hyperlink" Target="{}" TargetMode="External"/>"#,escape(url)));
            }
        }
        result
    }
    fn part_links(&mut self, story: Story, name: &str, images: &str) {
        let links = self.links(story) + images;
        if !links.is_empty() {
            self.files.push((
                format!("word/_rels/{name}.xml.rels"),
                format!(r#"<Relationships xmlns="{PKG}">{links}</Relationships>"#),
            ));
        }
    }
    pub fn finish(&mut self) {
        self.rels.push_str(&self.links(Story::Body));
        if !self.notes.is_empty() {
            let mut notes = format!(
                r#"<w:footnotes xmlns:w="{NS}" xmlns:r="{REL}"><w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote><w:footnote w:type="continuationSeparator" w:id="0"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:footnote>"#
            );
            for (n, note) in &self.notes {
                let left = note.left;
                let text = &note.text;
                let step = note.step.max(20);
                let size = note.size.max(2);
                notes.push_str(&format!(r#"<w:footnote w:id="{n}"><w:p><w:pPr><w:spacing w:before="0" w:after="0" w:line="{step}" w:lineRule="exact"/><w:ind w:left="{left}"/></w:pPr><w:r><w:rPr><w:sz w:val="{size}"/><w:vertAlign w:val="superscript"/></w:rPr><w:footnoteRef/></w:r><w:r><w:t xml:space="preserve"> </w:t></w:r>{text}</w:p></w:footnote>"#));
            }
            notes.push_str("</w:footnotes>");
            self.part("footnotes", "footnotes", notes);
            self.part_links(Story::Note(0), "footnotes", "");
        }
        let even = self
            .sections
            .iter()
            .any(|s| s.variants.iter().flatten().any(|v| v.2));
        if even {
            self.part(
                "settings",
                "settings",
                format!(r#"<w:settings xmlns:w="{NS}"><w:evenAndOddHeaders/></w:settings>"#),
            );
        }
        let mut sections = std::mem::take(&mut self.sections);
        for i in 0..sections.len() {
            sections[i].title = sections[i]
                .variants
                .iter()
                .flatten()
                .any(|v| v.1 && (i == 0 || !sections[i - 1].variants.contains(&Some(*v))));
        }
        for (k, (kind, root, story)) in [
            ("header", "hdr", Story::Header),
            ("footer", "ftr", Story::Footer),
        ]
        .into_iter()
        .enumerate()
        {
            let mut parts: BTreeMap<String, String> = BTreeMap::new();
            let mut prior = [String::new(), String::new(), String::new()];
            for i in 0..sections.len() {
                let variant = sections[i].variants[k];
                for (j, ty) in ["default", "even", "first"].into_iter().enumerate() {
                    if (j == 1 && !even) || (j == 2 && !sections[i].title) {
                        continue;
                    }
                    let index = if let Some((_, _, split)) = variant
                        && j < 2
                    {
                        (0..sections.len())
                            .find(|&p| {
                                sections[p].variants[k] == variant
                                    && !sections[p].title
                                    && (!split || p % 2 == j)
                            })
                            .unwrap_or(i)
                    } else {
                        i
                    };
                    let edge = sections[index].edges[k].as_ref();
                    let content = edge.map_or("<w:p/>", |e| e.xml.as_str());
                    let key = edge.map_or("<w:p/>", |e| e.key.as_str());
                    if (edge.is_none() && prior[j].is_empty()) || prior[j] == key {
                        continue;
                    }
                    prior[j] = key.to_owned();
                    let name = if let Some(n) = parts.get(content) {
                        n.clone()
                    } else {
                        let name = format!("{kind}{}", parts.len() + 1);
                        let vml = if content.contains("<v:") {
                            r#" xmlns:v="urn:schemas-microsoft-com:vml""#
                        } else {
                            ""
                        };
                        self.part(
                            kind,
                            &name,
                            format!(
                                r#"<w:{root} xmlns:w="{NS}" xmlns:r="{REL}"{vml}>{content}</w:{root}>"#
                            ),
                        );
                        self.part_links(story, &name, &sections[index].objects[k].images);
                        parts.insert(content.to_owned(), name.clone());
                        name
                    };
                    sections[i].refs.push_str(&format!(
                        r#"<w:{kind}Reference w:type="{ty}" r:id="r{name}"/>"#
                    ));
                }
            }
        }
        self.sections = sections;
    }
}

#[cfg(test)]
mod tests {
    use super::Mark;

    #[test]
    fn word_soft_hyphens_keep_adjacent_spaces_and_xml_escaping() {
        let xml = Mark::default().wrap("a &\u{ad} <b\u{ad}", "");
        assert_eq!(xml.matches("<w:softHyphen/>").count(), 2);
        assert!(xml.contains(r#"a &amp;</w:t><w:softHyphen/><w:t xml:space="preserve"> &lt;b"#));
        assert!(!xml.contains('\u{ad}'));
    }
}
