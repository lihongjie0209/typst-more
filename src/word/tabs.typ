// A Word tab stop is measured from the paragraph origin, not the previous run.
#let word-tabs(step, start, stops, ..items) = context {
  let x = start
  let fields = items.pos()
  let first = fields.first()
  h(start)
  first
  x += measure(first).width
  for field in fields.slice(1) {
    let w = measure(field).width
    let stop = stops.find(t => t.at(0) > x + 0.01pt)
    if stop == none {
      stop = ((calc.floor(x / step) + 1) * step, 0, false)
    }
    let gap = calc.max(0pt, stop.at(0) - x - w * stop.at(1))
    if stop.at(2) and gap > 0pt {
      let dots = if word-layout { calc.max(0pt, gap - measure([.]).width) } else { gap }
      box(width: gap, box(width: dots, repeat[.]))
    } else {
      h(if word-layout and stop.at(1) == 1 { calc.max(0pt, gap - 0.5pt) } else { gap })
    }
    if word-layout and stop.at(1) > 0 { box(field) } else { field }
    x += gap + w
  }
}

