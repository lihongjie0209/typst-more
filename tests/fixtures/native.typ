#set page(width: 500pt, height: 600pt, margin: 60pt,
  header: [Example report],
  footer: context [Page #counter(page).display("1") of #counter(page).final().first()])
#set text(font:"Calibri",size:12pt)
= Introduction <intro>
Read #link("https://example.org/?a=1&b=2")[the site] and check#footnote[First note.] this.#footnote[Second note.]

#pagebreak()
Return to #link(<intro>)[the introduction].
