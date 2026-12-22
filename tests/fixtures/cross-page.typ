#set page(width: 320pt, height: 220pt, margin: 28pt)
#set text(font: "Calibri", size: 12pt, hyphenate: false)
#set par(leading: 5pt)
#let sentence = "Editors can change this text and let the rest of the paragraph move freely across pages. "
#(sentence * 6 + "MovingTarget " + sentence * 5 + "Finish.")
