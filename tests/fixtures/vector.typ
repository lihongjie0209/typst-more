#set page(width: 320pt, height: 300pt, margin: 30pt)
Before

#curve(stroke: (paint: blue, thickness: 4pt, dash: "dashed"),
  curve.move((0pt, 50pt)),
  curve.cubic((25pt, 0pt), (75pt, 0pt), (100pt, 50pt)))

#box(width: 80pt, height: 45pt, clip: true)[
  #place(top+left)[#circle(radius: 23pt, fill: gradient.linear(red,blue))]
  #place(top+left, dx: 20pt, dy: 10pt)[#rotate(25deg)[#ellipse(width: 44pt,height: 16pt,fill: rgb("#00880088"))]]
]

After
