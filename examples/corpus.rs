//! Convert the entire acceptance set in one process to share Typst's font cache.
use anyhow::{Context, Result};
use std::{
    env,
    fs::{self, File},
    path::PathBuf,
};

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let root = PathBuf::from(args.next().context("missing corpus root")?);
    let output = PathBuf::from(args.next().context("missing output")?);
    let layout = if env::var_os("TYPST_MORE_WORD_LAYOUT").is_some() {
        typst_more::Layout::Word
    } else {
        typst_more::Layout::Portable
    };
    fs::create_dir(&output)?;
    for name in args {
        let path = root.join(&name);
        let dir = output.join(path.file_stem().unwrap());
        let result = File::open(&path)
            .map_err(anyhow::Error::from)
            .and_then(|f| typst_more::convert_with_layout(f, true, layout))
            .and_then(|doc| {
                doc.save(&dir)?;
                Ok(doc.warnings.join("\n"))
            });
        let log = result.unwrap_or_else(|err| format!("Error: {err:#}"));
        fs::write(dir.with_extension("log"), log)?;
    }
    Ok(())
}
