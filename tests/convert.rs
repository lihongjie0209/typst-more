use std::io::{Cursor, Write};
use typst_more::convert;
use zip::{ZipWriter, write::SimpleFileOptions};

fn docx(body: &str, extra: &[(&str, &str)]) -> Cursor<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let xml = format!(
        r#"<w:document xmlns:w="urn:w" xmlns:r="urn:r"><w:body>{body}</w:body></w:document>"#
    );
    for (name, data) in
        std::iter::once(("word/document.xml", xml.as_str())).chain(extra.iter().copied())
    {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(data.as_bytes()).unwrap();
    }
    zip.finish().unwrap()
}

#[test]
fn converts_demo_and_exports_pdf() {
    let result = convert(Cursor::new(include_bytes!("fixtures/demo.docx")), true).unwrap();
    for item in [
        "#heading(level: 1)",
        "中文转换示例",
        r#"weight: "bold", size: 14pt"#,
        "#list([苹果])",
        "#enum(start: 2, [梨])",
        "columns: (216pt, 216pt,)",
        "width: 216.000pt",
        "#pagebreak()",
        "第二页",
    ] {
        assert!(result.source.contains(item), "missing {item}");
    }
    assert!(result.assets["assets/image-1.png"].starts_with(b"\x89PNG"));
    assert!(result.pdf.unwrap().starts_with(b"%PDF-"));
}

