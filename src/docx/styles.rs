//! Choose shared character properties per paragraph role across all pages.
use super::{Run, XML, color, escape};
use std::collections::BTreeMap;
use typst::text::{FontStyle, TextItem};

#[derive(Eq, PartialEq, Ord, PartialOrd)]
pub(super) struct Format {
    font: String,
    size: i32,
    fill: String,
    bold: bool,
    italic: bool,
}

impl Format {
    fn from_item(t: &TextItem) -> Self {
        let font = t.font.info();
        let weight = font.variant.weight.to_number();
        let name = if weight >= 900 && font.family == "Arial" {
            "Arial Black"
        } else {
            &font.family
        };
        Self {
            font: escape(name),
            size: (t.size.to_pt() * 2.).round().clamp(2., 1638.) as i32,
            fill: color(&t.fill),
            bold: (600..900).contains(&weight),
            italic: font.variant.style != FontStyle::Normal,
        }
    }

    fn properties(&self, base: Option<&Self>) -> String {
        let mut props = String::new();
        if base.is_none_or(|b| b.font != self.font) {
            let name = &self.font;
            props.push_str(&format!(
                r#"<w:rFonts w:ascii="{name}" w:hAnsi="{name}" w:eastAsia="{name}" w:cs="{name}"/>"#
            ));
        }
        for (tag, enabled, inherited) in [
            ("b", self.bold, base.is_some_and(|b| b.bold)),
            ("i", self.italic, base.is_some_and(|b| b.italic)),
        ] {
            if enabled != inherited {
                let attr = if enabled { "" } else { r#" w:val="0""# };
                props.push_str(&format!("<w:{tag}{attr}/><w:{tag}Cs{attr}/>"));
            }
        }
        if base.is_none_or(|b| b.fill != self.fill) {
            props.push_str(&format!(r#"<w:color w:val="{}"/>"#, self.fill));
        }
        if base.is_none_or(|b| b.size != self.size) {
            let sz = self.size;
            props.push_str(&format!(r#"<w:sz w:val="{sz}"/><w:szCs w:val="{sz}"/>"#));
        }
        if props.is_empty() {
            props
        } else {
            format!("<w:rPr>{props}</w:rPr>")
        }
    }
}

impl Run<'_> {
    pub(super) fn xml(&self, base: Option<&Format>) -> String {
        if let Some(eq) = &self.equation {
            return self.mark.decorate(eq.xml.clone());
        }
        let props = Format::from_item(self.item).properties(base);
        self.mark.wrap(&self.item.text, &props)
    }
}

fn role(line: &[Run]) -> Option<i64> {
    line.iter().find_map(|r| r.heading)
}

fn id(level: Option<i64>) -> String {
    level.map_or_else(|| "Normal".into(), |n| format!("Heading{}", n + 1))
}

pub(super) struct Styles(BTreeMap<Option<i64>, Format>);

impl Styles {
    pub fn infer<'a>(lines: impl Iterator<Item = &'a [Run<'a>]>) -> Self {
        let mut counts = BTreeMap::new();
        for line in lines {
            let level = role(line);
            let votes = counts.entry(level).or_insert_with(BTreeMap::new);
            for r in line.iter().filter(|r| r.equation.is_none()) {
                let mut fmt = Format::from_item(r.item);
                // Keep emphasis local in body text, including table cells.
                if level.is_none() {
                    fmt.bold = false;
                    fmt.italic = false;
                }
                *votes.entry(fmt).or_insert(0usize) += r.item.text.chars().count();
            }
        }
        Self(
            counts
                .into_iter()
                .filter_map(|(level, votes)| {
                    let (fmt, _) = votes.into_iter().max_by_key(|(_, n)| *n)?;
                    Some((level, fmt))
                })
                .collect(),
        )
    }

    pub fn paragraph(&self, line: &[Run]) -> (String, Option<&Format>) {
        let level = role(line);
        (
            format!(r#"<w:pStyle w:val="{}"/>"#, id(level)),
            self.0.get(&level),
        )
    }

    pub fn xml(&self) -> String {
        let mut s = format!(
            r#"{XML}<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">"#
        );
        let normal = self
            .0
            .get(&None)
            .map(|f| f.properties(None))
            .unwrap_or_default();
        s.push_str(&format!(r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/>{normal}</w:style>"#));
        for (&level, fmt) in &self.0 {
            let Some(n) = level else { continue };
            let key = id(level);
            let props = fmt.properties(None);
            let depth = n + 1;
            s.push_str(&format!(r#"<w:style w:type="paragraph" w:styleId="{key}"><w:name w:val="heading {depth}"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:outlineLvl w:val="{n}"/></w:pPr>{props}</w:style>"#));
        }
        s.push_str("</w:styles>");
        s
    }
}
