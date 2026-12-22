//! Minimal OOXML reproductions from the public corpus. No PDF, disk or Office.
use super::*;
use std::io::{Cursor, Write};
use zip::{ZipWriter, write::SimpleFileOptions};

fn source(body: &str, parts: &[(&str, &str)]) -> String {
    render_source(body, parts, crate::Layout::Portable)
}
fn render_source(body: &str, parts: &[(&str, &str)], layout: crate::Layout) -> String {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let xml = format!("<document><body>{body}</body></document>");
    for (path, content) in
        std::iter::once(("document.xml", xml.as_str())).chain(parts.iter().copied())
    {
        zip.start_file(
            if path.starts_with("docProps/") {
                path.to_string()
            } else {
                format!("word/{path}")
            },
            SimpleFileOptions::default(),
        )
        .unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }
    let archive = zip::ZipArchive::new(zip.finish().unwrap()).unwrap();
    render(
        &mut Package {
            archive,
            remaining: 1 << 20,
        },
        layout,
    )
    .unwrap()
    .source
}

#[test]
fn mammoth_text_box_selects_one_representation_and_retains_position() {
    let xml = r#"<p><r><AlternateContent><Choice><drawing><anchor><positionH><align>center</align></positionH><extent cx="1270000"/><wrapNone/><txbxContent><p><r><t>Datum plane</t></r></p></txbxContent></anchor></drawing></Choice><Fallback><pict><txbxContent><p><r><t>Duplicate</t></r></p></txbxContent></pict></Fallback></AlternateContent></r></p>"#;
    let s = source(xml, &[]);
    assert_eq!(s.matches("Datum plane").count(), 1);
    assert!(!s.contains("Duplicate"));
    assert!(s.contains("#place(center") && s.contains("width: 100"));
}

#[test]
fn mammoth_endnotes_follow_body_in_reference_order() {
    let s = source(
        r#"<p><r><endnoteReference id="8"/><endnoteReference id="3"/><t>End</t></r></p><sectPr><endnotePr><numFmt val="lowerRoman"/></endnotePr></sectPr>"#,
        &[(
            "endnotes.xml",
            r#"<endnotes><endnote id="3"><p><r><t>Second</t></r></p></endnote><endnote id="8"><p><r><t>First</t></r></p></endnote></endnotes>"#,
        )],
    );
    assert!(!s.contains("#footnote"));
    assert!(s.find("End").unwrap() < s.find("#pagebreak").unwrap());
    assert!(s.find("First").unwrap() < s.find("Second").unwrap());
    assert!(s.contains("numbering(\"i\", 2)"));
}

#[test]
fn mammoth_missing_paper_size_uses_letter() {
    assert!(source("<p/><sectPr><pgMar top=\"500\"/></sectPr>", &[]).contains("us-letter"));
}

#[test]
fn python_docx_continuous_sections_only_break_when_geometry_changes() {
    let s = source(
        r#"<p><pPr><sectPr><pgSz w="12240"/></sectPr></pPr><r><t>One</t></r></p><p><pPr><sectPr><type val="continuous"/><pgSz w="12240"/></sectPr></pPr><r><t>Two</t></r></p><p><r><t>Three</t></r></p><sectPr><type val="continuous"/><pgSz w="15840"/></sectPr>"#,
        &[],
    );
    assert_eq!(s.matches("#set page(").count(), 2);
    assert!(s.contains("Two") && s.contains("Three"));
}

#[test]
fn python_docx_headers_use_first_and_even_variants_only_when_enabled() {
    let parts = [
        (
            "_rels/document.xml.rels",
            r#"<rels><rel Id="a" Target="header1.xml"/><rel Id="b" Target="header2.xml"/><rel Id="c" Target="header3.xml"/></rels>"#,
        ),
        ("header1.xml", "<hdr><p><r><t>Odd</t></r></p></hdr>"),
        ("header2.xml", "<hdr><p><r><t>Even</t></r></p></hdr>"),
        ("header3.xml", "<hdr><p><r><t>Cover</t></r></p></hdr>"),
        ("settings.xml", "<settings><evenAndOddHeaders/></settings>"),
    ];
    let body = r#"<p/><sectPr><titlePg/><headerReference type="default" id="a"/><headerReference type="even" id="b"/><headerReference type="first" id="c"/></sectPr>"#;
    let s = source(body, &parts);
    assert!(s.contains("Cover") && s.contains("Odd") && s.contains("Even"));
    let s = source(&body.replace("<titlePg/>", ""), &parts[..4]);
    assert!(!s.contains("Cover") && !s.contains("Even"));
}

