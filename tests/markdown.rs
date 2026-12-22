use std::{collections::BTreeMap, io::Cursor};
use typst_more::markdown::{ImageMode, export, import};

const SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><circle cx="4" cy="4" r="3"/></svg>"#;

#[test]
fn repeated_svg_is_self_contained_or_extracted_once() {
    let files = BTreeMap::from([("assets/图.svg".into(), SVG.to_vec())]);
    let source = r#"#let pic = image("assets/图.svg", alt: "图[1]")
#pic
#pic"#;
    let inline = export(source, &files, ImageMode::Inline).unwrap();
    assert!(inline.assets.is_empty());
    let separate = export(source, &files, ImageMode::Separate).unwrap();
    assert_eq!(separate.assets.len(), 1);
    assert_eq!(separate.assets["assets/image-1.svg"], SVG);
    let url = format!(
        "data:image/svg+xml;base64,{}",
        base64::Engine::encode(&base64::engine::general_purpose::STANDARD, SVG)
    );
    assert_eq!(inline.markdown.matches(&url).count(), 2);
    assert_eq!(
        inline.markdown.replace(&url, "assets/image-1.svg"),
        separate.markdown
    );
    assert!(inline.markdown.contains(r"![图\[1\]]("));
}

#[test]
fn word_fixtures_keep_images_in_both_modes() {
    for data in [
        include_bytes!("fixtures/demo.docx").as_slice(),
        include_bytes!("fixtures/advanced.docx").as_slice(),
    ] {
        let doc = typst_more::convert(Cursor::new(data), false).unwrap();
        let md = export(&doc.source, &doc.assets, ImageMode::Inline).unwrap();
        assert!(md.assets.is_empty());
        assert!(md.markdown.contains("data:image/"), "{}", md.markdown);
        let files = export(&doc.source, &doc.assets, ImageMode::Separate).unwrap();
        assert!(!files.assets.is_empty());
        assert!(!files.markdown.contains("data:image/"));
        for (name, data) in files.assets {
            assert!(files.markdown.contains(&name));
            assert!(!data.is_empty());
            let encoded = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &data);
            assert!(md.markdown.contains(&format!(";base64,{encoded})")));
        }
    }
}

#[test]
fn links_footnotes_and_headings() {
    let md = export(
        include_str!("fixtures/native.typ"),
        &Default::default(),
        ImageMode::Inline,
    )
    .unwrap()
    .markdown;
    for fragment in [
        "# Introduction",
        "[the site](https://example.org/?a=1&b=2)",
        "[^1]",
        "[^1]: First note.",
        "[^2]: Second note.",
        "[the introduction](#intro)",
    ] {
        assert!(md.contains(fragment), "{md}");
    }
}

#[test]
fn math_preserves_scripts_fractions_and_roots() {
    let md = export(
        include_str!("fixtures/math.typ"),
        &Default::default(),
        ImageMode::Inline,
    )
    .unwrap()
    .markdown;
    for fragment in [
        r"$x_{i}^{2}+\alpha=\sqrt{y}$",
        r"\frac{x^{2}}{3}",
        r"\sqrt[3]{\frac{a+b}{c-d}}",
    ] {
        assert!(md.contains(fragment), "{md}");
    }
}

#[test]
fn import_images_roundtrip_with_both_storage_modes() {
    let files = BTreeMap::from([("图 1.svg".into(), SVG.to_vec())]);
    let url = format!(
        "data:image/svg+xml;base64,{}",
        base64::Engine::encode(&base64::engine::general_purpose::STANDARD, SVG)
    );
    let source = format!("![local](./图%201.svg)\n\n![inline]({url})");
    for mode in [ImageMode::Inline, ImageMode::Separate] {
        let typ = import(&source, &files, mode).unwrap();
        assert_eq!(typ.assets.len(), usize::from(mode == ImageMode::Separate));
        let md = export(&typ.source, &typ.assets, ImageMode::Separate).unwrap();
        assert_eq!(md.assets.len(), 1);
        assert_eq!(md.assets["assets/image-1.svg"], SVG);
        assert!(
            md.markdown.contains("![local]") && md.markdown.contains("![inline]"),
            "{}",
            md.markdown
        );
    }
}

#[test]
fn word_png_survives_markdown_and_inline_typst() {
    let original =
        typst_more::convert(Cursor::new(include_bytes!("fixtures/demo.docx")), false).unwrap();
    let md = export(&original.source, &original.assets, ImageMode::Inline).unwrap();
    let url = md
        .markdown
        .split_once("data:image/png;base64,")
        .unwrap()
        .1
        .split_once(')')
        .unwrap()
        .0;
    let doc = import(
        &format!("![png](data:image/png;base64,{url})"),
        &Default::default(),
        ImageMode::Inline,
    )
    .unwrap();
    assert!(doc.assets.is_empty());
    let result = export(&doc.source, &doc.assets, ImageMode::Inline).unwrap();
    assert!(result.markdown.contains(url));
}

