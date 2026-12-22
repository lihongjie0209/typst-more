//! Rejoin automatically wrapped lines only when a complete Typst paragraph
//! agrees with its shaped text. Other frames keep the positioned line layout.
use super::{Page, Run, native::Section, tw};
use std::ops::ControlFlow;
use typst::{
    foundations::{Content, PlainText},
    introspection::{Location, Tag},
};

#[derive(Default)]
pub(super) struct Paragraphs {
    active: Option<(Location, usize, Content, f64)>,
    complete: Vec<Option<Source>>,
}
struct Source {
    text: String,
    breaks: Vec<usize>,
    width: f64,
    runs: usize,
}
impl Paragraphs {
    pub fn next_key(&self) -> usize {
        self.complete.len()
    }

    // A paragraph tag can start and end in different page frames.
    pub fn record(&mut self) -> Option<usize> {
        let (_, count, _, _) = self.active.as_mut()?;
        *count += 1;
        Some(self.complete.len() - 1)
    }

    pub fn tag(&mut self, tag: &Tag, width: f64) {
        match tag {
            Tag::Start(c, _) if c.elem().name() == "par" => {
                self.complete.push(None);
                self.active = Some((tag.location(), 0, c.clone(), width));
            }
            Tag::End(id, ..) if self.active.as_ref().is_some_and(|a| a.0 == *id) => {
                let Some((_, count, c, width)) = self.active.take() else {
                    return;
                };
                if count < 2 {
                    return;
                }
                let mut text = String::new();
                let mut breaks = vec![];
                let _ = c.traverse(&mut |elem| {
                    if elem.elem().name() == "linebreak" {
                        breaks.push(text.len());
                    } else if elem.with::<dyn PlainText>().is_some() {
                        text.push_str(&elem.plain_text());
                    }
                    ControlFlow::<()>::Continue(())
                });
                if let Some(slot) = self.complete.last_mut() {
                    *slot = Some(Source {
                        text,
                        breaks,
                        width,
                        runs: count,
                    });
                }
            }
            _ => {}
        }
    }

    pub fn group<'a>(&self, mut lines: Vec<Vec<Run<'a>>>, page_width: i32) -> Vec<Block<'a>> {
        for line in &mut lines {
            line.sort_by(|a, b| a.x.total_cmp(&b.x));
        }
        let mut result = vec![];
        let mut i = 0;
        while i < lines.len() {
            let mut end = i + 1;
            let mut layout = None;
            if let Some(key) = lines[i].first().and_then(|r| r.paragraph) {
                while end < lines.len()
                    && lines[end].first().is_some_and(|r| r.paragraph == Some(key))
                {
                    end += 1;
                }
                if end > i + 1 && lines[i..end].iter().flatten().all(|r| r.plain(key)) {
                    let step = (lines[end - 1][0].y - lines[i][0].y) / (end - i - 1) as f64;
                    let rows = lines[i..end].iter().map(|line| (false, line.as_slice()));
                    layout = self.complete[key]
                        .as_ref()
                        .and_then(|s| s.layout(rows, tw(step), page_width));
                }
            }
            if let Some(l) = layout {
                let mut runs = vec![];
                for (index, line) in lines[i..end].iter_mut().enumerate() {
                    line[0].hard_break = l.hard.binary_search(&index).is_ok();
                    runs.append(line);
                }
                result.push(Block {
                    runs,
                    layout: Some(l),
                });
            } else {
                for line in &mut lines[i..end] {
                    result.push(Block {
                        runs: std::mem::take(line),
                        layout: None,
                    });
                }
            }
            i = end;
        }
        result
    }
}

pub(super) struct Block<'a> {
    pub runs: Vec<Run<'a>>,
    pub layout: Option<Layout>,
}
pub(super) struct Layout {
    pub step: i32,
    pub extra_height: i32,
    pub left: i32,
    pub right: i32,
    pub first: i32,
    hard: Vec<usize>,
}

impl Run<'_> {
    fn plain(&self, key: usize) -> bool {
        self.equation.is_none()
            && self.paragraph == Some(key)
            && self.heading.is_none()
            && self.ordered.is_none()
    }
}

impl Source {
    // The flag marks a new physical page, where the vertical coordinate resets.
    fn layout<'a>(
        &self,
        lines: impl Iterator<Item = (bool, &'a [Run<'a>])> + Clone,
        step: i32,
        page_width: i32,
    ) -> Option<Layout> {
        let mut head = lines.clone();
        let first = &head.next()?.1[0];
        let left = tw(head.next()?.1[0].x);
        let mut prev_y = first.y;
        if step <= 0
            || step < tw(first.item.size.to_pt() * 0.8)
            || step > tw(first.item.size.to_pt() * 3.0)
        {
            return None;
        }
        let mut text = String::new();
        let mut hard = vec![];
        let mut count = 0;
        let mut max_x = 0;
        for (i, (new_page, line)) in lines.enumerate() {
            if i > 0
                && (tw(line[0].x).abs_diff(left) > 2
                    || (!new_page && tw(line[0].y - prev_y).abs_diff(step) > 4))
            {
                return None;
            }
            prev_y = line[0].y;
            if self.breaks.get(hard.len()) == Some(&text.len()) {
                hard.push(i);
            }
            let mut end = line[0].x;
            for r in line {
                if (r.x - end).abs() > 1.5 {
                    return None;
                }
                text.push_str(&r.item.text);
                count += 1;
                end = r.x + r.item.width().to_pt();
            }
            max_x = max_x.max(tw(end));
        }
        if count != self.runs || text != self.text || self.breaks.len() != hard.len() {
            return None;
        }
        // A paragraph can be flattened into the page itself. In that case
        // estimate the far margin by symmetry, never cutting into visible text.
        if !(0..page_width).contains(&left) || !(0..page_width).contains(&tw(first.x)) {
            return None;
        }
        let frame_width = tw(self.width);
        let right = if frame_width == page_width {
            left
        } else {
            page_width - left - frame_width
        };
        let right = right.min(page_width - max_x).max(0);
        Some(Layout {
            step,
            extra_height: tw(prev_y - first.y),
            left,
            right,
            first: tw(first.x) - left,
            hard,
        })
    }
}

