use std::{
    collections::BTreeMap,
    io::{Cursor, Read},
};
use typst_more::{convert, docx::export};

fn xml(bytes: &[u8]) -> String {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut s = String::new();
    zip.by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut s)
        .unwrap();
    s
}

fn signatures(s: &str) -> Vec<String> {
    fn render(n: roxmltree::Node) -> String {
        let k = n.tag_name().name();
        if k == "t" {
            return n.text().unwrap_or("").to_owned();
        }
        let body = n
            .children()
            .filter(|c| c.is_element() && !c.tag_name().name().ends_with("Pr"))
            .map(render)
            .collect::<String>();
        if matches!(k, "r" | "oMath") {
            body
        } else {
            format!("{k}({body})")
        }
    }
    roxmltree::Document::parse(s)
        .unwrap()
        .descendants()
        .filter(|n| n.has_tag_name("oMath"))
        .map(render)
        .collect()
}

#[test]
fn centered_display_equations_do_not_accumulate_left_indent() {
    let src = include_str!("fixtures/math.typ");
    let first = export(src, &BTreeMap::new()).unwrap();
    let source = convert(Cursor::new(first.bytes), false).unwrap();
    let again = export(&source.source, &source.assets).unwrap();
    let s = xml(&again.bytes);
    assert_eq!(s.matches(r#"<m:jc m:val="center"/>"#).count(), 2);
    let doc = roxmltree::Document::parse(&s).unwrap();
    for p in doc
        .descendants()
        .filter(|p| p.has_tag_name("p") && p.children().any(|n| n.has_tag_name("oMathPara")))
    {
        let indent = p.descendants().find(|n| n.has_tag_name("ind")).unwrap();
        assert!(
            indent
                .attributes()
                .any(|a| a.name() == "left" && a.value() == "0")
        );
    }
}

#[test]
fn generated_formula_corpus_preserves_all_300_trees() {
    let src = include_str!("fixtures/math-corpus.typ");
    let mut expected = Vec::new();
    for a in ["a", "b", "c", "d", "e", "f", "g", "h", "x", "y"] {
        for n in 1..=5 {
            expected.extend([
                format!("f(num({a})den({n}))"),
                format!("rad(deg()e(sSub(e({a})sub({n}))))"),
                format!("rad(deg({n})e({a}))"),
                format!("sSubSup(e({a})sub(i)sup({n}))"),
                format!("f(num(sSup(e({a})sup(2)))den({n}))"),
                format!("f(num(rad(deg()e({a})))den(sSub(e({n})sub(i))))"),
            ]);
        }
    }
    let first = export(src, &BTreeMap::new()).unwrap();
    assert!(first.warnings.is_empty(), "{:?}", first.warnings);
    let converted = convert(Cursor::new(&first.bytes), false).unwrap();
    let again = export(&converted.source, &converted.assets).unwrap();
    for bytes in [first.bytes, again.bytes] {
        let actual = signatures(&xml(&bytes));
        assert_eq!(actual.len(), 300);
        for (i, (a, b)) in actual.iter().zip(&expected).enumerate() {
            assert_eq!(a, b, "formula {i}");
        }
    }
}

#[test]
fn matrices_and_operators_keep_their_native_slots() {
    let first = export(include_str!("fixtures/operators.typ"), &BTreeMap::new()).unwrap();
    assert!(first.warnings.is_empty(), "{:?}", first.warnings);
    let converted = convert(Cursor::new(&first.bytes), false).unwrap();
    let again = export(&converted.source, &converted.assets).unwrap();
    for bytes in [first.bytes, again.bytes] {
        let s = xml(&bytes);
        let actual = signatures(&s);
        assert_eq!(actual.len(), 5, "{actual:?}");
        assert_eq!(actual[0], "d(e(m(mr(e(1)e(2))mr(e(3)e(4)))))");
        assert_eq!(actual[1], "d(e(m(mr(e(a)e(b))mr(e(c)e(d)))))");
        assert!(s.contains(r#"<m:begChr m:val="[""#));
        assert!(s.contains(r#"<m:chr m:val="∑""#));
        assert!(s.contains(r#"<m:chr m:val="∫""#));
        assert_eq!(actual[2], "nary(sub(i=1)sup(n)e(sSub(e(x)sub(i))))");
        assert_eq!(actual[3], "nary(sub(0)sup(1)e(sSup(e(x)sup(2))dx))");
        assert_eq!(actual[4], "limLow(e(lim)lim(x→0))fd(e(x))");
    }
}

#[test]
fn unbounded_integrals_products_and_matrix_cells_survive_roundtrip() {
    let src = r#"
$ integral x dif x + 1 $

$ product_(j=1)^m y_j = z $

$ mat(delim: #none, frac(1,2), sqrt(x); y_i, 4) $
"#;
    let first = export(src, &BTreeMap::new()).unwrap();
    let converted = convert(Cursor::new(&first.bytes), false).unwrap();
    let again = export(&converted.source, &converted.assets).unwrap();
    for bytes in [first.bytes, again.bytes] {
        let s = xml(&bytes);
        let actual = signatures(&s);
        assert_eq!(actual.len(), 3, "{actual:?}");
        assert_eq!(actual[0], "nary(sub()sup()e(xdx))+1");
        assert_eq!(actual[1], "nary(sub(j=1)sup(m)e(sSub(e(y)sub(j))))=z");
        assert_eq!(
            actual[2],
            "m(mr(e(f(num(1)den(2)))e(rad(deg()e(x))))mr(e(sSub(e(y)sub(i)))e(4)))"
        );
    }
}

#[test]
fn libreoffice_formula_structures_survive_both_directions() {
    let src = r#"
$ lr("(" x mid("|") y mid("|") z ")") $

$ lr("[" frac(a,b) "]") $

$ lr(op("cos") frac(a,2)) $

$ attach(∰, b: 1, t: 2) x $

$ accent(a, "̂") + overline(b) $

$ attach(x, bl: 2, tl: 1) $

$ overbrace(x + y, 2) $
"#;
    let first = export(src, &BTreeMap::new()).unwrap();
    assert!(first.warnings.is_empty(), "{:?}", first.warnings);
    let converted = convert(Cursor::new(&first.bytes), false).unwrap();
    let again = export(&converted.source, &converted.assets).unwrap();
    for bytes in [first.bytes, again.bytes] {
        let s = xml(&bytes);
        assert_eq!(
            signatures(&s),
            [
                "d(e(x)e(y)e(z))",
                "d(e(f(num(a)den(b))))",
                "func(fName(cos)e(f(num(a)den(2))))",
                "nary(sub(1)sup(2)e(x))",
                "acc(e(a))+bar(e(b))",
                "sPre(sub(2)sup(1)e(x))",
                "limUpp(e(groupChr(e(x+y)))lim(2))",
            ]
        );
        for attr in [r#"sepChr m:val="|""#, r#"chr m:val="∰""#, r#"chr m:val="̂""#] {
            assert!(s.contains(attr), "{attr}");
        }
    }
}

#[test]
fn equation_arrays_arrows_and_borders_survive_both_directions() {
    let src = r#"
$ #box(stroke: (left: 0.5pt, right: 0.5pt, bottom: 0.5pt), inset: 2pt, $x$) $

$ cancel(y, angle: #90deg) $

$ attach(limits(e), b: stretch(→)) $

$ vec(delim: #none, a, b) $
"#;
    let first = export(src, &BTreeMap::new()).unwrap();
    assert!(first.warnings.is_empty(), "{:?}", first.warnings);
    let converted = convert(Cursor::new(&first.bytes), false).unwrap();
    let again = export(&converted.source, &converted.assets).unwrap();
    for bytes in [first.bytes, again.bytes] {
        let s = xml(&bytes);
        assert_eq!(
            signatures(&s),
            [
                "borderBox(e(x))",
                "borderBox(e(y))",
                "groupChr(e(e))",
                "eqArr(e(a)e(b))"
            ]
        );
        assert_eq!(s.matches("<m:hideTop").count(), 2);
        assert_eq!(s.matches("<m:hideLeft").count(), 1);
        assert_eq!(s.matches("<m:strikeH").count(), 1);
        assert!(s.contains(r#"chr m:val="→""#));
    }
}

#[test]
fn grouped_operands_and_full_borders_are_not_flattened() {
    let src = r#"
$ lr(attach(∰, b: 1, t: 2) x + 1) y $

$ #box(stroke: 0.5pt, inset: 2pt, $cancel(c, angle: #90deg)$) $
"#;
    let first = export(src, &BTreeMap::new()).unwrap();
    assert!(first.warnings.is_empty(), "{:?}", first.warnings);
    let converted = convert(Cursor::new(&first.bytes), false).unwrap();
    let again = export(&converted.source, &converted.assets).unwrap();
    for bytes in [first.bytes, again.bytes] {
        let s = xml(&bytes);
        assert_eq!(
            signatures(&s),
            ["nary(sub(1)sup(2)e(x+1))y", "borderBox(e(c))"]
        );
        assert!(!s.contains("<m:hide"));
    }
}

#[test]
fn fraction_styles_and_binomials_retain_the_correct_bars() {
    let src = r#"
$ frac(a,b,style: "horizontal") $

$ frac(c,d,style: "skewed") $

$ binom(n,k) $

$ vec(delim: #none, gap: #0pt, a, b) $
"#;
    let first = export(src, &BTreeMap::new()).unwrap();
    assert!(first.warnings.is_empty(), "{:?}", first.warnings);
    let converted = convert(Cursor::new(&first.bytes), false).unwrap();
    let again = export(&converted.source, &converted.assets).unwrap();
    for bytes in [first.bytes, again.bytes] {
        let s = xml(&bytes);
        assert_eq!(
            signatures(&s),
            [
                "f(num(a)den(b))",
                "f(num(c)den(d))",
                "d(e(f(num(n)den(k))))",
                "f(num(a)den(b))"
            ]
        );
        assert_eq!(s.matches(r#"<m:type m:val="noBar""#).count(), 2);
        for kind in ["lin", "skw"] {
            assert!(s.contains(&format!(r#"<m:type m:val="{kind}""#)));
        }
    }
}
