#set page(width: 320pt, height: 250pt, margin: 20pt)
#set text(size:11pt,hyphenate:false)
#set par(leading:0pt)
#set footnote.entry(indent:0pt)
#block(height:170pt)[Before]
#block(width:100%)[#list([Body#footnote[#[#set par(justify:true)
Note body is here and has many words which should wrap onto the next line of the page.]] more words in the list to wrap around. This line is still part of it.])]
End#footnote[Another.]