#[test]
fn treats_typst_and_escaped_quotes_as_literal_text() {
    let doc = docx(
        r##"<w:p><w:r><w:t>"]#panic("oops") // \ #read("secret")</w:t></w:r></w:p>"##,
        &[],
    );
    let result = convert(doc, false).unwrap();
    assert!(
        result
            .source
            .contains(r##"#text("\"]#panic(\"oops\") // \\ #read(\"secret\")")"##)
    );
    assert!(result.pdf.is_none());
}

#[test]
fn preserves_hyperlinks_and_merged_cells() {
    let doc = docx(
        r#"<w:tbl><w:tr><w:tc><w:tcPr><w:gridSpan w:val="2"/></w:tcPr><w:p><w:hyperlink r:id="a"><w:r><w:t>example</w:t></w:r></w:hyperlink></w:p></w:tc></w:tr></w:tbl>"#,
        &[(
            "word/_rels/document.xml.rels",
            r#"<Relationships><Relationship Id="a" Target="https://example.org"/></Relationships>"#,
        )],
    );
    let result = convert(doc, false).unwrap();
    assert!(
        result
            .source
            .contains(r##"table.cell(colspan: 2)[#link("https://example.org")[example]]"##)
    );
}

#[test]
fn warns_for_unsupported_images_and_notes() {
    let doc = docx(
        "<w:p><w:r><w:drawing/><w:footnoteReference/></w:r></w:p>",
        &[],
    );
    let result = convert(doc, false).unwrap();
    assert!(result.source.contains("【图片】"));
    assert!(result.warnings.iter().any(|w| w.contains("脚注")));
}

#[test]
fn rejects_invalid_input() {
    assert!(convert(Cursor::new(b"invalid"), false).is_err());
    assert!(convert(docx("<w:p>", &[]), false).is_err());
}

#[test]
fn renders_sections_merged_cells_notes_math_and_numbering() {
    let result = convert(Cursor::new(include_bytes!("fixtures/advanced.docx")), true).unwrap();
    for item in [
        "width: 612pt, height: 792pt",
        "width: 792pt, height: 612pt",
        "above: 6pt, below: 9pt",
        "amount: 22pt",
        "leading: 1.745em",
        "table.cell(colspan: 2, rowspan: 2)",
        "跨行跨列",
        "甲",
        "乙",
        "丙",
        "丁",
        "戊",
        "#footnote[脚注正文]",
        "frac(attach(x, tr: 2), 3)",
        "#place(right",
        "子项丙",
    ] {
        assert!(result.source.contains(item), "missing {item}");
    }
    assert_eq!(result.source.matches("版式测试").count(), 2);
    assert_eq!(result.source.matches("counter(page)").count(), 2);
    assert_eq!(result.source.matches("跨行跨列").count(), 1);
    assert_eq!(result.assets.len(), 1);
    assert!(
        result.warnings.iter().all(|w| w.contains("浮动图片")),
        "{:?}",
        result.warnings
    );
    assert!(result.pdf.unwrap().starts_with(b"%PDF-"));
}

#[test]
fn honors_number_overrides_and_resets_child_labels() {
    let mut body = String::new();
    for level in [0, 1, 1, 0, 1] {
        body.push_str(&format!(r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="8"/></w:numPr></w:pPr><w:r><w:t>Item</w:t></w:r></w:p>"#));
    }
    let nums = r#"<numbering><abstractNum abstractNumId="1"><lvl ilvl="0"><numFmt val="upperRoman"/></lvl><lvl ilvl="1"><numFmt val="lowerLetter"/><lvlText val="%1.%2)"/></lvl></abstractNum><num numId="8"><abstractNumId val="1"/><lvlOverride ilvl="0"><startOverride val="3"/></lvlOverride></num></numbering>"#;
    let result = convert(docx(&body, &[("word/numbering.xml", nums)]), false).unwrap();
    assert_eq!(result.source.matches(r#"#numbering("I", 3)"#).count(), 3);
    assert_eq!(result.source.matches(r#"#numbering("a", 1)"#).count(), 2);
    assert_eq!(result.source.matches(r#"#numbering("a", 2)"#).count(), 1);
}

#[test]
fn fixed_line_spacing_hanging_indent_and_char_indent() {
    let body = r#"<w:p><w:pPr><w:spacing w:line="400" w:lineRule="exact"/><w:ind w:left="600" w:hanging="200"/></w:pPr><w:r><w:t>A</w:t></w:r></w:p><w:p><w:pPr><w:ind w:firstLineChars="200"/></w:pPr><w:r><w:t>B</w:t></w:r></w:p>"#;
    let source = convert(docx(body, &[]), false).unwrap().source;
    for item in [
        "left: 30pt",
        "hanging-indent: 10pt",
        "leading: 12.300pt",
        "amount: 2em",
    ] {
        assert!(source.contains(item));
    }
}

#[test]
fn math_keeps_special_text_inert_and_warns_on_unsupported_structure() {
    let body = r##"<w:p><w:oMath><w:rad><w:e><w:r><w:t>#panic("test")</w:t></w:r></w:e></w:rad></w:oMath><w:oMath><w:matrix><w:t>fallback</w:t></w:matrix></w:oMath></w:p>"##;
    let result = convert(docx(body, &[]), false).unwrap();
    assert!(result.source.contains("sqrt("));
    assert!(result.source.contains("fallback"));
    assert!(result.warnings.iter().any(|w| w.contains("公式")));
}

#[test]
fn header_fields_and_relationships_have_their_own_scope() {
    let body = r#"<w:p><w:hyperlink r:id="a"><w:r><w:t>Body</w:t></w:r></w:hyperlink></w:p><w:sectPr><w:headerReference r:id="h"/></w:sectPr>"#;
    let header = r#"<hdr><p><hyperlink id="a"><r><t>Header</t></r></hyperlink><r><instrText> PAGE </instrText></r><r><t>stale</t></r><r><fldChar fldCharType="end"/></r><fldSimple instr="NUMPAGES"/></p></hdr>"#;
    let result=convert(docx(body,&[
        ("word/header1.xml",header),
        ("word/_rels/header1.xml.rels",r#"<rels><rel Id="a" Target="https://header.example"/></rels>"#),
        ("word/_rels/document.xml.rels",r#"<rels><rel Id="a" Target="https://body.example"/><rel Id="h" Target="header1.xml"/></rels>"#),
    ]),false).unwrap();
    assert!(result.source.contains("header.example"));
    assert!(result.source.contains("body.example"));
    assert!(!result.source.contains("stale"));
    assert_eq!(result.source.matches("counter(page)").count(), 2);
}

#[test]
fn subscript_and_superscript_share_the_same_base() {
    let doc = docx(
        "<w:p><w:oMath><w:sSubSup><w:e><w:r><w:t>x</w:t></w:r></w:e><w:sub><w:r><w:t>i</w:t></w:r></w:sub><w:sup><w:r><w:t>2</w:t></w:r></w:sup></w:sSubSup></w:oMath></w:p>",
        &[],
    );
    let result = convert(doc, false).unwrap();
    assert!(result.source.contains("attach(x, br: i, tr: 2)"));
}

#[test]
fn word_discretionary_hyphens_survive_a_round_trip() {
    let body = "<w:p><w:r><w:t>co</w:t><w:softHyphen/><w:t>operate</w:t><w:noBreakHyphen/><w:t>now&#x200B;</w:t></w:r></w:p>";
    let src = convert(docx(body, &[]), false).unwrap();
    assert!(src.source.contains("co\u{ad}operate\u{2011}now\u{200b}"));
    let exported = typst_more::docx::export(&src.source, &src.assets).unwrap();
    let again = convert(Cursor::new(exported.bytes), false).unwrap();
    for c in ['\u{ad}', '\u{2011}', '\u{200b}'] {
        assert_eq!(again.source.matches(c).count(), 1, "{c:?}");
    }
}

#[test]
fn row_omissions_survive_without_dropping_real_blank_cells() {
    let body = r#"<w:tbl><w:tblGrid><w:gridCol w:w="800"/><w:gridCol w:w="800"/><w:gridCol w:w="800"/></w:tblGrid>
    <w:tr><w:trPr><w:gridBefore w:val="1"/><w:gridAfter w:val="1"/></w:trPr><w:tc><w:p><w:r><w:t>X</w:t></w:r></w:p></w:tc></w:tr>
    <w:tr><w:tc><w:p/></w:tc><w:tc><w:p/></w:tc><w:tc><w:p/></w:tc></w:tr></w:tbl>"#;
    let src = convert(docx(body, &[]), false).unwrap();
    let out = typst_more::docx::export(&src.source, &src.assets).unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(out.bytes)).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("word/document.xml").unwrap(), &mut xml)
        .unwrap();
    assert_eq!(xml.matches("<w:tc>").count(), 4);
    assert!(
        xml.contains(r#"<w:gridBefore w:val="1"/>"#) && xml.contains(r#"<w:gridAfter w:val="1"/>"#)
    );
}
