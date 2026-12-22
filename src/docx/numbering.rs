use super::{Run, escape, tw};

#[derive(Default)]
pub(super) struct Numbering {
    levels: Vec<String>,
    previous: Option<(String, u32)>,
}
impl Numbering {
    /// Keep decorated or multi-level markers literal if no simple Word format fits.
    pub fn paragraph(&mut self, line: &mut Vec<Run>) -> Option<(String, i32, i32)> {
        let result = self.marker(line.first()?, line.get(1)?, None)?;
        line.remove(0);
        Some(result)
    }

    pub fn marker(
        &mut self,
        marker: &Run,
        body: &Run,
        cell_left: Option<i32>,
    ) -> Option<(String, i32, i32)> {
        let ordered = marker.ordered?;
        let raw = marker.item.text.trim();
        let (fmt, label, n) = if ordered {
            let n = raw.strip_suffix('.')?.parse::<u32>().ok()?;
            if n > 32767 || raw != format!("{n}.") {
                return None;
            }
            ("decimal", "%1.", n)
        } else if matches!(raw, "•" | "▪" | "o") {
            ("bullet", raw, 1)
        } else if cell_left.is_some()
            && let [letter @ b'A'..=b'Z', b'.'] = raw.as_bytes()
        {
            ("upperLetter", "%1.", u32::from(*letter - b'A') + 1)
        } else {
            return None;
        };
        let left = tw(body.x) - cell_left.unwrap_or_default();
        let hanging = tw(body.x) - tw(marker.x);
        if hanging <= 0 {
            return None;
        }
        let font = escape(&marker.item.font.info().family);
        let sz = (marker.item.size.to_pt() * 2.).round().clamp(2., 1638.) as i32;
        let key = format!("{fmt}:{label}:{left}:{hanging}:{font}:{sz}");
        let reuse = self
            .previous
            .as_ref()
            .is_some_and(|(old, last)| *old == key && (fmt == "bullet" || *last + 1 == n));
        if !reuse {
            let id = self.levels.len() + 1;
            self.levels.push(format!(r#"<w:abstractNum w:abstractNumId="{id}"><w:multiLevelType w:val="singleLevel"/><w:lvl w:ilvl="0"><w:start w:val="{n}"/><w:numFmt w:val="{fmt}"/><w:suff w:val="tab"/><w:lvlText w:val="{label}"/><w:lvlJc w:val="left"/><w:pPr><w:tabs><w:tab w:val="num" w:pos="{left}"/></w:tabs><w:ind w:left="{left}" w:hanging="{hanging}"/></w:pPr><w:rPr><w:rFonts w:ascii="{font}" w:hAnsi="{font}"/><w:sz w:val="{sz}"/></w:rPr></w:lvl></w:abstractNum>"#));
        }
        self.previous = Some((key, n));
        let id = self.levels.len();
        Some((
            format!(r#"<w:numPr><w:ilvl w:val="0"/><w:numId w:val="{id}"/></w:numPr>"#),
            left,
            hanging,
        ))
    }

    pub fn xml(self) -> String {
        let mut s = format!(
            r#"<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">{}"#,
            self.levels.concat()
        );
        for i in 1..=self.levels.len() {
            s.push_str(&format!(
                r#"<w:num w:numId="{i}"><w:abstractNumId w:val="{i}"/></w:num>"#
            ));
        }
        s.push_str("</w:numbering>");
        s
    }
}
