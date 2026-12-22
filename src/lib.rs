//! Convert Word DOCX and Markdown to and from Typst.
mod compiler;
pub mod docx;
pub mod markdown;
mod math;
mod vector;
mod word;

use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Seek},
    path::Path,
};
use zip::ZipArchive;

#[derive(Default)]
pub struct Conversion {
    pub source: String,
    pub assets: BTreeMap<String, Vec<u8>>,
    pub warnings: Vec<String>,
    pub pdf: Option<Vec<u8>>,
}

impl Conversion {
    /// Create a fresh directory so existing edits can never be overwritten.
    pub fn save(&self, dir: &Path) -> Result<()> {
        if let Some(parent) = dir.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::create_dir(dir).with_context(|| format!("需要新建输出目录 {}", dir.display()))?;
        if !self.assets.is_empty() {
            fs::create_dir(dir.join("assets"))?;
        }
        for (name, data) in &self.assets {
            ensure!(
                Path::new(name).parent() == Some(Path::new("assets")) && !name.contains(".."),
                "无效资源路径"
            );
            fs::write(dir.join(name), data)?;
        }
        fs::write(dir.join("main.typ"), &self.source)?;
        if let Some(pdf) = &self.pdf {
            fs::write(dir.join("main.pdf"), pdf)?;
        }
        Ok(())
    }
}

struct Package<R> {
    archive: ZipArchive<R>,
    remaining: u64,
}

impl<R: Read + Seek> Package<R> {
    fn part(&mut self, path: &str) -> Result<Vec<u8>> {
        let mut file = self
            .archive
            .by_name(path)
            .with_context(|| format!("读取 {path} 失败"))?;
        let limit = self.remaining.min(32 << 20);
        ensure!(file.size() <= limit, "DOCX 解压大小超限: {path}");
        let mut bytes = Vec::new();
        (&mut file).take(limit + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 <= limit, "DOCX 解压大小超限: {path}");
        self.remaining -= bytes.len() as u64;
        Ok(bytes)
    }
    fn xml(&mut self, path: &str) -> Result<String> {
        if self.archive.index_for_name(path).is_none() {
            return Ok("<empty/>".into());
        }
        Ok(String::from_utf8(self.part(path)?)?)
    }
}

/// Parse a DOCX, generate source and check its layout with the Typst library.
pub fn convert(input: impl Read + Seek, pdf: bool) -> Result<Conversion> {
    convert_with_layout(input, pdf, Layout::Portable)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    #[default]
    Portable,
    /// Honor parity breaks and refresh referenced header and footer properties.
    Word,
}

pub fn convert_with_layout(
    input: impl Read + Seek,
    pdf: bool,
    layout: Layout,
) -> Result<Conversion> {
    let mut package = Package {
        archive: ZipArchive::new(input).context("需要未加密的 DOCX 文件")?,
        remaining: 128 << 20,
    };
    let mut result = word::render(&mut package, layout)?;
    result.pdf = compiler::compile(&result.source, &result.assets, pdf, &mut result.warnings)?;
    Ok(result)
}