impl Block<'_> {
    fn belongs_to(&self, key: usize) -> bool {
        self.layout.is_none() && !self.runs.is_empty() && self.runs.iter().all(|r| r.plain(key))
    }
}

impl Paragraphs {
    pub fn join_pages<'a>(&self, pages: Vec<Page<'a>>, sections: &[Section]) -> Vec<Page<'a>> {
        let mut result = Vec::new();
        let mut pending = pages.into_iter();
        while let Some(mut page) = pending.next() {
            while let Some(join) = self.continuation(&page, pending.as_slice(), sections) {
                let mut lines = page.blocks.split_off(join.start);
                for mut next in pending.by_ref().take(join.pages) {
                    let n = next
                        .blocks
                        .iter()
                        .take_while(|b| b.belongs_to(join.key))
                        .count();
                    lines.extend(next.blocks.drain(..n));
                    page.blocks.extend(next.blocks);
                }
                let mut runs = Vec::new();
                for (i, mut line) in lines.into_iter().enumerate() {
                    line.runs[0].hard_break = join.layout.hard.binary_search(&i).is_ok();
                    runs.append(&mut line.runs);
                }
                page.blocks.insert(
                    join.start,
                    Block {
                        runs,
                        layout: Some(join.layout),
                    },
                );
                page.margins = Some(join.margins);
            }
            result.push(page);
        }
        result
    }

    fn continuation(&self, page: &Page, rest: &[Page], sections: &[Section]) -> Option<Join> {
        if rest.is_empty() || !page.art.is_empty() || !page.tables.is_empty() {
            return None;
        }
        let key = page.blocks.last()?.runs.first()?.paragraph?;
        // A rejected multi-page paragraph cannot be restored from a suffix.
        if key < page.first_key {
            return None;
        }
        let source = self.complete[key].as_ref()?;
        if !rest[0].blocks.first()?.belongs_to(key) {
            return None;
        }
        let start = page.blocks.len()
            - page
                .blocks
                .iter()
                .rev()
                .take_while(|b| b.belongs_to(key))
                .count();
        if start == page.blocks.len() {
            return None;
        }

        // Inspect the full source span before removing any physical page.
        let mut parts = vec![&page.blocks[start..]];
        for next in rest {
            let running = &sections[next.section];
            if !running.refs.is_empty()
                || running.title
                || running.margins != sections[page.section].margins
                || (page.w, page.h) != (next.w, next.h)
                || !next.art.is_empty()
                || !next.tables.is_empty()
            {
                break;
            }
            let count = next.blocks.iter().take_while(|b| b.belongs_to(key)).count();
            if count == 0 {
                break;
            }
            parts.push(&next.blocks[..count]);
            if count < next.blocks.len() {
                break;
            }
        }
        if parts.len() < 2 {
            return None;
        }
        let longest = parts.iter().max_by_key(|part| part.len())?;
        if longest.len() < 2 {
            return None;
        }
        let step =
            tw((longest.last()?.runs[0].y - longest[0].runs[0].y) / (longest.len() - 1) as f64);
        if !(1..=page.h).contains(&step) {
            return None;
        }
        let lines = parts.iter().flat_map(|part| {
            part.iter()
                .enumerate()
                .map(|(i, b)| (i == 0, b.runs.as_slice()))
        });
        let layout = source.layout(lines, step, page.w)?;

        // A partial first page can end earlier than a full page when a
        // preceding paragraph adds spacing. Allow up to one line of slack.
        let edge = |r: &Run| tw(r.y + r.item.size.to_pt() * 0.22);
        let top = edge(&parts[1][0].runs[0]).checked_sub(step)?;
        if top < sections[page.section].margins[0]
            || top >= page.h
            || edge(page.blocks.first()?.runs.first()?) < top
            || parts[1..]
                .iter()
                .any(|p| edge(&p[0].runs[0]).abs_diff(top + step) > 4)
        {
            return None;
        }
        let mut min_gap = page.h;
        let mut max_gap = 0;
        for part in &parts[..parts.len() - 1] {
            let gap = page.h.checked_sub(edge(&part.last()?.runs[0]))?;
            min_gap = min_gap.min(gap);
            max_gap = max_gap.max(gap);
        }
        if min_gap < sections[page.section].margins[1] || max_gap - min_gap > step {
            return None;
        }
        let bottom = (min_gap - step / 2).max(sections[page.section].margins[1]);
        let margins = page.margins.unwrap_or((top, bottom));
        if margins.0.abs_diff(top) > 4
            || margins.1 > min_gap
            || max_gap - margins.1 > step + step / 2
        {
            return None;
        }
        Some(Join {
            key,
            start,
            pages: parts.len() - 1,
            layout,
            margins,
        })
    }
}

struct Join {
    key: usize,
    start: usize,
    pages: usize,
    layout: Layout,
    margins: (i32, i32),
}
