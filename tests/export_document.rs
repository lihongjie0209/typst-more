//! Exercise the public editor API with a self-contained, in-memory Typst world.
use std::{
    collections::{BTreeMap, HashMap},
    io::{Cursor, Read},
};
use typst::{
    Library, LibraryExt, World,
    diag::{FileError, FileResult},
    foundations::{Bytes, Datetime, Duration},
    syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot},
    text::{Font, FontBook},
    utils::LazyHash,
};
use typst_layout::PagedDocument;
use typst_more::docx::{self, Export};

struct Editor {
    library: LazyHash<Library>,
    fonts: Vec<Font>,
    book: LazyHash<FontBook>,
    main: Source,
    files: HashMap<FileId, Source>,
}

fn source(path: &str, text: &str) -> Source {
    let id = RootedPath::new(VirtualRoot::Project, VirtualPath::new(path).unwrap()).intern();
    Source::new(id, text.to_owned())
}

impl World for Editor {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }
    fn book(&self) -> &LazyHash<FontBook> {
        &self.book
    }
    fn main(&self) -> FileId {
        self.main.id()
    }
    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main() {
            return Ok(self.main.clone());
        }
        self.files.get(&id).cloned().ok_or(FileError::AccessDenied)
    }
    fn file(&self, id: FileId) -> FileResult<Bytes> {
        self.source(id).map(Bytes::from_string)
    }
    fn font(&self, i: usize) -> Option<Font> {
        self.fonts.get(i).cloned()
    }
    fn today(&self, _: Option<Duration>) -> Option<Datetime> {
        Datetime::from_ymd(2042, 5, 17)
    }
}

fn preview(text: &str, child: &str) -> (PagedDocument, Source) {
    let fonts: Vec<_> = typst_assets::fonts()
        .flat_map(|data| Font::iter(Bytes::new(data)))
        .collect();
    let child = source("work/live.typ", child);
    let vars = source("work/vars.typ", r#"#let title = [ImportedTitle]"#);
    let editor = Editor {
        library: LazyHash::new(Library::default()),
        book: LazyHash::new(FontBook::from_fonts(&fonts)),
        fonts,
        main: source("work/report.typ", text),
        files: HashMap::from([(child.id(), child), (vars.id(), vars)]),
    };
    let doc = typst::compile::<PagedDocument>(&editor).output.unwrap();
    (doc, editor.main)
}

fn xml(out: &Export, part: &str) -> String {
    let mut zip = zip::ZipArchive::new(Cursor::new(&out.bytes)).unwrap();
    let mut text = String::new();
    zip.by_name(part)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

#[test]
fn already_compiled_editor_document_needs_no_world_or_recompile() {
    let export: fn(&PagedDocument, Source) -> anyhow::Result<Export> = docx::export_document;
    let (doc, main) = preview(
        r#"#import "vars.typ": title
#set page(footer: context [#counter(page).display()])
#title
#include "live.typ"
#datetime.today().display("[year]")"#,
        "UnsavedChild",
    );
    let out = export(&doc, main.clone()).unwrap();
    let body = xml(&out, "word/document.xml");
    for value in ["ImportedTitle", "UnsavedChild", "2042"] {
        assert!(body.contains(value), "{value}");
    }
    assert!(xml(&out, "word/footer1.xml").contains(" PAGE "));
    assert_eq!(export(&doc, main).unwrap().bytes, out.bytes);
}

#[test]
fn child_context_does_not_borrow_entry_page_fields() {
    let (doc, main) = preview(
        r#"#include "live.typ""#,
        r#"#set page(footer: context [Child #str(counter(page).get().first())])
ChildBody"#,
    );
    let out = docx::export_document(&doc, main).unwrap();
    let footer = xml(&out, "word/footer1.xml");
    assert!(footer.contains("Child") && footer.contains('1'));
    assert!(!footer.contains("fldSimple"), "{footer}");
}

#[test]
fn both_entry_points_share_the_same_docx_writer() {
    let text = "= Example\n\nA $x^2$\n\n#table(columns:(100pt,100pt), [One], [Two])";
    let (doc, main) = preview(text, "");
    let out = docx::export_document(&doc, main).unwrap();
    let standalone = docx::export(text, &BTreeMap::new()).unwrap();
    assert_eq!(out.bytes, standalone.bytes);
    assert_eq!(out.warnings, standalone.warnings);
}

#[test]
fn equal_offsets_in_different_files_cannot_create_entry_fields() {
    let text = r#"#set page(footer: context [#str(counter(page).get().first())])
Body"#;
    let (doc, entry) = preview(text, "");
    let genuine = docx::export_document(&doc, entry).unwrap();
    let other = docx::export_document(&doc, source("other.typ", text)).unwrap();
    assert!(xml(&genuine, "word/footer1.xml").contains(" PAGE "));
    assert!(!xml(&other, "word/footer1.xml").contains("fldSimple"));
}

#[test]
fn child_diagram_keeps_placed_label_in_one_svg() {
    let (doc, entry) = preview(
        r#"#include "live.typ""#,
        include_str!("fixtures/vector-label.typ"),
    );
    let out = docx::export_document(&doc, entry).unwrap();
    let body = xml(&out, "word/document.xml");
    assert!(body.contains("Before") && body.contains("After"));
    assert_eq!(body.matches("<asvg:svgBlip ").count(), 1);
    assert!(!body.contains("Label"));
    let svg = xml(&out, "word/media/image2.svg");
    assert!(svg.contains("<path") && svg.contains("<use"), "{svg}");
}

#[test]
fn header_svg_and_fallback_have_local_relationships() {
    let (doc, entry) = preview(
        "#set page(header: [#circle(radius: 8pt, fill:red)])\nBody",
        "",
    );
    let out = docx::export_document(&doc, entry).unwrap();
    let header = xml(&out, "word/header1.xml");
    roxmltree::Document::parse(&header).unwrap();
    assert!(header.contains("<asvg:svgBlip "));
    assert!(!xml(&out, "word/document.xml").contains("<asvg:svgBlip "));
    let rels = xml(&out, "word/_rels/header1.xml.rels");
    assert!(rels.contains("media/image1.png") && rels.contains("media/image2.svg"));
}
