use anyhow::{Context, Result};
use clap::Parser;
use std::{fs::File, path::PathBuf};

#[derive(Parser)]
#[command(version, about = "Word DOCX 与 Typst 双向转换")]
struct Args {
    input: PathBuf,
    /// DOCX 输入指定新建工程目录，Typst 输入指定新建 .docx 文件
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// 同时生成 main.pdf
    #[arg(long)]
    pdf: bool,
    /// 使用 Word 奇偶分节规则，并刷新页眉页脚引用的自定义属性
    #[arg(long)]
    word_layout: bool,
}

fn main() -> Result<()> {
    let args = Args::parse();
    if args
        .input
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("typ"))
    {
        anyhow::ensure!(
            !args.pdf && !args.word_layout,
            "--pdf 和 --word-layout 仅适用于 DOCX 输入"
        );
        let path = args
            .output
            .unwrap_or_else(|| args.input.with_extension("docx"));
        let doc = typst_more::docx::from_path(&args.input)?;
        use std::io::Write;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut file = File::create_new(&path)
            .with_context(|| format!("无法新建 {}，请检查输出路径或同名文件", path.display()))?;
        file.write_all(&doc.bytes)?;
        for w in doc.warnings {
            eprintln!("警告：{w}");
        }
        println!("{}", path.display());
        return Ok(());
    }
    let dir = args.output.unwrap_or_else(|| {
        let mut name = args.input.file_stem().unwrap_or_default().to_owned();
        name.push("-typst");
        args.input.with_file_name(name)
    });
    let file =
        File::open(&args.input).with_context(|| format!("无法打开 {}", args.input.display()))?;
    let result = typst_more::convert_with_layout(
        file,
        args.pdf,
        if args.word_layout {
            typst_more::Layout::Word
        } else {
            typst_more::Layout::Portable
        },
    )?;
    for warning in &result.warnings {
        eprintln!("警告：{warning}");
    }
    result.save(&dir)?;
    println!("{}", dir.join("main.typ").display());
    Ok(())
}
