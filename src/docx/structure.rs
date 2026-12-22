//! Recover semantic boundaries from Typst's tagged page frames before sorting text.
use super::{Run, numbering::Numbering, tw};
use std::collections::BTreeMap;
use typst::{
    foundations::{Smart, Value},
    introspection::{Location, MetadataElem, Tag},
    model::{TableCell, TableChild, TableElem},
    pdf::TableCellKind,
};

#[derive(Default)]
pub(super) struct Structure {
    pub width: f64,
    pub equation: Option<super::equation::Capture>,
    pub lists: Vec<(Location, bool)>,
    pub heading: Option<(Location, i64)>,
    active: Vec<(Location, Grid)>,
    pub tables: Vec<Table>,
    pub skip: Option<Location>,
    pub continuation: bool,
    pub discarded_lines: Vec<std::ops::Range<usize>>,
}
pub(super) struct Table {
    pub top: i32,
    pub bottom: i32,
    pub xml: String,
}
struct Grid {
    start: usize,
    left: i32,
    top: i32,
    widths: Vec<i32>,
    cells: Vec<Cell>,
    invalid: bool,
    repeat: bool,
    spanning: bool,
    breaks: Vec<usize>,
    lines: Vec<std::ops::Range<usize>>,
}
struct Nested {
    start: usize,
    end: usize,
    xml: String,
}
struct Cell {
    fragment: usize,
    header: bool,
    omitted: Option<&'static str>,
    nested: Vec<Nested>,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    left: i32,
    top: i32,
    start: usize,
}
impl Structure {
    pub fn open(&self) -> bool {
        !self.active.is_empty()
    }
    pub fn next_page(&mut self, index: usize) {
        self.continuation = true;
        for (_, grid) in &mut self.active {
            grid.spanning = true;
            grid.breaks.push(index);
        }
    }
    pub fn line(&mut self, range: std::ops::Range<usize>) {
        if let Some((_, grid)) = self.active.last_mut() {
            grid.lines.push(range);
        }
    }

