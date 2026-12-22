use anyhow::{Context, Result};
use std::{env, fs, path::PathBuf};
fn main() -> Result<()> {
    let mut args = env::args_os().skip(1).map(PathBuf::from);
    let root = args.next().context("missing Typst projects")?;
    let out = args.next().context("missing DOCX directory")?;
    fs::create_dir(&out)?;
    let mut failed = 0;
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        match typst_more::docx::from_path(&entry.path().join("main.typ")) {
            Ok(doc) => {
                fs::write(out.join(format!("{name}.docx")), doc.bytes)?;
                for w in doc.warnings {
                    eprintln!("{name}: {w}");
                }
            }
            Err(e) => {
                failed += 1;
                eprintln!("{name}: {e}");
            }
        }
    }
    anyhow::ensure!(failed == 0, "{failed} failed");
    Ok(())
}
