#set page(width: 420pt, height: 700pt, margin: 30pt)
#for letter in ("a", "b", "c", "d", "e", "f", "g", "h", "x", "y") {
  let base = text(letter)
  for number in range(1, 6) {
    let digit = text(str(number))
    [
      $ frac(#base, #digit) $

      $ sqrt(attach(#base, br: #digit)) $

      $ root(#digit, #base) $

      $ attach(#base, br: i, tr: #digit) $

      $ frac(attach(#base, tr: 2), #digit) $

      $ frac(sqrt(#base), attach(#digit, br: i)) $

    ]
  }
}
