//! Bounds and rendering shared by the DOCX and Markdown drawing exporters.
use typst::{
    foundations::{Content, Smart},
    introspection::{Location, Tag},
    layout::{Frame, FrameItem, Point, Rect, Transform},
    visualize::{Geometry, ImageKind, Paint, Shape},
};
use typst_layout::Page;

fn page(frame: Frame) -> Page {
    Page {
        frame,
        bleed: Default::default(),
        fill: Smart::Custom(None),
        numbering: None,
        supplement: Content::empty(),
        number: 1,
    }
}

fn union(a: Rect, b: Rect) -> Rect {
    Rect::new(a.min.min(b.min), a.max.max(b.max))
}

fn transformed(rect: Rect, ts: Transform) -> Rect {
    let Rect { min, max } = rect;
    let corner = min.transform(ts);
    [max, Point::new(max.x, min.y), Point::new(min.x, max.y)]
        .into_iter()
        .map(|p| p.transform(ts))
        .fold(Rect::new(corner, corner), |r, p| {
            Rect::new(r.min.min(p), r.max.max(p))
        })
}

fn complex_paint(p: &Paint) -> bool {
    !matches!(p, Paint::Solid(c) if c.alpha().unwrap_or(1.) == 1.)
}

fn complex_shape(s: &Shape) -> bool {
    matches!(s.geometry, Geometry::Curve(_))
        || s.fill.as_ref().is_some_and(complex_paint)
        || s.stroke
            .as_ref()
            .is_some_and(|p| p.dash.is_some() || complex_paint(&p.paint))
}

#[derive(Default)]
struct Drawing {
    vector: bool,
    editable: bool,
    placement: Option<Location>,
}

impl Drawing {
    // A layout frame does not bound the ink: strokes, negative coordinates
    // and rotated children can all extend past it. Apply clips locally.
    fn frame(&mut self, frame: &Frame) -> Option<Rect> {
        frame
            .items()
            .filter_map(|(pos, item)| {
                let b = self.item(item)?;
                Some(Rect::new(b.min + *pos, b.max + *pos))
            })
            .reduce(union)
    }

    fn item(&mut self, item: &FrameItem) -> Option<Rect> {
        match item {
            FrameItem::Shape(s, _) => {
                self.vector |= complex_shape(s);
                Some(s.bbox(true))
            }
            FrameItem::Image(image, size, _) => {
                self.vector |= matches!(image.kind(), ImageKind::Svg(_));
                Some(Rect::from_pos_size(Point::zero(), *size))
            }
            FrameItem::Group(g) => {
                let mut bounds = self.frame(&g.frame)?;
                if let Some(clip) = &g.clip {
                    let clip = clip.bbox(None);
                    bounds = Rect::new(bounds.min.max(clip.min), bounds.max.min(clip.max));
                    if bounds.min.x >= bounds.max.x || bounds.min.y >= bounds.max.y {
                        return None;
                    }
                }
                Some(transformed(bounds, g.transform))
            }
            FrameItem::Text(t) => {
                // Diagram labels placed on the canvas (e.g. CeTZ) must follow
                // the curves when the user moves the picture in Word.
                self.editable |= self.placement.is_none();
                let b = t.bbox();
                (b.min.x <= b.max.x && b.min.y <= b.max.y).then_some(b)
            }
            FrameItem::Tag(tag @ Tag::Start(c, _)) if c.elem().name() == "place" => {
                self.placement.get_or_insert(tag.location());
                None
            }
            FrameItem::Tag(Tag::End(id, ..)) => {
                if self.placement == Some(*id) {
                    self.placement = None;
                }
                None
            }
            FrameItem::Link(..) | FrameItem::Tag(..) => {
                self.editable = true;
                None
            }
        }
    }
}

pub(crate) fn html_svg(frame: &Frame) -> String {
    let mut bounds = Rect::from_pos_size(Point::zero(), frame.size());
    if let Some(ink) = Drawing::default().frame(frame) {
        bounds = union(bounds, ink);
    }
    let mut frame = frame.clone();
    frame.translate(-bounds.min);
    frame.set_size(bounds.size());
    typst_svg::svg(&page(frame), &Default::default())
}

/// Preserve the original item, including clip paths and relative transforms.
/// Only collapse isolated drawing groups. Body text and structural tags must
/// still pass through the editable Word writer.
pub(crate) fn word_page(item: &FrameItem, ts: Transform) -> Option<(Point, Page)> {
    let mut drawing = Drawing::default();
    match item {
        FrameItem::Group(g) => {
            if g.frame.kind().is_soft() && g.transform.is_identity() && g.clip.is_none() {
                return None;
            }
            drawing.vector = g.clip.is_some() || !g.transform.is_only_translate();
        }
        FrameItem::Image(i, ..) if matches!(i.kind(), ImageKind::Svg(_)) => {}
        FrameItem::Shape(s, _) if complex_shape(s) || !ts.is_only_translate() => {}
        _ => return None,
    }
    let bounds = drawing.item(item)?;
    if drawing.editable || (!drawing.vector && ts.is_only_translate()) {
        return None;
    }
    let linear = Transform {
        tx: Default::default(),
        ty: Default::default(),
        ..ts
    };
    let bounds = transformed(bounds, linear);
    let size = bounds.size();
    if ![size.x.to_pt(), size.y.to_pt()]
        .iter()
        .all(|&n| n.is_finite() && n > 0.)
    {
        return None;
    }
    let mut frame = Frame::soft(size);
    frame.push(Point::zero(), item.clone());
    if !linear.is_identity() {
        frame.transform(linear)
    }
    frame.translate(-bounds.min);
    Some((bounds.min, page(frame)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use typst::{layout::Abs, syntax::Span, visualize::Color};
    fn point(x: f64, y: f64) -> Point {
        Point::new(Abs::pt(x), Abs::pt(y))
    }

    #[test]
    fn transformed_bounds_include_all_corners() {
        let rect = Rect::new(point(-1., -2.), point(4., 3.));
        let ts = Transform {
            kx: typst::layout::Ratio::new(-2.),
            tx: Abs::pt(5.),
            ..Transform::identity()
        };
        assert_eq!(
            transformed(rect, ts),
            Rect::new(point(-2., -2.), point(13., 3.))
        );
    }

    #[test]
    fn negative_coordinates_and_stroke_expand_svg_viewport() {
        let mut frame = Frame::hard(point(10., 10.).to_size());
        let rect = Geometry::Rect(point(12., 8.).to_size()).stroked(
            typst::visualize::FixedStroke::from_pair(Color::BLACK, Abs::pt(2.)),
        );
        frame.push(point(-4., -3.), FrameItem::Shape(rect, Span::detached()));
        let svg = html_svg(&frame);
        assert!(svg.contains(r#"viewBox="0 0 15 14""#), "{svg}");
    }
}