    pub fn tag(
        &mut self,
        tag: &Tag,
        x: f64,
        y: f64,
        runs: &mut Vec<Run>,
        warnings: &mut Vec<String>,
        numbering: &mut Numbering,
    ) {
        match tag {
            Tag::Start(c, _) => {
                let int = |k| match c.field_by_name(k) {
                    Ok(Value::Int(n)) => usize::try_from(n).ok(),
                    _ => None,
                };
                match c.elem().name() {
                    "list" | "enum" => self.lists.push((tag.location(), c.elem().name() == "enum")),
                    "heading" => {
                        self.heading = Some((
                            tag.location(),
                            int("level").unwrap_or(1).clamp(1, 9) as i64 - 1,
                        ))
                    }
                    "table" => {
                        let repeat = c.to_packed::<TableElem>().is_some_and(|table|{
                            matches!(table.children.first(), Some(TableChild::Header(h)) if h.repeat.get(Default::default()))
                        });
                        let widths = match c.field_by_name("columns") {
                            Ok(Value::Array(a)) => a
                                .iter()
                                .map(|v| match v {
                                    Value::Length(l) => tw(l.abs.to_pt()),
                                    Value::Relative(r) => tw(r.abs.abs.to_pt()),
                                    _ => 0,
                                })
                                .collect(),
                            _ => vec![],
                        };
                        self.active.push((
                            tag.location(),
                            Grid {
                                start: runs.len(),
                                left: tw(x),
                                top: tw(y),
                                widths,
                                cells: vec![],
                                invalid: false,
                                repeat,
                                spanning: false,
                                breaks: Vec::new(),
                                lines: Vec::new(),
                            },
                        ));
                    }
                    "cell" => {
                        if let Some((_, g)) = self.active.last_mut() {
                            if c.to_packed::<TableCell>()
                                .is_some_and(|v| v.is_repeated.get(Default::default()))
                            {
                                self.skip = Some(tag.location());
                                return;
                            }
                            let (Some(col), Some(row)) = (int("x"), int("y")) else {
                                g.invalid = true;
                                return;
                            };
                            let header = g.repeat
                                && c.to_packed::<TableCell>().is_some_and(|v| {
                                    matches!(
                                        v.kind.get(Default::default()),
                                        Smart::Custom(TableCellKind::Header(..))
                                    )
                                });
                            let omitted = c
                                .to_packed::<TableCell>()
                                .and_then(|v| v.body.to_packed::<MetadataElem>())
                                .and_then(|v| match &v.value {
                                    Value::Str(s) if s.as_str() == "typst-more:gridBefore" => {
                                        Some("gridBefore")
                                    }
                                    Value::Str(s) if s.as_str() == "typst-more:gridAfter" => {
                                        Some("gridAfter")
                                    }
                                    _ => None,
                                });
                            g.cells.push(Cell {
                                fragment: g.breaks.len(),
                                omitted,
                                header,
                                nested: Vec::new(),
                                x: col,
                                y: row,
                                w: int("colspan").unwrap_or(1),
                                h: int("rowspan").unwrap_or(1),
                                left: tw(x),
                                top: tw(y),
                                start: runs.len(),
                            });
                        }
                    }
                    _ => {}
                }
            }
            Tag::End(loc, ..) => {
                if self.lists.last().is_some_and(|(id, _)| id == loc) {
                    self.lists.pop();
                }
                if self.heading.is_some_and(|(id, _)| id == *loc) {
                    self.heading = None;
                }
                if self.active.last().is_some_and(|(id, _)| id == loc)
                    && let Some((_, grid)) = self.active.pop()
                {
                    let parent_left = self
                        .active
                        .last()
                        .and_then(|(_, g)| g.cells.last())
                        .map_or(0, |cell| cell.left);
                    if let Some(table) = grid.build(tw(y), runs, parent_left, numbering) {
                        if let Some((_, parent)) = self.active.last_mut() {
                            if let Some(cell) = parent.cells.last_mut() {
                                cell.nested.push(Nested {
                                    start: grid.start,
                                    end: runs.len(),
                                    xml: table.xml,
                                });
                            } else {
                                parent.invalid = true;
                            }
                        } else {
                            if grid.spanning {
                                self.discarded_lines.extend(grid.lines);
                                let edges: Vec<_> = runs
                                    .drain(grid.start..)
                                    .filter(|r| r.mark.is_running())
                                    .collect();
                                runs.extend(edges);
                            } else {
                                runs.truncate(grid.start);
                            }
                            self.tables.push(table);
                        }
                    } else {
                        if let Some((_, parent)) = self.active.last_mut() {
                            parent.invalid = true;
                        }
                        warnings.push("复杂表格降级为定位段落".into());
                    }
                }
            }
        }
    }
}