#[test]
fn python_docx_page_break_before_can_be_inherited_then_disabled() {
    let s = source(
        r#"<p><pPr><pStyle val="base"/></pPr><r><t>One</t></r></p><p><pPr><pStyle val="base"/><pageBreakBefore val="0"/></pPr><r><t>Two</t></r></p>"#,
        &[(
            "styles.xml",
            r#"<styles><style styleId="base"><pPr><pageBreakBefore/></pPr></style></styles>"#,
        )],
    );
    assert_eq!(s.matches("#pagebreak").count(), 1);
    assert!(s.find("#pagebreak").unwrap() < s.find("One").unwrap());
}

#[test]
fn python_docx_highlight_and_baseline_are_preserved() {
    let s = source(
        r#"<p><r><rPr><highlight val="yellow"/><vertAlign val="superscript"/></rPr><t>top</t></r><r><rPr><vertAlign val="subscript"/></rPr><t>bottom</t></r></p>"#,
        &[],
    );
    for token in ["#highlight(", "#super[", "#sub["] {
        assert!(s.contains(token), "{token}");
    }
}

#[test]
fn python_docx_latin_default_uses_minor_theme_and_language() {
    let s = source(
        "<p><r><t>English text</t></r></p>",
        &[
            (
                "styles.xml",
                r#"<styles><docDefaults><rPrDefault><rPr><rFonts asciiTheme="minorHAnsi"/><lang val="en-US"/></rPr></rPrDefault></docDefaults></styles>"#,
            ),
            (
                "theme/theme1.xml",
                r#"<theme><fontScheme><minorFont><latin typeface="Cambria"/></minorFont></fontScheme></theme>"#,
            ),
        ],
    );
    assert!(s.contains("lang: \"en\""));
    assert!(s.contains("Cambria") || s.contains("DejaVu Serif"));
}

#[test]
fn python_docx_plain_latin_paragraphs_have_single_spacing() {
    let body = "<p><r><t>One</t></r></p><p><r><t>Two</t></r></p>";
    assert!(source(body, &[]).contains("#set par(spacing: 0.44em"));
    assert!(!source("<p><r><t>中文</t></r></p>", &[]).contains("#set par(spacing: 0.44em"));
}

#[test]
fn mammoth_latin_table_auto_line_height_uses_latin_metrics() {
    let body = r#"<tbl><tr><tc><p><pPr><spacing line="240" lineRule="auto"/></pPr><r><t>Top left</t></r></p></tc></tr></tbl>"#;
    let s = source(body, &[]);
    assert!(s.contains("leading: 0.440em"));
}

#[test]
fn mammoth_centered_text_box_does_not_center_its_paragraphs() {
    let body = r#"<p><r><drawing><anchor><positionH><align>center</align></positionH><wrapNone/><txbxContent><p><r><t>Left</t></r></p></txbxContent></anchor></drawing></r></p>"#;
    assert!(source(body, &[]).contains("#align(left)[Left]"));
}

#[test]
fn python_docx_tab_stops_have_alignment_and_leader() {
    let body = r#"<p><pPr><tabs><tab val="center" pos="1440"/><tab val="right" leader="dot" pos="2880"/></tabs></pPr><r><t>A</t><tab/><t>B</t><tab/><t>C</t></r></p>"#;
    let s = source(body, &[]);
    assert!(s.contains("72pt") && s.contains("144pt") && s.contains("repeat[.]"));
    assert!(!s.contains("#h(2em)"));
}

#[test]
fn python_docx_binding_gutter_is_added_to_the_inner_margin() {
    let s = source(
        r#"<p/><sectPr><pgMar left="1440" right="1800" gutter="360"/></sectPr>"#,
        &[],
    );
    assert!(s.contains("left: 90pt"));
}

#[test]
fn python_docx_table_retains_grid_omissions_and_exact_row_height() {
    let s = source(
        r#"<tbl><tr><trPr><gridBefore val="1"/><gridAfter val="1"/><trHeight val="4320" hRule="exact"/></trPr><tc><p><r><t>X</t></r></p></tc></tr></tbl>"#,
        &[],
    );
    assert!(s.contains("columns: 3"));
    assert!(s.contains("rows: (216pt,)"));
    assert!(s.find("gridBefore").unwrap() < s.find("[X]").unwrap());
    assert!(s.find("gridAfter").unwrap() > s.find("[X]").unwrap());
}

