#set page(width: 320pt, height: 250pt, margin: 30pt, header: [Header], footer: [Footer])
#set text(size: 11pt, hyphenate: false)
Start#footnote[First note.] and second#footnote[NoteBegin #("This is a long note with several short words. " * 28) #link("https://example.org/")[NoteEnd]].

BodyContinuation

#pagebreak()
FinalBody#footnote[Final note.]
