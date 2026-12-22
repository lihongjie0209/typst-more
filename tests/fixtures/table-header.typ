#set page(width: 380pt, height: 360pt, margin: 30pt)
#table(
  columns: (180pt, 130pt),
  table.header([Name], [Cost]),
  ..range(40).map(n => ([Item #n], [#n])).flatten(),
)

Tail
