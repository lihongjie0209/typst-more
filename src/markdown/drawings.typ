// Use paged layout for drawings only. Outside a drawing, retain floating
// content at its text anchor, since HTML otherwise drops place elements.
#show place: it => context if target() == "html" { it.body } else { it }
#show curve: it => html.frame(it)
#show line: it => html.frame(it)
#show rect: it => html.frame(it)
#show square: it => html.frame(it)
#show circle: it => html.frame(it)
#show ellipse: it => html.frame(it)
#show polygon: it => html.frame(it)
#show rotate: it => html.frame(it)
#show scale: it => html.frame(it)
#show skew: it => html.frame(it)
#show move: it => html.frame(it)
// A canvas is usually a fixed-size box or block of positioned elements.
// Keep ordinary paragraphs, tables and images on the semantic HTML path.
#let typst-more-drawing(it) = {
  let body = it.fields().at("body", default: none)
  if type(body) != content { return it }
  if body.func() == align { body = body.body }
  let parts = body.fields().at("children", default: (body,))
  let shapes = (curve, line, polygon, ellipse, circle, rect, square, rotate, scale, skew)
  let is-shape(p) = if p.func() == place { p.body.func() in shapes } else { p.func() in shapes }
  if parts.any(is-shape) and parts.all(p => p == [ ] or p.func() in (place, move, ..shapes)) {
    html.frame(it)
  } else {
    it
  }
}
#show box: typst-more-drawing
#show block: typst-more-drawing