#[test]
fn python_docx_page_break_before_preserves_space_on_new_page() {
    let s = source(
        r#"<p><r><t>A</t></r></p><p><pPr><pageBreakBefore/><spacing before="480"/></pPr><r><t>B</t></r></p>"#,
        &[],
    );
    assert!(s.contains("top: 24.000pt"));
}

#[test]
fn python_docx_latin_table_cells_without_line_settings_reserve_a_line_box() {
    let s = source(
        "<tbl><tr><tc><p><r><t>Cell</t></r></p></tc></tr></tbl>",
        &[],
    );
    assert!(s.contains("y: 0.20em"));
}

#[test]
fn python_docx_inline_smartart_and_chart_keep_text_and_sparse_data() {
    let s = source(
        r#"<p><r><drawing><inline><relIds dm="d"/></inline></drawing></r></p><p><r><drawing><inline><chart id="c"/></inline></drawing></r></p>"#,
        &[
            (
                "_rels/document.xml.rels",
                r#"<rels><rel Id="d" Target="diagrams/data1.xml"/><rel Id="c" Target="charts/chart1.xml"/></rels>"#,
            ),
            (
                "diagrams/data1.xml",
                "<data><t>Start</t><t/><t>Finish</t></data>",
            ),
            (
                "charts/chart1.xml",
                r#"<chart><barChart><ser><tx><v>Series</v></tx><cat><pt idx="0"><v>First</v></pt><pt idx="1"><v>Second</v></pt></cat><val><pt idx="1"><v>4.3</v></pt></val></ser></barChart></chart>"#,
            ),
        ],
    );
    for item in [
        "Start",
        "Finish",
        "#table(",
        "Series",
        "[First], []",
        "[Second]",
        "4.3",
    ] {
        assert!(s.contains(item), "missing {item}");
    }
    assert!(!s.contains("【图片】"));
}

#[test]
fn python_docx_header_and_footer_distances_are_measured_from_page_edges() {
    let s = source(
        r#"<p/><sectPr><headerReference id="a"/><footerReference id="b"/><pgMar top="1440" bottom="1440" header="720" footer="480"/></sectPr>"#,
        &[
            (
                "_rels/document.xml.rels",
                r#"<rels><rel Id="a" Target="header1.xml"/><rel Id="b" Target="footer1.xml"/></rels>"#,
            ),
            ("header1.xml", "<hdr><p><r><t>Example</t></r></p></hdr>"),
            ("footer1.xml", "<ftr><p><r><t>Example</t></r></p></ftr>"),
        ],
    );
    assert!(s.contains("#pad(top: 36pt)"));
    assert!(s.contains("#pad(bottom: 24pt)"));
}

#[test]
fn python_docx_row_spacing_does_not_add_a_default_horizontal_inset() {
    let s = source(
        "<tbl><tr><tc><p><r><t>Cell</t></r></p></tc></tr></tbl>",
        &[],
    );
    assert!(s.contains("x: 0pt"));
}