#[test]
fn markdown_semantic_roundtrip() {
    let source = r#"# Hello

**Bold** *italic* ~~gone~~ [link](https://example.org) `#panic("bad")`

> quote

3. third
   - nested
4. fourth

| a | b |
| --- | ---: |
| c | d |

Text[^n] with $x^2$.

$$\frac{1}{2}$$

[^n]: note

```rust
fn main() {}
```"#;
    let doc = import(source, &Default::default(), ImageMode::Separate).unwrap();
    let md = export(&doc.source, &doc.assets, ImageMode::Separate)
        .unwrap()
        .markdown;
    for expected in [
        "# Hello",
        "**Bold**",
        "*italic*",
        "~~gone~~",
        "[link](https://example.org)",
        "> quote",
        "3. third",
        "- nested",
        "4. fourth",
        "| c | d |",
        "[^1]: note",
        "$x^{2}$",
        r"\frac{1}{2}",
        "fn main() {}",
    ] {
        assert!(
            md.contains(expected),
            "missing {expected}: {md}\n{}",
            doc.source
        );
    }
}

#[test]
#[ignore = "requires the Rust book checkout, run tools/verify-markdown.sh"]
fn rust_book_corpus() {
    use std::{fs, path::Path};
    let root = Path::new("target/md-book/src");
    fn load_images(root: &Path, dir: &Path, assets: &mut BTreeMap<String, Vec<u8>>) {
        for item in fs::read_dir(dir).unwrap() {
            let file = item.unwrap();
            let path = file.path();
            if file.file_type().unwrap().is_dir() {
                load_images(root, &path, assets);
            } else if file.file_type().unwrap().is_file() {
                let key = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                assets.insert(key, fs::read(&path).unwrap());
            }
        }
    }
    let mut assets = BTreeMap::new();
    load_images(root, &root.join("img"), &mut assets);
    let mut paths: Vec<_> = fs::read_dir(root)
        .unwrap()
        .flatten()
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|s| s == "md"))
        .collect();
    paths.sort();
    let mut failed = vec![];
    let mut images = 0;
    for path in &paths {
        let input = fs::read_to_string(path).unwrap();
        match import(&input, &assets, ImageMode::Separate) {
            Ok(doc) => {
                images += doc.assets.len();
                for (key, data) in &assets {
                    if input.contains(&format!("src=\"{key}\""))
                        && !doc.assets.values().any(|v| v == data)
                    {
                        failed.push(format!("{}: missing or changed {key}", path.display()));
                    }
                }
                if doc.source.trim().is_empty()
                    || doc.source.matches("#image(").count() != input.matches("<img ").count()
                {
                    failed.push(format!("{}: missing content or image", path.display()));
                }
            }
            Err(e) => failed.push(format!("{}: {e}", path.display())),
        }
    }
    println!(
        "{} documents, {images} images, {} failed",
        paths.len(),
        failed.len()
    );
    assert!(
        paths.len() == 112 && images == 28 && failed.is_empty(),
        "{failed:#?}"
    );
}

#[test]
fn curves_and_placed_diagrams_stay_vector_in_both_modes() {
    let source = include_str!("fixtures/vector.typ");
    let md = export(source, &Default::default(), ImageMode::Separate).unwrap();
    assert_eq!(md.assets.len(), 2, "{} {:?}", md.markdown, md.warnings);
    let mut inline = md.markdown.clone();
    for (path, bytes) in &md.assets {
        let svg = std::str::from_utf8(bytes).unwrap();
        assert!(svg.contains("<path"), "{svg}");
        if svg.contains("linearGradient") {
            assert!(
                svg.contains("clipPath")
                    && svg.contains("transform")
                    && svg.matches("<path").count() >= 2,
                "{svg}"
            );
        } else {
            assert!(svg.contains("stroke-dasharray"), "{svg}");
        }
        let encoded = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes);
        inline = inline.replace(path, &format!("data:image/svg+xml;base64,{encoded}"));
    }
    let embedded = export(source, &Default::default(), ImageMode::Inline).unwrap();
    assert!(embedded.assets.is_empty());
    assert_eq!(embedded.markdown, inline);
}

#[test]
fn block_diagram_keeps_placed_label_in_one_svg() {
    let md = export(
        include_str!("fixtures/vector-label.typ"),
        &Default::default(),
        ImageMode::Separate,
    )
    .unwrap();
    assert_eq!(md.assets.len(), 1, "{:?}", md.warnings);
    assert!(
        md.markdown.contains("Before")
            && md.markdown.contains("After")
            && !md.markdown.contains("Label")
    );
    let svg = std::str::from_utf8(&md.assets["assets/image-1.svg"]).unwrap();
    assert!(svg.contains("<path") && svg.contains("<use"), "{svg}");
}

#[test]
fn word_preserves_original_svg_with_a_png_fallback() {
    let files = BTreeMap::from([("logo.svg".into(), SVG.to_vec())]);
    let doc = typst_more::docx::export(r#"#image("logo.svg", width:40pt)"#, &files).unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(doc.bytes)).unwrap();
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(
        &mut zip.by_name("word/media/image2.svg").unwrap(),
        &mut bytes,
    )
    .unwrap();
    assert_eq!(bytes, SVG);
    assert!(zip.by_name("word/media/image1.png").is_ok());
}