impl Grid {
    fn build(
        &self,
        bottom: i32,
        runs: &[Run],
        parent_left: i32,
        numbering: &mut Numbering,
    ) -> Option<Table> {
        if self.invalid || self.cells.first()?.start != self.start || bottom <= self.top {
            return None;
        }
        let cols = self
            .cells
            .iter()
            .filter_map(|c| c.x.checked_add(c.w))
            .max()?;
        let rows = self
            .cells
            .iter()
            .filter_map(|c| c.y.checked_add(c.h))
            .max()?;
        if !(1..=63).contains(&cols) || rows > 10000 || rows * cols > 100000 {
            return None;
        }
        let mut xs = vec![None; cols + 1];
        let mut ys = vec![None; rows + 1];
        xs[0] = Some(self.left);
        ys[rows] = Some(bottom);
        let mut slots = BTreeMap::new();
        let mut nested_rows = vec![false; rows];
        for (i, c) in self.cells.iter().enumerate() {
            if c.w == 0
                || c.h == 0
                || c.x >= cols
                || c.y >= rows
                || c.h > rows - c.y
                || c.w > cols - c.x
            {
                return None;
            }
            nested_rows[c.y] |= !c.nested.is_empty();
            xs[c.x] = Some(c.left);
            ys[c.y] = Some(c.top);
            for row in c.y..c.y + c.h {
                if slots.insert((row, c.x), i).is_some() {
                    return None;
                }
            }
        }
        for j in 1..=cols {
            if xs[j].is_none() {
                let width = self
                    .widths
                    .get(j - 1)
                    .copied()
                    .filter(|w| *w > 0)
                    .or_else(|| {
                        if j >= 2 {
                            Some(xs[j - 1]? - xs[j - 2]?)
                        } else {
                            None
                        }
                    })
                    .unwrap_or(2880);
                xs[j] = Some(xs[j - 1]?.checked_add(width)?);
            }
        }
        let widths = xs
            .windows(2)
            .map(|p| Some(p[1]? - p[0]?))
            .collect::<Option<Vec<_>>>()?;
        if widths.iter().any(|w| *w < 1 || *w > 31680) {
            return None;
        }
        // Typst emits the cell start tag only on the first page of a split
        // row. Reassign its untagged continuation by horizontal position.
        let mut split = vec![Vec::new(); self.cells.len()];
        if self.spanning {
            for (i, cell) in self.cells.iter().enumerate() {
                let end = self.cells.get(i + 1).map_or(runs.len(), |c| c.start);
                // Empty cells on either side of the break can share a run index.
                let first = self.breaks.get(cell.fragment).copied().unwrap_or(end);
                for (offset, run) in runs[cell.start..end].iter().enumerate() {
                    if run.mark.is_running() {
                        continue;
                    }
                    let mut target = i;
                    if cell.start + offset >= first || cell.omitted.is_some() {
                        let x = tw(run.x);
                        let mut col = xs
                            .partition_point(|v| v.is_some_and(|pos| pos <= x))
                            .saturating_sub(1)
                            .min(cols - 1);
                        while col > 0 && !slots.contains_key(&(cell.y, col)) {
                            col -= 1;
                        }
                        if let Some(&j) = slots.get(&(cell.y, col))
                            && self.cells[j].omitted.is_none()
                        {
                            target = j;
                        }
                    }
                    split[target].push(run);
                }
            }
        }
        let mut borders = String::new();
        if self.spanning && !self.lines.is_empty() {
            borders.push_str("<w:tblBorders>");
            for edge in ["top", "left", "bottom", "right", "insideH", "insideV"] {
                borders.push_str(&format!(
                    r#"<w:{edge} w:val="single" w:sz="4" w:color="auto"/>"#
                ));
            }
            borders.push_str("</w:tblBorders>");
        }
        let mut xml = format!(
            r#"<w:tbl><w:tblPr><w:tblW w:w="{}" w:type="dxa"/><w:tblInd w:w="{}" w:type="dxa"/>{borders}<w:tblLayout w:type="fixed"/><w:tblCellMar><w:left w:w="0" w:type="dxa"/><w:right w:w="0" w:type="dxa"/></w:tblCellMar></w:tblPr><w:tblGrid>"#,
            widths.iter().sum::<i32>(),
            (self.left - parent_left).max(0)
        );
        for width in &widths {
            xml.push_str(&format!(r#"<w:gridCol w:w="{width}"/>"#));
        }
        xml.push_str("</w:tblGrid>");
        let mut header = true;
        for row in 0..rows {
            xml.push_str("<w:tr><w:trPr>");
            let before = (0..cols)
                .take_while(|&col| {
                    slots
                        .get(&(row, col))
                        .is_some_and(|&i| self.cells[i].omitted == Some("gridBefore"))
                })
                .count();
            let after = (0..cols)
                .rev()
                .take_while(|&col| {
                    slots
                        .get(&(row, col))
                        .is_some_and(|&i| self.cells[i].omitted == Some("gridAfter"))
                })
                .count();
            for (name, count) in [("gridBefore", before), ("gridAfter", after)] {
                if count > 0 {
                    xml.push_str(&format!(r#"<w:{name} w:val="{count}"/>"#));
                }
            }
            if !self.spanning {
                let height = ys[row + 1]? - ys[row]?;
                if height < 1 {
                    return None;
                }
                let rule = if nested_rows[row] { "atLeast" } else { "exact" };
                xml.push_str(&format!(
                    r#"<w:trHeight w:val="{height}" w:hRule="{rule}"/>"#
                ));
            }
            header &= self.cells[*slots.get(&(row, 0))?].header;
            if header {
                xml.push_str("<w:tblHeader/>");
            }
            xml.push_str("</w:trPr>");
            let mut col = before;
            while col < cols - after {
                let index = *slots.get(&(row, col))?;
                let c = &self.cells[index];
                let width = xs[col + c.w]? - xs[col]?;
                xml.push_str(&format!(
                    r#"<w:tc><w:tcPr><w:tcW w:w="{width}" w:type="dxa"/>"#
                ));
                if c.w > 1 {
                    xml.push_str(&format!(r#"<w:gridSpan w:val="{}"/>"#, c.w));
                }
                if c.h > 1 {
                    xml.push_str(if row == c.y {
                        r#"<w:vMerge w:val="restart"/>"#
                    } else {
                        "<w:vMerge/>"
                    });
                }
                let end = self
                    .cells
                    .get(index + 1)
                    .map_or(runs.len(), |next| next.start);
                xml.push_str(r#"<w:vAlign w:val="top"/></w:tcPr>"#);
                if c.y == row && self.spanning && c.nested.is_empty() {
                    cell_paragraph(
                        &mut xml,
                        split[index].iter().copied(),
                        c.left,
                        true,
                        numbering,
                    );
                } else if c.y == row {
                    let mut cursor = c.start;
                    for inner in &c.nested {
                        if inner.start > cursor {
                            cell_paragraph(
                                &mut xml,
                                &runs[cursor..inner.start],
                                c.left,
                                self.spanning,
                                numbering,
                            );
                        }
                        xml.push_str(&inner.xml);
                        cursor = inner.end;
                    }
                    // Word requires a paragraph after the last nested table.
                    cell_paragraph(
                        &mut xml,
                        &runs[cursor..end],
                        c.left,
                        self.spanning,
                        numbering,
                    );
                } else {
                    cell_paragraph(&mut xml, &[], c.left, self.spanning, numbering);
                }
                xml.push_str("</w:tc>");
                col += c.w;
            }
            xml.push_str("</w:tr>");
        }
        xml.push_str("</w:tbl>");
        Some(Table {
            top: self.top,
            bottom,
            xml,
        })
    }
}

fn cell_paragraph<'a, 'b: 'a>(
    xml: &mut String,
    runs: impl IntoIterator<Item = &'a Run<'b>>,
    left: i32,
    spanning: bool,
    numbering: &mut Numbering,
) {
    let runs: Vec<_> = runs
        .into_iter()
        .filter(|r| !spanning || !r.mark.is_running())
        .collect();
    let mut baseline = None;
    let mut in_list = false;
    let mut open = false;
    for (index, run) in runs.iter().enumerate() {
        let new_line = baseline.is_none_or(|last: f64| run.y - last > 2.);
        let marker = if new_line
            && let Some(next) = runs.get(index + 1)
            && (run.y - next.y).abs() < 2.
            && next.ordered.is_some()
        {
            numbering.marker(run, next, Some(left))
        } else {
            None
        };
        if !open || marker.is_some() || (in_list && run.ordered.is_none()) {
            if open {
                xml.push_str("</w:p>");
            }
            open = true;
            baseline = None;
            in_list = marker.is_some();
            let (num, ind) = if let Some((num, start, hanging)) = marker {
                (num, format!(r#"w:left="{start}" w:hanging="{hanging}""#))
            } else {
                let inset = (tw(run.x) - left).max(0);
                (String::new(), format!(r#"w:left="{inset}""#))
            };
            xml.push_str(&format!(r#"<w:p><w:pPr>{num}<w:spacing w:after="0" w:before="0"/><w:ind {ind}/><w:rPr><w:sz w:val="2"/></w:rPr></w:pPr>"#));
            if in_list {
                continue;
            }
        }
        if baseline.is_some() && new_line {
            xml.push_str("<w:r><w:br/></w:r>");
        }
        xml.push_str(&run.xml(None));
        baseline = Some(run.y);
    }
    if open {
        xml.push_str("</w:p>");
    } else {
        xml.push_str(r#"<w:p><w:pPr><w:spacing w:after="0" w:before="0"/><w:ind w:left="0"/><w:rPr><w:sz w:val="2"/></w:rPr></w:pPr></w:p>"#);
    }
}
