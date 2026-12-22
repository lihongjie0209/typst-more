use std::{
    collections::BTreeMap,
    io::{Cursor, Read},
};
use typst_more::docx::export;

fn document(src: &str) -> String {
    part(src, "word/document.xml")
}
#[test]
fn large_gaps_do_not_stretch_the_line_box() {
    let s = document("#set text(size: 12pt)\nTop\n\n#v(450pt)\n\nFooter");
    let xml = roxmltree::Document::parse(&s).unwrap();
    for n in xml
        .descendants()
        .filter(|n| n.tag_name().name() == "spacing")
    {
        let height = n
            .attributes()
            .find(|a| a.name() == "line")
            .unwrap()
            .value()
            .parse::<i32>()
            .unwrap();
        assert!(height <= 320, "line height {height} twips");
    }
}
#[test]
fn evaluated_typst_becomes_editable_and_escaped() {
    let src = r##"#let name = "A&B <Test>"
= #name
#text(fill: rgb("#ba0044"))[hello]
#pagebreak()
#for i in range(3) [#i]"##;
    let s = document(src);
    assert!(s.contains("A&amp;B &lt;Test&gt;") || s.contains("A&amp;B"));
    let styles = part(src, "word/styles.xml");
    let xml = roxmltree::Document::parse(&styles).unwrap();
    let normal = xml
        .descendants()
        .find(|n| {
            n.attributes()
                .any(|a| a.name() == "styleId" && a.value() == "Normal")
        })
        .unwrap();
    assert!(normal.descendants().any(|n| {
        n.tag_name().name() == "color"
            && n.attributes()
                .any(|a| a.value().eq_ignore_ascii_case("ba0044"))
    }));
    assert!(s.contains(r#"<w:pStyle w:val="Normal"/>"#));
    assert_eq!(s.matches("<w:sectPr>").count(), 2);
    assert!(s.contains("012") || s.contains(">2</w:t>"));
    assert!(s.contains("w:outlineLvl"));
}
#[test]
fn simple_table_has_editable_cells() {
    let s = document("#table(columns: (100pt, 80pt), [One], [Two], [Three], [Four])");
    assert_eq!(s.matches("<w:tc>").count(), 4);
    assert_eq!(s.matches("Three").count(), 1);
}

#[test]
fn merged_cells_start_at_top_and_prices_retain_their_inset() {
    let s = document(
        "#table(columns: (120pt,120pt), inset:0pt, table.cell(rowspan:2)[A], [#align(right)[123]], [B])",
    );
    assert!(s.contains(r#"<w:vMerge w:val="restart"/>"#) && s.contains("<w:vMerge/>"));
    assert!(s.contains(r#"<w:vAlign w:val="top"/>"#));
    let parsed = roxmltree::Document::parse(&s).unwrap();
    assert!(
        parsed
            .descendants()
            .filter(|n| n.tag_name().name() == "ind")
            .flat_map(|n| n.attributes())
            .any(|a| a.name() == "left" && a.value().parse::<i32>().unwrap() > 1600)
    );
}

#[test]
fn real_list_uses_numbering_part_instead_of_literal_markers() {
    let s = document("- Alpha\n- Beta\n\n+ First\n+ Second");
    assert_eq!(s.matches("<w:numPr>").count(), 4);
    assert!(!s.contains(">•</w:t>"));
}

#[test]
fn landscape_and_embedded_image_survive_export() {
    let original =
        typst_more::convert(Cursor::new(include_bytes!("fixtures/advanced.docx")), false).unwrap();
    let doc = export(&original.source, &original.assets).unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(doc.bytes)).unwrap();
    let mut media = vec![];
    zip.by_name("word/media/image1.png")
        .unwrap()
        .read_to_end(&mut media)
        .unwrap();
    assert_eq!(media, original.assets["assets/image-1.png"]);
    let mut xml = String::new();
    zip.by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    assert!(xml.contains(r#"w:orient="landscape""#));
    assert!(xml.contains(r#"<w:gridSpan w:val="2"/>"#));
    assert!(xml.contains("w:vMerge"));
}

#[test]
fn invalid_typst_returns_no_package() {
    assert!(export("#unknown-function()", &BTreeMap::new()).is_err());
}

#[test]
fn discretionary_and_zero_width_characters_survive_xml_export() {
    let s = document("#text(\"co\\u{ad}operate\\u{200b}\")");
    assert!(s.contains("<w:softHyphen/>") && s.contains('\u{200b}'));
}

fn paragraphs(s: &str) -> Vec<String> {
    let xml = roxmltree::Document::parse(s).unwrap();
    xml.descendants()
        .filter(|n| n.tag_name().name() == "p")
        .map(|p| {
            p.descendants()
                .filter(|n| n.is_element())
                .filter_map(|n| match n.tag_name().name() {
                    "t" => n.text(),
                    "br" => Some("\n"),
                    _ => None,
                })
                .collect()
        })
        .collect()
}

#[test]
fn soft_wraps_become_one_editable_paragraph_with_runs() {
    let txt = "A simple sentence with several words that should wrap across many lines in this narrow document.";
    let src = format!(
        r#"#set page(width: 165pt, height: 600pt, margin: 15pt)
#set text(size: 11pt, hyphenate: false)
{}

Next paragraph."#,
        txt.replace("several", "*several*")
    );
    let xml = document(&src);
    assert_eq!(paragraphs(&xml), [txt, "Next paragraph."]);
    assert!(xml.contains("<w:b/>"));
    assert!(xml.contains("w:right=\"300\""));
}

#[test]
fn forced_break_stays_within_paragraph() {
    let s = document("First#linebreak()Second\n\nLast");
    assert_eq!(paragraphs(&s), ["First\nSecond", "Last"]);
}

#[test]
fn chinese_soft_wrap_does_not_create_spaces() {
    let txt = "这是一段用来验证中文自动换行的普通文字。排版结束以后应该保留完整段落。";
    let s = document(&format!(
        "#set page(width: 144pt, height: 500pt, margin: 12pt)\n#set text(font: \"Noto Serif CJK SC\",lang:\"zh\")\n{txt}"
    ));
    assert_eq!(paragraphs(&s), [txt]);
}

fn part(src: &str, path: &str) -> String {
    let doc = export(src, &BTreeMap::new()).unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(doc.bytes)).unwrap();
    let mut xml = String::new();
    zip.by_name(path).unwrap().read_to_string(&mut xml).unwrap();
    roxmltree::Document::parse(&xml).unwrap();
    xml
}

#[test]
fn native_styles_are_registered_and_linked() {
    let src = include_str!("fixtures/styles.typ");
    let styles = part(src, "word/styles.xml");
    assert!(styles.contains(r#"w:styleId="Normal""#));
    assert!(styles.contains(r#"w:styleId="Heading1""#));
    assert!(styles.contains(r#"w:styleId="Heading2""#));
    assert!(styles.contains(r#"<w:sz w:val="36"/>"#));
    assert!(styles.contains("134568"));
    assert!(part(src, "word/_rels/document.xml.rels").contains(r#"/styles" Target="styles.xml""#));
    assert!(part(src, "[Content_Types].xml").contains("/word/styles.xml"));
}

#[test]
fn common_properties_inherit_but_local_overrides_survive() {
    let s = document(include_str!("fixtures/styles.typ"));
    assert_eq!(s.matches(r#"<w:pStyle w:val="Heading1"/>"#).count(), 2);
    assert_eq!(s.matches(r#"<w:pStyle w:val="Heading2"/>"#).count(), 1);
    assert_eq!(s.matches(r#"<w:pStyle w:val="Normal"/>"#).count(), 3);
    assert!(!s.contains("134568"));
    assert!(!s.contains(r#"<w:sz w:val="24"/>"#));
    assert!(s.contains("<w:b/>"));
    assert!(s.contains("<w:color "));
}

#[test]
fn style_defaults_consider_later_pages_and_keep_exceptions() {
    let src = "#text(size: 20pt)[Large]\n#pagebreak()\n#set text(size: 11pt)\nThe usual body text.";
    let s = document(src);
    assert!(s.contains(r#"<w:sz w:val="40"/>"#));
    assert!(!s.contains(r#"<w:sz w:val="22"/>"#));
    assert!(part(src, "word/styles.xml").contains(r#"<w:sz w:val="22"/>"#));
}

#[test]
fn heading_levels_and_explicit_weight_reset_survive() {
    let src = r#"= Long bold title #text(weight: "regular")[plain]
========= Deep"#;
    let s = document(src);
    assert!(s.contains(r#"<w:b w:val="0"/>"#));
    assert!(s.contains(r#"<w:pStyle w:val="Heading9"/>"#));
    let styles = part(src, "word/styles.xml");
    assert!(styles.contains(r#"w:styleId="Heading9""#));
    assert!(styles.contains(r#"<w:outlineLvl w:val="8"/>"#));
}

#[test]
fn automatic_page_boundary_does_not_split_a_paragraph() {
    let src = include_str!("fixtures/cross-page.typ");
    let xml = document(src);
    let sentence =
        "Editors can change this text and let the rest of the paragraph move freely across pages. ";
    assert_eq!(
        paragraphs(&xml),
        [format!(
            "{}MovingTarget {}Finish.",
            sentence.repeat(6),
            sentence.repeat(5)
        )]
    );
    assert_eq!(xml.matches("<w:sectPr>").count(), 1);
    assert!(!xml.contains(r#"<w:pgMar w:top="0""#));
}

#[test]
fn long_paragraph_retains_manual_break_and_following_paragraph() {
    let text = "Short words fit in a narrow column. ".repeat(23);
    let src = format!(
        "#set page(width: 210pt,height: 170pt,margin: 20pt)\n#set text(hyphenate:false)\n{}End#linebreak()Again {}Done\n\nSeparate.",
        text, text
    );
    let xml = document(&src);
    assert_eq!(
        paragraphs(&xml),
        [format!("{text}End\nAgain {text}Done"), "Separate.".into()]
    );
    assert_eq!(xml.matches("<w:sectPr>").count(), 1);
}

#[test]
fn explicit_break_and_page_size_change_remain_separate() {
    let xml = document("First\n#pagebreak()\nSecond\n#set page(width: 400pt)\nThird");
    assert_eq!(paragraphs(&xml), ["First", "Second", "Third"]);
    assert_eq!(xml.matches("<w:sectPr>").count(), 3);
}

#[test]
fn chinese_paragraphs_cross_pages_without_inserting_spaces() {
    let text = "正文在分页处保持连续，编辑后文字可以自动换页。".repeat(18);
    let src = format!(
        "#set page(width: 260pt,height: 220pt,margin: 20pt)\n#set text(font: \"Noto Serif CJK SC\",lang:\"zh\")\n{text}\n\n{text}"
    );
    let xml = document(&src);
    assert_eq!(paragraphs(&xml), [text.as_str(), text.as_str()]);
    assert_eq!(xml.matches("<w:sectPr>").count(), 1);
}

#[test]
fn explicit_page_break_after_a_continuation_is_retained() {
    let src = format!(
        "{}\n#pagebreak()\nNew page.",
        include_str!("fixtures/cross-page.typ")
    );
    let xml = document(&src);
    assert_eq!(xml.matches("<w:sectPr>").count(), 2);
    assert_eq!(paragraphs(&xml).len(), 2);
    assert_eq!(paragraphs(&xml)[1], "New page.");
}

const NATIVE: &str = include_str!("fixtures/native.typ");

#[test]
fn native_running_content_is_separate_and_has_live_fields() {
    let body = document(NATIVE);
    assert!(body.contains("<w:headerReference ") && body.contains("<w:footerReference "));
    assert!(!body.contains("Example report"));
    assert!(part(NATIVE, "word/header1.xml").contains("Example report"));
    let footer = part(NATIVE, "word/footer1.xml");
    assert!(footer.contains("PAGE ") && footer.contains("NUMPAGES "));
    assert!(part(NATIVE, "word/_rels/document.xml.rels").contains("/footer\""));
}

#[test]
fn page_numbering_keeps_static_digits_and_uses_both_fields() {
    let src = r#"#set page(numbering:"1 / 1",header:[Version 1])
Text"#;
    assert!(part(src, "word/header1.xml").contains("Version 1"));
    let footer = part(src, "word/footer1.xml");
    assert!(footer.contains(" PAGE ") && footer.contains(" NUMPAGES "));
}

#[test]
fn native_hyperlinks_have_external_targets_and_internal_bookmarks() {
    let body = document(NATIVE);
    assert!(body.contains("<w:hyperlink r:id="));
    assert!(body.contains("<w:hyperlink w:anchor="));
    assert!(body.contains("<w:bookmarkStart ") && body.contains("<w:bookmarkEnd "));
    assert!(
        part(NATIVE, "word/_rels/document.xml.rels").contains("https://example.org/?a=1&amp;b=2")
    );
}

#[test]
fn native_notes_use_references_and_keep_their_own_links() {
    let src =
        r#"One#footnote[See #link("https://example.org")[example].] two#footnote[Second note.]"#;
    let body = document(src);
    assert_eq!(body.matches("<w:footnoteReference ").count(), 2);
    assert!(!body.contains("Second note."));
    let notes = part(src, "word/footnotes.xml");
    assert_eq!(notes.matches("<w:footnoteRef/>").count(), 2);
    assert!(notes.contains("Second note.") && notes.contains("<w:hyperlink "));
    assert!(part(src, "word/_rels/footnotes.xml.rels").contains("https://example.org"));
}

#[test]
fn native_first_and_even_headers_have_distinct_references() {
    let src = include_str!("fixtures/variants.typ");
    let body = document(src);
    assert!(body.contains(r#"<w:headerReference w:type="first""#));
    assert!(body.contains(r#"<w:headerReference w:type="even""#));
    assert!(body.contains("<w:titlePg/>"));
    assert!(part(src, "word/settings.xml").contains("evenAndOddHeaders"));
}

#[test]
fn footnotes_retain_the_page_inset_and_wrapped_lines() {
    let src = "#set page(width: 300pt,height: 600pt,margin: 50pt)\n#set footnote.entry(indent:0pt)\nBody#footnote[A long footnote with enough words to require several lines and preserve the beginning of each following line.]";
    let notes = part(src, "word/footnotes.xml");
    assert!(notes.contains(r#"w:left="1000""#));
    assert!(notes.contains("<w:br/>"));
}

#[test]
fn empty_footnote_does_not_leave_a_dangling_reference() {
    let src = "Before#footnote[] after";
    let body = document(src);
    if body.contains("<w:footnoteReference ") {
        assert!(part(src, "word/footnotes.xml").contains(r#"<w:footnote w:id="1">"#));
    }
}

#[test]
fn internal_link_can_point_to_a_later_page() {
    let body = document("#link(<target>)[Jump]\n#pagebreak()\n= Destination <target>");
    assert!(body.contains(r#"<w:hyperlink w:anchor="Target1""#));
    assert!(body.contains(r#"w:name="Target1""#));
}

#[test]
fn dynamic_fields_and_unchanged_headers_inherit_across_sections() {
    let src = r#"#set page(header:[Report],footer:[#context counter(page).display("1")])
First
#pagebreak()
Second"#;
    let body = document(src);
    assert_eq!(body.matches("<w:headerReference ").count(), 1);
    assert_eq!(body.matches("<w:footerReference ").count(), 1);
}

#[test]
fn links_inside_a_table_keep_their_relationships() {
    let src = r#"#table(columns:(110pt,110pt), [#link("https://example.org")[Example]], [Other])"#;
    let body = document(src);
    assert!(body.contains("<w:tbl>") && body.contains("<w:hyperlink "));
    assert!(part(src, "word/_rels/document.xml.rels").contains("https://example.org"));
}

#[test]
fn header_image_has_a_part_local_relationship() {
    let original =
        typst_more::convert(Cursor::new(include_bytes!("fixtures/advanced.docx")), false).unwrap();
    let doc = export(
        r#"#set page(header:[#image("assets/image-1.png",width:30pt)])
Body"#,
        &original.assets,
    )
    .unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(doc.bytes)).unwrap();
    let mut rels = String::new();
    zip.by_name("word/_rels/header1.xml.rels")
        .unwrap()
        .read_to_string(&mut rels)
        .unwrap();
    assert!(rels.contains("media/image1.png"));
    let mut header = String::new();
    zip.by_name("word/header1.xml")
        .unwrap()
        .read_to_string(&mut header)
        .unwrap();
    assert!(header.contains("v:imagedata"));
}

#[test]
fn grid_in_footer_is_not_inserted_in_body() {
    let src = r#"#set page(footer:[#table(columns:(100pt,100pt),[Left],[Right])])
Body"#;
    assert!(!document(src).contains("Left"));
    let footer = part(src, "word/footer1.xml");
    assert!(footer.contains("<w:tbl>") && footer.contains("Left"));
}

#[test]
fn continued_note_does_not_consume_running_headers_or_body() {
    let src = include_str!("fixtures/continued-note.typ");
    let body = document(src);
    assert_eq!(body.matches("<w:footnoteReference ").count(), 3);
    let notes = part(src, "word/footnotes.xml");
    for text in ["NoteBegin", "NoteEnd", "This is a long note", "Final note."] {
        assert!(!body.contains(text), "{text} leaked into body");
    }
    for text in ["BodyContinuation", "FinalBody", "Header", "Footer"] {
        assert!(!notes.contains(text), "{text} leaked into notes");
    }
    assert!(body.contains("BodyContinuation") && body.contains("FinalBody"));
    let flat = paragraphs(&notes)
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert_eq!(
        flat.matches("This is a long note with several short words.")
            .count(),
        28
    );
    assert!(notes.contains("<w:hyperlink "));
    assert!(part(src, "word/_rels/footnotes.xml.rels").contains("https://example.org/"));
}

#[test]
fn note_entry_may_start_before_its_own_reference() {
    let src = include_str!("fixtures/early-note.typ");
    let body = document(src);
    assert_eq!(body.matches("<w:footnoteReference ").count(), 2);
    assert!(body.contains("Before") && body.contains("Body"));
    let notes = part(src, "word/footnotes.xml");
    assert!(notes.contains("Note body") && notes.contains("Another."));
    assert!(!notes.contains("This line") && !notes.contains("Before"));
    assert!(!body.contains("Note body") && !body.contains("Another."));
}

#[test]
fn word_can_paginate_a_note_without_an_extra_section_break() {
    let body = document(include_str!("fixtures/continued-note.typ"));
    assert_eq!(body.matches("<w:sectPr>").count(), 2);
    assert!(body.contains("<w:pageBreakBefore/>"));
    assert_eq!(body.matches("<w:headerReference ").count(), 1);
    assert_eq!(body.matches("<w:footerReference ").count(), 1);
}

#[test]
fn delayed_entry_does_not_force_an_extra_page_after_the_note() {
    let body = document(include_str!("fixtures/early-note.typ"));
    assert_eq!(body.matches("<w:sectPr>").count(), 1);
}

const MATH: &str = include_str!("fixtures/math.typ");

#[test]
fn editable_equations_replace_glyphs_and_fraction_bars() {
    let xml = document(MATH);
    let doc = roxmltree::Document::parse(&xml).unwrap();
    let count = |tag: &str| {
        doc.descendants()
            .filter(|n| {
                n.has_tag_name((
                    "http://schemas.openxmlformats.org/officeDocument/2006/math",
                    tag,
                ))
            })
            .count()
    };
    assert_eq!(count("oMath"), 5);
    assert_eq!(count("oMathPara"), 2);
    assert_eq!(count("f"), 2);
    assert_eq!(count("sSubSup"), 1);
    assert_eq!(count("sSub"), 1);
    assert_eq!(count("sSup"), 2);
    assert_eq!(count("rad"), 2);
    assert!(!xml.contains("<v:line") && !xml.contains("𝑥"));
    assert!(xml.contains("ends here.") && xml.contains("α"));
    let deg = doc
        .descendants()
        .find(|n| n.has_tag_name("deg") && n.has_children())
        .unwrap();
    assert!(deg.descendants().any(|n| n.text() == Some("3")));
}

#[test]
fn nested_math_roundtrips_through_the_existing_word_reader() {
    let original =
        typst_more::convert(Cursor::new(include_bytes!("fixtures/advanced.docx")), false).unwrap();
    let out = export(&original.source, &original.assets).unwrap();
    let back = typst_more::convert(Cursor::new(out.bytes), false).unwrap();
    assert!(back.source.contains("frac(attach(x, tr: 2), 3)"));
}

#[test]
fn unsupported_math_keeps_visible_content_and_warns() {
    let out = export("$mat(augment: #1, 1,2;3,4)$", &BTreeMap::new()).unwrap();
    assert!(out.warnings.iter().any(|s| s.contains("公式")));
    let xml = document("$mat(augment: #1, 1,2;3,4)$");
    assert!(!xml.contains("<m:oMath"));
    for n in ["1", "2", "3", "4"] {
        assert!(paragraphs(&xml).join("").contains(n));
    }
}

#[test]
fn tables_inside_cells_preserve_text_order_and_relative_indent() {
    let s = document(
        r#"#table(columns:(220pt,90pt),inset: 4pt,
        [Before

        #table(columns:(60pt,70pt), [Inner], [Other])

        After], [Side])"#,
    );
    let d = roxmltree::Document::parse(&s).unwrap();
    let inner = d
        .descendants()
        .find(|n| n.has_tag_name("tbl") && n.parent_element().is_some_and(|v| v.has_tag_name("tc")))
        .unwrap();
    let cell = inner.parent_element().unwrap();
    let body: Vec<_> = cell
        .children()
        .filter(|n| n.is_element())
        .map(|n| n.tag_name().name())
        .collect();
    assert_eq!(body, ["tcPr", "p", "tbl", "p"]);
    assert!(
        s.find("Before").unwrap() < s.find("Inner").unwrap()
            && s.find("Other").unwrap() < s.find("After").unwrap()
    );
    assert_eq!(s.matches("Inner").count(), 1);
    assert!(s.contains(r#"<w:tblInd w:w="80""#));
}

#[test]
fn repeated_header_table_stays_one_native_table_across_pages() {
    let s = document(include_str!("fixtures/table-header.typ"));
    assert_eq!(s.matches("<w:tbl>").count(), 1);
    assert_eq!(s.matches("<w:tblHeader/>").count(), 1);
    assert_eq!(s.matches("<w:tr>").count(), 41);
    assert_eq!(s.matches("Name").count(), 1);
    assert_eq!(s.matches("Item").count(), 40);
    assert!(s.contains("Tail"));
}

#[test]
fn non_repeating_table_header_has_no_word_repeat_flag() {
    let s = document("#table(columns: (80pt,), table.header(repeat: false, [Head]), [Body])");
    assert!(s.contains("<w:tbl>") && !s.contains("<w:tblHeader"));
}

#[test]
fn continuation_text_stays_in_its_original_column() {
    let s = document(
        r#"#set page(width: 260pt, height: 132pt, margin: 12pt)
#table(columns:(100pt,100pt), inset:0pt,
    [#for n in range(20) [Left#n #linebreak()]],
    [#for n in range(20) [Right#n #linebreak()]],
    [LastA], [LastB])
"#,
    );
    let doc = roxmltree::Document::parse(&s).unwrap();
    let cells: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("tc"))
        .map(|c| {
            c.descendants()
                .filter(|n| n.has_tag_name("t"))
                .filter_map(|n| n.text())
                .collect::<String>()
        })
        .collect();
    assert_eq!(cells.len(), 4);
    assert_eq!(cells[0].matches("Left").count(), 20);
    assert_eq!(cells[1].matches("Right").count(), 20);
    assert!(!cells[1].contains("Left"));
}

#[test]
fn text_after_a_spanning_table_has_a_readable_line_height() {
    let s = document(include_str!("fixtures/table-header.typ"));
    let doc = roxmltree::Document::parse(&s).unwrap();
    let p = doc
        .descendants()
        .find(|n| n.text() == Some("Tail"))
        .unwrap()
        .ancestors()
        .find(|n| n.has_tag_name("p"))
        .unwrap();
    let spacing = p.descendants().find(|n| n.has_tag_name("spacing")).unwrap();
    assert!(
        spacing
            .attributes()
            .any(|a| a.name() == "line" && a.value().parse::<i32>().unwrap() > 150)
    );
}

#[test]
fn empty_first_fragment_does_not_move_continuation_into_last_cell() {
    let s = document(
        r#"#set page(width: 240pt,height: 110pt,margin:10pt)
#table(columns:(110pt,100pt),inset:0pt,
  [#box(width: 0pt, height: 84pt)[]#parbreak()Deferred], [])
"#,
    );
    let doc = roxmltree::Document::parse(&s).unwrap();
    let first = doc.descendants().find(|n| n.has_tag_name("tc")).unwrap();
    assert!(first.descendants().any(|n| n.text() == Some("Deferred")));
}

#[test]
fn native_list_markers_in_cells_are_not_stored_in_body_text() {
    let src = r#"#table(columns:(200pt,),[
Before

#enum(start: 3, [First], [Second])

#list(marker: [•], [Bullet])

#list(marker: [A.], [Alpha])

After
])"#;
    let xml = document(src);
    let d = roxmltree::Document::parse(&xml).unwrap();
    let cell = d.descendants().find(|n| n.has_tag_name("tc")).unwrap();
    assert_eq!(
        cell.descendants()
            .filter(|n| n.has_tag_name("numPr"))
            .count(),
        4
    );
    let text = cell
        .descendants()
        .filter(|n| n.has_tag_name("t"))
        .filter_map(|v| v.text())
        .collect::<String>();
    assert_eq!(text, "BeforeFirstSecondBulletAlphaAfter");
    let nums = part(src, "word/numbering.xml");
    for kind in ["decimal", "bullet", "upperLetter"] {
        assert!(nums.contains(kind), "{kind}");
    }
    assert!(nums.contains(r#"<w:start w:val="3"/>"#));
}

#[test]
fn docx_curves_use_one_drawing_per_diagram_with_fallback() {
    let doc = export(include_str!("fixtures/vector.typ"), &Default::default()).unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(doc.bytes)).unwrap();
    let mut read = |path: &str| {
        let mut data = vec![];
        zip.by_name(path).unwrap().read_to_end(&mut data).unwrap();
        data
    };
    let xml = String::from_utf8(read("word/document.xml")).unwrap();
    let tree = roxmltree::Document::parse(&xml).unwrap();
    assert!(xml.contains("Before") && xml.contains("After"));
    assert_eq!(
        tree.descendants()
            .filter(|n| n.tag_name().name() == "drawing")
            .count(),
        2,
        "{:?}",
        doc.warnings
    );
    let rels = String::from_utf8(read("word/_rels/document.xml.rels")).unwrap();
    let rels = roxmltree::Document::parse(&rels).unwrap();
    let types = String::from_utf8(read("[Content_Types].xml")).unwrap();
    assert!(types.contains("image/svg+xml"));
    for tag in ["blip", "svgBlip"] {
        let mut count = 0;
        for node in tree.descendants().filter(|n| n.tag_name().name() == tag) {
            let id = node
                .attributes()
                .find(|a| a.name() == "embed")
                .unwrap()
                .value();
            let path = rels
                .descendants()
                .find(|n| n.attribute("Id") == Some(id))
                .unwrap()
                .attribute("Target")
                .unwrap();
            let bytes = read(&format!("word/{path}"));
            if tag == "blip" {
                assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
                assert!(bytes.len() > 100);
            } else {
                let svg = String::from_utf8(bytes).unwrap();
                let drawing = roxmltree::Document::parse(&svg).unwrap();
                assert!(svg.contains("<path"));
                if count == 0 {
                    assert!(svg.contains("stroke-dasharray"), "{svg}");
                } else {
                    let gradient = drawing
                        .descendants()
                        .find(|n| {
                            n.tag_name().name() == "linearGradient"
                                && n.has_attribute("gradientTransform")
                        })
                        .unwrap();
                    assert_eq!(gradient.attribute("gradientUnits"), Some("userSpaceOnUse"));
                    assert!(
                        svg.contains("linearGradient")
                            && svg.contains("clipPath")
                            && svg.contains("transform"),
                        "{svg}"
                    );
                }
            }
            count += 1;
        }
        assert_eq!(count, 2);
    }
}
