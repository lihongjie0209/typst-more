use anyhow::{Result, anyhow};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};
use typst::{
    Library, LibraryExt, World,
    diag::{FileError, FileResult, SourceDiagnostic},
    foundations::{Bytes, Datetime, Duration},
    syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot},
    text::{Font, FontBook},
    utils::LazyHash,
};
use typst_layout::PagedDocument;

struct Fonts {
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
}

static FONTS: LazyLock<Fonts> = LazyLock::new(|| {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    if let Some(paths) = std::env::var_os("TYPST_MORE_FONT_PATHS") {
        for path in std::env::split_paths(&paths).filter(|p| !p.as_os_str().is_empty()) {
            db.load_fonts_dir(path);
        }
    }
    let paths: BTreeSet<_> = db
        .faces()
        .filter_map(|face| match &face.source {
            fontdb::Source::File(path) | fontdb::Source::SharedFile(path, _) => Some(path),
            _ => None,
        })
        .collect();
    let mut fonts: Vec<_> = typst_assets::fonts()
        .flat_map(|data| Font::iter(Bytes::new(data)))
        .collect();
    for path in paths {
        if let Ok(data) = std::fs::read(path) {
            fonts.extend(Font::iter(Bytes::new(data)));
        }
    }
    Fonts {
        book: LazyHash::new(FontBook::from_fonts(&fonts)),
        fonts,
    }
});

#[cfg(not(test))]
pub(crate) fn has_font(name: &str) -> bool {
    FONTS.book.contains_family(&name.to_lowercase())
}

// Only files generated from this document are visible to Typst.
struct Project {
    library: LazyHash<Library>,
    source: Source,
    files: BTreeMap<String, Bytes>,
}

impl World for Project {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }
    fn book(&self) -> &LazyHash<FontBook> {
        &FONTS.book
    }
    fn main(&self) -> FileId {
        self.source.id()
    }
    fn source(&self, id: FileId) -> FileResult<Source> {
        (id == self.main())
            .then(|| self.source.clone())
            .ok_or(FileError::AccessDenied)
    }
    fn file(&self, id: FileId) -> FileResult<Bytes> {
        if id == self.main() {
            return Ok(Bytes::from_string(self.source.clone()));
        }
        if !matches!(id.get().root(), VirtualRoot::Project) {
            return Err(FileError::AccessDenied);
        }
        self.files
            .get(id.get().vpath().get_without_slash())
            .cloned()
            .ok_or(FileError::AccessDenied)
    }
    fn font(&self, index: usize) -> Option<Font> {
        FONTS.fonts.get(index).cloned()
    }
    fn today(&self, _: Option<Duration>) -> Option<Datetime> {
        None
    }
}

fn message(d: &SourceDiagnostic) -> String {
    d.message.to_string()
}

pub fn compile(
    source: &str,
    assets: &BTreeMap<String, Vec<u8>>,
    pdf: bool,
    warnings: &mut Vec<String>,
) -> Result<Option<Vec<u8>>> {
    let (document, _) = layout(source, assets, warnings)?;
    if !pdf {
        return Ok(None);
    }
    typst_pdf::pdf(&document, &Default::default())
        .map(Some)
        .map_err(|errors| {
            anyhow!(
                "PDF: {}",
                errors.iter().map(message).collect::<Vec<_>>().join("\n")
            )
        })
}

fn source(text: &str) -> Result<Source> {
    let id = RootedPath::new(VirtualRoot::Project, VirtualPath::new("main.typ")?).intern();
    Ok(Source::new(id, text.to_owned()))
}

pub(crate) fn layout(
    source: &str,
    assets: &BTreeMap<String, Vec<u8>>,
    warnings: &mut Vec<String>,
) -> Result<(PagedDocument, Source)> {
    compile_project(source, assets, warnings, Library::default())
}

pub(crate) fn html(
    source: &str,
    assets: &BTreeMap<String, Vec<u8>>,
    warnings: &mut Vec<String>,
) -> Result<typst_html::HtmlDocument> {
    let library = Library::builder()
        .with_features([typst::Feature::Html].into_iter().collect())
        .build();
    // HTML drops placed content. Keep floating images at their text anchor.
    let source = &format!("#show place: it => it.body\n{source}");
    compile_project(source, assets, warnings, library).map(|(doc, _)| doc)
}

fn compile_project<T: typst::foundations::Output>(
    source: &str,
    assets: &BTreeMap<String, Vec<u8>>,
    warnings: &mut Vec<String>,
    library: Library,
) -> Result<(T, Source)> {
    let project = Project {
        library: LazyHash::new(library),
        source: self::source(source)?,
        files: assets
            .iter()
            .map(|(path, data)| (path.clone(), Bytes::new(data.clone())))
            .collect(),
    };
    let result = typst::compile::<T>(&project);
    warnings.extend(result.warnings.iter().map(message));
    let document = result.output.map_err(|errors| {
        anyhow!(
            "Typst: {}",
            errors.iter().map(message).collect::<Vec<_>>().join("\n")
        )
    })?;
    Ok((document, project.source))
}

pub(crate) fn quoted(s: &str) -> String {
    format!(
        "\"{}\"",
        s.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
            .replace('\r', "\\r")
            .replace('\t', "\\t")
    )
}

pub(crate) fn literal(s: &str) -> String {
    if s.chars()
        .any(|c| c.is_ascii_punctuation() || c.is_control())
        || s.trim() != s
        || s.contains("  ")
    {
        format!("#text({})", quoted(s))
    } else {
        s.to_string()
    }
}