#[test]
fn compose_property_without_cached_result_stays_empty_as_in_word() {
    let body = r#"<p><r><fldChar fldCharType="begin"/></r><r><instrText> DOCPRO</instrText></r><r><instrText>PERTY "User.Name" </instrText></r><r><fldChar fldCharType="end"/></r></p>"#;
    let parts = [(
        "docProps/custom.xml",
        r#"<Properties><property name="User.Name"><lpwstr>Test User</lpwstr></property></Properties>"#,
    )];
    assert!(!source(body, &parts).contains("Test User"));
    let cached=body.replace(r#"<fldChar fldCharType="end"/>"#,r#"<fldChar fldCharType="separate"/></r><r><t>Cached</t></r><r><fldChar fldCharType="end"/>"#);
    let s = source(&cached, &parts);
    assert!(s.contains("Cached") && !s.contains("Test User"));
}

#[test]
fn compose_list_style_indirection_resolves_level_format() {
    let body =
        r#"<p><pPr><numPr><numId val="4"/><ilvl val="1"/></numPr></pPr><r><t>Child</t></r></p>"#;
    let styles = r#"<styles><style styleId="MyList"><pPr><numPr><numId val="2"/></numPr></pPr></style></styles>"#;
    let nums = r#"<numbering><abstractNum abstractNumId="3"><numStyleLink val="MyList"/></abstractNum><abstractNum abstractNumId="1"><lvl ilvl="1"><numFmt val="lowerLetter"/><lvlText val="%2)"/></lvl></abstractNum><num numId="4"><abstractNumId val="3"/></num><num numId="2"><abstractNumId val="1"/></num></numbering>"#;
    let s = source(body, &[("styles.xml", styles), ("numbering.xml", nums)]);
    assert!(s.contains(r#"#numbering("a", 1)"#));
}

#[test]
fn compose_restart_applies_to_later_implicit_items_of_same_style() {
    let body = r#"<p><pPr><pStyle val="N"/></pPr><r><t>First</t></r></p><p><pPr><pStyle val="N"/><numPr><numId val="9"/></numPr></pPr><r><t>Restart</t></r></p><p><r><t>Unrelated</t></r></p><p><pPr><pStyle val="N"/></pPr><r><t>Next</t></r></p>"#;
    let nums = r#"<numbering><abstractNum abstractNumId="4"><lvl ilvl="0"><numFmt val="decimal"/><pPr><ind left="360" hanging="360"/></pPr></lvl></abstractNum><num numId="5"><abstractNumId val="4"/></num><num numId="9"><abstractNumId val="4"/><lvlOverride ilvl="0"><startOverride val="5"/></lvlOverride></num></numbering>"#;
    let s = source(
        body,
        &[
            ("numbering.xml", nums),
            (
                "styles.xml",
                r#"<styles><style styleId="N"><pPr><numPr><numId val="5"/></numPr></pPr></style></styles>"#,
            ),
        ],
    );
    assert!(s.contains("start: 6"));
}

#[test]
fn compose_list_indent_is_not_stacked_with_paragraph_indent() {
    let body = r#"<p><pPr><pStyle val="List"/><numPr><numId val="7"/></numPr></pPr><r><t>Item</t></r></p>"#;
    let nums = r#"<numbering><abstractNum abstractNumId="1"><lvl ilvl="0"><numFmt val="decimal"/><pPr><ind left="720" hanging="360"/></pPr></lvl></abstractNum><num numId="7"><abstractNumId val="1"/></num></numbering>"#;
    let s = source(
        body,
        &[
            ("numbering.xml", nums),
            (
                "styles.xml",
                r#"<styles><style styleId="List"><pPr><ind left="720"/></pPr></style></styles>"#,
            ),
        ],
    );
    assert!(s.contains("left: 18pt"));
    assert!(!s.contains("left: 36pt"));
}

#[test]
fn compose_style_hanging_indent_takes_precedence_over_list_default() {
    let body = r#"<p><pPr><pStyle val="Bullet"/></pPr><r><t>Item</t></r></p>"#;
    let styles = r#"<styles><style styleId="Bullet"><pPr><numPr><numId val="10"/></numPr><ind left="697" hanging="357"/></pPr></style></styles>"#;
    let nums = r#"<numbering><abstractNum abstractNumId="9"><lvl ilvl="0"><numFmt val="bullet"/><pPr><ind left="360" hanging="360"/></pPr></lvl></abstractNum><num numId="10"><abstractNumId val="9"/></num></numbering>"#;
    let s = source(body, &[("styles.xml", styles), ("numbering.xml", nums)]);
    assert!(s.contains("left: 17pt"));
}

#[test]
fn parity_break_targets_the_incoming_section_only() {
    for (kind, target) in [("oddPage", "odd"), ("evenPage", "even")] {
        let body = format!(
            r#"<p><pPr><sectPr><type val="oddPage"/></sectPr></pPr><r><t>A</t></r></p><p><r><t>B</t></r></p><sectPr><type val="{kind}"/></sectPr>"#
        );
        let s = render_source(&body, &[], crate::Layout::Word);
        assert_eq!(s.matches("#pagebreak(").count(), 1);
        assert!(s.contains(&format!(r#"#pagebreak(to: "{target}")"#)));
    }
}

#[test]
fn header_refresh_handles_simple_split_and_missing_properties() {
    let header = r#"<hdr><p><fldSimple instr=' DOCPROPERTY "Name Here" '><r><t>old</t></r></fldSimple>
    <r><fldChar fldCharType="begin"/></r><r><instrText> DOCPRO</instrText></r><r><instrText>PERTY Flag </instrText></r><r><fldChar fldCharType="separate"/></r><r><t>stale</t></r><r><fldChar fldCharType="end"/></r>
    <fldSimple instr="DOCPROPERTY Missing"><r><t>keep</t></r></fldSimple></p></hdr>"#;
    let body = r#"<p><r><t>Body</t></r></p><sectPr><headerReference id="h"/></sectPr>"#;
    let s = render_source(
        body,
        &[
            (
                "_rels/document.xml.rels",
                r#"<Relationships><Relationship Id="h" Target="header1.xml"/></Relationships>"#,
            ),
            ("header1.xml", header),
            (
                "docProps/custom.xml",
                r#"<Properties><property name="Name Here"><lpwstr>Fresh</lpwstr></property><property name="Flag"><bool>true</bool></property></Properties>"#,
            ),
        ],
        crate::Layout::Word,
    );
    assert!(s.contains("FreshYkeep"), "{s}");
    assert!(!s.contains("old") && !s.contains("stale"));
}

#[test]
fn word_lists_keep_their_line_box_when_contextual_spacing_is_zero() {
    let s = render_source(
        r#"<p><pPr><spacing before="0" after="0"/></pPr><r><t>Line</t></r></p>"#,
        &[],
        crate::Layout::Word,
    );
    assert!(s.contains("top-edge: 0.92em, bottom-edge: -0.3em"));
    assert!(s.contains("spacing: 0pt, leading: 0pt"));
}

#[test]
fn word_nested_bullets_use_the_level_glyph() {
    let nums = r#"<numbering><abstractNum abstractNumId="0"><lvl ilvl="0"><numFmt val="bullet"/><lvlText val="o"/></lvl><lvl ilvl="1"><numFmt val="bullet"/><lvlText val=""/><rPr><rFonts ascii="Wingdings"/></rPr></lvl></abstractNum><num numId="1"><abstractNumId val="0"/></num></numbering>"#;
    let s = render_source(
        r#"<p><pPr><numPr><numId val="1"/></numPr></pPr><r><t>A</t></r></p><p><pPr><numPr><ilvl val="1"/><numId val="1"/></numPr></pPr><r><t>B</t></r></p>"#,
        &[("numbering.xml", nums)],
        crate::Layout::Word,
    );
    assert!(
        s.contains("marker: [o]") && s.contains("marker: [▪]"),
        "{s}"
    );
}

#[test]
fn footer_frame_keeps_the_page_counter_at_the_right_margin() {
    let footer = r#"<ftr><p><pPr><framePr xAlign="right" hAnchor="margin"/></pPr><fldSimple instr=" PAGE "/></p><p><r><t>Footer</t></r></p></ftr>"#;
    let s = render_source(
        r#"<p/><sectPr><footerReference id="f"/></sectPr>"#,
        &[
            (
                "_rels/document.xml.rels",
                r#"<Relationships><Relationship Id="f" Target="footer.xml"/></Relationships>"#,
            ),
            ("footer.xml", footer),
        ],
        crate::Layout::Word,
    );
    assert!(s.contains("#place(right)[#context counter(page)"));
}

#[test]
fn empty_smartart_nodes_still_have_visible_geometry() {
    let s = source(
        r#"<p><r><drawing><inline><extent cx="1270000" cy="635000"/><relIds dm="d" lo="l"/></inline></drawing></r></p>"#,
        &[
            (
                "_rels/document.xml.rels",
                r#"<rels><rel Id="d" Target="diagrams/data1.xml"/><rel Id="l" Target="diagrams/layout1.xml"/></rels>"#,
            ),
            (
                "diagrams/data1.xml",
                r#"<dataModel><ptLst><pt type="doc"/><pt/><pt/><pt type="pres"/></ptLst></dataModel>"#,
            ),
            (
                "diagrams/layout1.xml",
                r#"<layoutDef uniqueId="urn:microsoft.com/office/officeart/2005/8/layout/default"/>"#,
            ),
        ],
    );
    assert_eq!(s.matches("#rect(").count(), 2);
    assert!(s.contains("width: 100pt, height: 50pt"));
}

#[test]
fn word_keep_next_binds_figure_to_caption() {
    let s = render_source(
        r#"<p><pPr><keepNext/></pPr><r><t>Figure</t></r></p><p><r><t>Caption</t></r></p>"#,
        &[],
        crate::Layout::Word,
    );
    assert!(s.contains("#block(sticky: true)[Figure]"));
}

#[test]
fn word_normal_size_applies_to_blank_paragraphs_and_markers() {
    let styles = r#"<styles><style type="paragraph" default="1" styleId="Normal"><rPr><sz val="20"/></rPr></style></styles>"#;
    let s = render_source("<p/>", &[("styles.xml", styles)], crate::Layout::Word);
    assert!(s.lines().next().unwrap().contains("size: 10pt"));
}

#[test]
fn word_notes_use_document_size_unless_explicitly_styled() {
    let s = render_source(
        r#"<p><r><footnoteReference id="1"/></r></p>"#,
        &[(
            "footnotes.xml",
            r#"<footnotes><footnote id="1"><p><r><t>Note</t></r></p></footnote></footnotes>"#,
        )],
        crate::Layout::Word,
    );
    assert!(s.contains("#show footnote.entry: set text(size: 11pt)"));
}

#[test]
fn word_tab_leader_reserves_a_gap_and_boxes_aligned_content() {
    let s = render_source(
        r#"<p><pPr><tabs><tab val="right" leader="dot" pos="2880"/></tabs></pPr><r><t>A</t><tab/><t>B</t></r></p>"#,
        &[],
        crate::Layout::Word,
    );
    assert!(s.contains("gap - measure([.]).width") && s.contains("box(field)"));
}

#[test]
fn word_black_face_uses_the_corresponding_family_weight() {
    let s = render_source(
        r#"<p><r><rPr><rFonts ascii="Arial Black"/></rPr><t>Test</t></r></p>"#,
        &[],
        crate::Layout::Word,
    );
    assert!(s.contains("weight: 900"));
}

#[test]
fn empty_section_marker_is_not_an_extra_line() {
    let s = render_source(
        r#"<p><r><t>Before</t></r></p><p><pPr><sectPr/></pPr></p><p><r><t>After</t></r></p><sectPr><type val="continuous"/></sectPr>"#,
        &[],
        crate::Layout::Word,
    );
    assert!(!s.contains('\u{200b}'));
}

#[test]
fn word_blank_paragraph_preserves_after_spacing() {
    let s = render_source(
        r#"<p><pPr><spacing after="160"/></pPr></p>"#,
        &[],
        crate::Layout::Word,
    );
    assert!(s.contains("below: 8pt"));
}

#[test]
fn word_symbol_arrows_retain_the_original_font_and_codepoint() {
    let nums = r#"<numbering><abstractNum abstractNumId="1"><lvl ilvl="0"><numFmt val="bullet"/><lvlText val=""/><rPr><rFonts ascii="Symbol"/></rPr></lvl></abstractNum><num numId="2"><abstractNumId val="1"/></num></numbering>"#;
    let s = render_source(
        r#"<p><pPr><numPr><numId val="2"/></numPr></pPr><r><t>Arrow</t></r></p>"#,
        &[("numbering.xml", nums)],
        crate::Layout::Word,
    );
    assert!(s.contains(r#"#text(font: "Symbol")[]"#));
}

#[test]
fn word_unstyled_ragged_tables_use_content_widths() {
    let s = render_source(
        r#"<tbl><tblGrid><gridCol w="500"/><gridCol w="500"/></tblGrid><tr><trPr><gridBefore val="1"/></trPr><tc><p><r><t>a</t></r></p></tc></tr></tbl>"#,
        &[],
        crate::Layout::Word,
    );
    assert!(s.contains("columns: (auto, auto,)"));
}

#[test]
fn word_font_aliases_and_line_grid_are_preserved() {
    let s = render_source(
        r#"<p><r><rPr><rFonts eastAsia="微软雅黑"/></rPr><t>测试</t></r></p><sectPr><docGrid type="lines" linePitch="312"/></sectPr>"#,
        &[],
        crate::Layout::Word,
    );
    assert!(s.contains("Microsoft YaHei") && s.contains("15.6pt"));
}

#[test]
fn word_empty_first_section_still_occupies_a_page() {
    let s = render_source(
        "<p><pPr><sectPr/></pPr></p><p/><sectPr/>",
        &[],
        crate::Layout::Word,
    );
    assert_eq!(s.matches('\u{200b}').count(), 2);
}

#[test]
fn line_grid_does_not_limit_wrapped_text_to_one_line() {
    let s = render_source(
        r#"<p><r><t>第一行</t><br/><t>第二行</t></r></p><sectPr><docGrid type="lines" linePitch="312"/></sectPr>"#,
        &[],
        crate::Layout::Word,
    );
    assert!(!s.contains("#block(height: 15.6pt)"));
}

#[test]
fn word_cjk_paragraph_uses_compact_line_spacing_with_office_fonts() {
    let s = render_source(
        r#"<p><pPr><spacing line="276" lineRule="auto"/></pPr><r><t>苹果</t></r></p>"#,
        &[],
        crate::Layout::Word,
    );
    assert!(s.contains("leading: 0.811em"), "{s}");
}

#[test]
fn keep_next_preserves_outer_paragraph_spacing() {
    let s = render_source(
        r#"<p><pPr><keepNext/><spacing before="120" after="0"/></pPr><r><t>标题</t></r></p>"#,
        &[],
        crate::Layout::Word,
    );
    assert_eq!(s.matches("#block(").count(), 1);
    assert!(s.contains("sticky: true") && s.contains("below: 0pt"));
}

#[test]
fn incomplete_table_grid_uses_a_full_row_of_cell_widths() {
    let xml = r#"<tbl><tblPr><tblStyle val="TableGrid"/></tblPr><tblGrid><gridCol/><gridCol w="1440"/></tblGrid><tr><tc><tcPr><tcW w="4428" type="dxa"/></tcPr><p/></tc><tc><tcPr><tcW w="4428" type="dxa"/></tcPr><p/></tc></tr></tbl>"#;
    let s = render_source(xml, &[], crate::Layout::Word);
    assert!(s.contains("columns: (221.4pt, 221.4pt,)"));
    assert!(s.contains("left: -5.4pt"));
    let explicit = xml.replace("<gridCol/>", r#"<gridCol w="2400"/>"#);
    assert!(source(&explicit, &[]).contains("columns: (120pt, 72pt,)"));
    let pct = xml.replace("dxa", "pct");
    assert!(!source(&pct, &[]).contains("221.4pt"));
}

#[test]
fn cells_and_rows_in_content_controls_keep_their_own_table_scope() {
    let s = source(
        r#"<tbl><sdt><sdtContent><tr><sdt><sdtContent><tc><p><r><t>Outer</t></r></p>
    <tbl><tr><tc><p><r><t>Inner</t></r></p></tc></tr></tbl>
    </tc></sdtContent></sdt></tr></sdtContent></sdt></tbl>"#,
        &[],
    );
    assert_eq!(s.matches("#table(").count(), 2);
    assert_eq!(s.matches("Inner").count(), 1);
    assert!(s.contains("Outer"));
}

#[test]
fn table_breaks_do_not_emit_invalid_container_pagebreaks() {
    let s = source(
        r#"<tbl><tr><tc><p><pPr><pageBreakBefore/></pPr><r><t>A</t><br type="page"/><t>B</t></r></p></tc></tr></tbl>
        <p><r><br type="page"/><t>C</t></r></p>"#,
        &[],
    );
    assert_eq!(s.matches("#pagebreak").count(), 1);
    assert!(s.contains("#linebreak()"));
    assert!(s.find('B').unwrap() < s.find("#pagebreak").unwrap());
}

#[test]
fn only_contiguous_enabled_table_headers_repeat() {
    let s = source(
        r#"<tbl>
        <tr><trPr><tblHeader/></trPr><tc><p><r><t>First</t></r></p></tc></tr>
        <tr><trPr><tblHeader val="on"/></trPr><tc><p><r><t>Second</t></r></p></tc></tr>
        <tr><trPr><tblHeader val="0"/></trPr><tc><p><r><t>Data</t></r></p></tc></tr>
        <tr><trPr><tblHeader/></trPr><tc><p><r><t>Final</t></r></p></tc></tr>
        </tbl>"#,
        &[],
    );
    assert_eq!(s.matches("table.header(").count(), 1);
    let header = s
        .split_once("table.header(")
        .unwrap()
        .1
        .split_once("),")
        .unwrap()
        .0;
    assert!(header.contains("First") && header.contains("Second") && !header.contains("Data"));
}
