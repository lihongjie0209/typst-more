# typst-more

[![CI](https://github.com/lihongjie0209/typst-more/actions/workflows/ci.yml/badge.svg)](https://github.com/lihongjie0209/typst-more/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/typst-more.svg)](https://crates.io/crates/typst-more)
[![docs.rs](https://docs.rs/typst-more/badge.svg)](https://docs.rs/typst-more)
[MIT](https://github.com/lihongjie0209/typst-more/blob/main/LICENSE)

Convert Word DOCX and Markdown to editable Typst projects, and export Typst documents to Word or Markdown.

```toml
[dependencies]
typst-more = "0.3"
```

将未加密的 Word `.docx` 转为可编辑的 Typst 工程。Rust 直接读取 OOXML，通过 Typst 0.15.1 的库完成排版检查和可选的 PDF 导出。运行时无需安装 Word、Pandoc 或 Typst CLI。

## Markdown 转 Typst

```rust
use std::collections::BTreeMap;
use typst_more::markdown::{self, ImageMode};

fn convert_markdown(logo: Vec<u8>) -> anyhow::Result<typst_more::Conversion> {
    let input = "# 报告\n\n![标志](img/logo.png)\n\n公式 $x^2$";
    let assets = BTreeMap::from([("img/logo.png".to_owned(), logo)]);
    markdown::import(input, &assets, ImageMode::Inline)
}
```

`import` 返回已通过 Typst 编译检查的 `Conversion`。使用 `source` 获取源码，或用 `save` 写入新目录。默认不生成 PDF。支持标题、强调、删除线、嵌套列表、任务标记、引用、代码、链接、脚注、GFM 表格和常用 LaTeX 数学公式。公式通过 MiTeX 转换，不展开自定义宏。仅选择性处理 HTML 图片、换行和注释。

图片可使用相对路径或 Base64 Data URL。两种输出模式按内容去重。

- `ImageMode::Inline` 将图片字节写入 Typst 源码，返回的 `assets` 为空。大型位图会显著增加源码体积和编译内存。
- `ImageMode::Separate` 生成 `assets/image-1.png` 等相对路径，图片字节放入返回的 `assets`。

导入器只读取调用方提供的资源。缺失图片会保留为文字并记录警告，损坏的内嵌数据会返回错误。请检查 `warnings`。运行 `bash tools/verify-markdown.sh` 可下载固定版本的 [Rust Book](https://github.com/rust-lang/book/tree/c976903459e37407cfa6964530ea3469957b3549/src) 并检查 112 份文档的编译结果和 28 张插图的字节内容。

## Typst 转 Markdown

使用当前源码的 Rust 库接口导出单文件 Markdown。示例中的 `logo.png` 由调用方提供。

```rust
use std::collections::BTreeMap;
use typst_more::markdown::{self, ImageMode};

fn build(logo: Vec<u8>) -> anyhow::Result<String> {
    let source = r#"= 报告
#image("logo.png", alt: "标志")"#;
    let assets = BTreeMap::from([("logo.png".to_owned(), logo)]);
    let result = markdown::export(source, &assets, ImageMode::Inline)?;
    assert!(result.assets.is_empty());
    Ok(result.markdown)
}
```

| 图片模式 | Markdown 中的引用 | 返回的 `assets` |
|---|---|---|
| `ImageMode::Inline` | `![标志](data:image/png;base64,...)` | 空 |
| `ImageMode::Separate` | `![标志](assets/image-1.png)` | 相对路径到图片字节的映射，重复图片只存一次 |

部分 Markdown 阅读器会过滤 data URL，可改用独立文件模式。导出器不会下载远程图片，内嵌模式遇到外部图片引用时返回错误。图片采用 Typst HTML 目标产生的 Web 格式，可能与原始输入文件格式不同。

编辑器可传入已有的 `typst_html::HtmlDocument`，调用 `markdown::export_document(&doc, ImageMode::Inline)?`，无需重新编译。此接口只能读取 HTML 树中保留的内容。源码入口自动添加绘图规则，保留曲线、圆形、多边形和常见定位组合图。编辑器自行编译 HTML 目标时，可在入口源码前加上 `markdown::DRAWING_RULES`。如果 HTML 编译已经丢弃图形，导出阶段无法恢复。

绘图会生成独立 SVG 或内嵌 SVG Data URL。使用 `#html.frame[...]` 可显式指定一组内容作为一张图导出。需要导入 CeTZ 等外部包时，请由具备包解析能力的编辑器编译，再传入已编译的文档。

支持标题、强调、删除线、列表、代码、链接、脚注、GFM 表格和常用 LaTeX 公式。表格首行作为表头，合并单元格以空格位补齐。分页、页眉页脚等版面信息不保留，复杂公式可能近似转换。检查 `result.warnings` 获取 Typst 编译及转换提示。

## Typst 转 Word

编辑器已有编译好的 `PagedDocument` 时，可直接调用 `typst_more::docx::export_document(&doc, source.clone())?`。请传入编译该预览时的入口 `Source`，保留其 FileId 和语法树。此接口直接遍历排版结果，无需重新编译或读取项目文件。见 [编辑器接入说明](https://github.com/lihongjie0209/typst-more/blob/main/docs/reverse.md#编辑器接入)。

贝塞尔曲线、复杂形状、原始 SVG 图片及可识别的组合图写入 DOCX 的 SVG 图片，并附带透明 PNG 供旧阅读器显示。组合图中的定位标签随图移动，不能单独编辑。普通正文和简单直线、矩形仍使用 Word 对象。可用 [曲线样例](https://github.com/lihongjie0209/typst-more/blob/v0.3.0/tests/fixtures/vector.typ) 验证虚线、渐变、透明度、裁剪和旋转。

支持原生嵌套表格、连续表头重复、跨页表格及单元格内的简单列表。参见 [57 份表格样本的结构与文字验收](https://github.com/lihongjie0209/typst-more/blob/main/docs/table-results.csv)。

```sh
cargo run --locked -- project/main.typ -o output.docx
```

反向转换通过 Typst 库执行脚本，导出可编辑文字、简单列表和表格。支持原生页眉页脚、PAGE 与 NUMPAGES 域、超链接、书签及普通脚注。分式、二项式系数、根式、前后上下标、普通矩阵、求和、连乘、多重积分、函数和定界符等可导出为 Word 原生可编辑公式。详见 [24 份 LibreOffice 公式文档的往返结果](https://github.com/lihongjie0209/typst-more/blob/main/docs/math-results.csv)。正文和已识别的标题使用 Word 原生段落样式，能核对原文和行距的普通正文支持在 Word 中自动换行和跨页重排。详见 [技术原理、限制和复验](https://github.com/lihongjie0209/typst-more/blob/main/docs/reverse.md) 及 [150 份往返验收结果](https://github.com/lihongjie0209/typst-more/blob/main/docs/reverse-results.csv)。

## 快速试用

使用支持 Rust 2024 的近期稳定版工具链。开发时使用 Rust 1.96。中文文档建议安装 Noto Serif CJK SC，WSL 下需确保 Linux 进程能找到相应字体。

```sh
cargo run --locked -- tests/fixtures/demo.docx -o target/demo --pdf
cargo test --locked
```

省略 `-o` 时在原文件旁新建 `<文件名>-typst` 目录。为避免覆盖手工编辑的脚本，已有目录会触发错误。省略 `--pdf` 时仍会执行 Typst 编译检查。

- `main.typ` 包含正文、样式和相对路径图片引用。
- `assets/` 保存嵌入的图片，重复引用同一路径时只导出一次。
- `main.pdf` 是可选预览。编译和部分降级警告输出到标准错误。

## 以 Microsoft Word 为排版参考

CLI 增加 `--word-layout`，Rust 调用为 `typst_more::convert_with_layout(file, true, typst_more::Layout::Word)`。原有 `convert` 和 CLI 默认使用 Portable 模式。Word 模式会刷新页眉页脚里显式引用且有缓存位置的自定义字段，可能把当前属性值写到可编辑源码中。正文仍保留缓存文字。布尔值采用 Y/N，日期采用年/月/日，其他区域设置和字段格式开关可能产生差异。

```sh
TYPST_MORE_FONT_PATHS=/path/to/local/fonts cargo run --locked -- --word-layout --pdf input.docx -o target/word-preview
```

字体目录通过环境变量传给 Rust 进程，多个目录使用本机路径分隔符。字体库在首次使用时初始化。字体仍由本机提供，在其他环境编辑或编译时也需要安装对应字体。下方 Word 验收脚本可在 WSL 中从 Windows 临时加载实测字体。

## Rust 调用

```rust
use std::{fs::File, path::Path};

fn main() -> anyhow::Result<()> {
    let result = typst_more::convert(File::open("input.docx")?, true)?;
    for warning in &result.warnings {
        eprintln!("{warning}");
    }
    result.save(Path::new("output"))
}
```

`src/lib.rs` 管理 DOCX 包和输出。`src/word.rs` 解析文档关系、样式链、编号和正文并生成 Typst。`src/compiler.rs` 实现 Typst 的 `World`，仅向编译器提供生成的源码和资源。单个解压部件限 32 MiB，累计读取限 128 MiB。

## 阶段目标与验收标准

| 阶段 | 交付内容 | 验收标准 |
|---|---|---|
| 1 基础转换 | DOCX 解包、可编辑源码、相对路径资源和可选 PDF | 移动目录后可重新编译，非法输入返回错误 |
| 2 常用内容 | 标题、列表、样式继承、链接、图片、表格 | 对应的集成测试通过，输入中的 Typst 语法保留为文字 |
| 3 段落与页面 | 段前段后、上下文间距、固定和倍数行距、首行与悬挂缩进、普通分节、默认页眉页脚 | 复杂样例先纵向后横向，页眉跨节继承，页码随页更新，首行缩进 22 pt |
| 3 表格 | 网格列宽、横向和纵向合并、表格段落样式 | 2×2 合并区域只保留一个主单元格，其余五格文本各出现一次 |
| 4 复杂内容 | 分数、根式、上下标、脚注、浮动图片、多级编号 | 公式生成数学源码，脚注可编辑，浮图在第二页，编号依次为 1、1.1、1.2、2、2.1 |
| 4 逐页回归 | 两份 DOCX、Microsoft Word 导出的参考 PDF、对照脚本 | 四页分别满足下述门槛，比较失败返回非零退出码 |

段落与分节实现位于 `src/word/layout.rs`，公式、编号及图片锚点位于 `src/word/complex.rs`。默认页眉页脚支持 PAGE 和 NUMPAGES 域，引用图片和链接时使用所在部件的关系表。

## 复现验收

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
bash tools/verify.sh
```

`verify.sh` 运行 Rust 测试，转换 `tests/fixtures/` 下的 demo 和 advanced，再通过 Python 3.10+ 与 Poppler 的 `pdftotext`、`pdfimages` 逐页比较。验证工具不参与转换。建议使用 Noto Serif CJK SC 复现样例。已有 Word 参考 PDF 时可以直接运行以下命令。

```sh
python3 tools/compare.py reference.pdf output/main.pdf
```

需要更新参考件时，在已安装 Microsoft Word 的 Windows 环境下，向 `tools/export-word.ps1` 传入绝对路径参数 `-InputFile` 与 `-Pdf`。脚本以只读方式打开 DOCX，拒绝覆盖已有 PDF。仅用于受信任的测试文档。

以下为本项目选定的样例回归阈值，不代表任意文档的还原率。

- 页数及每页栅格图片数量相同，页面宽高误差各不超过 0.5 pt。
- 文字经 Unicode NFKC 规范化并去除空白后，每页各字符出现次数一致。使用 SequenceMatcher 计算的顺序相似度至少为 95%。数学上下标的 PDF 提取顺序可能不同，脚本会打印差异。
- 对同一页两边都仅出现一次的相同词，按左上角欧氏距离计算偏移，中位数不超过 15 pt，最大值不超过 30 pt。非空页没有可匹配词时判为失败。重复词、未匹配词、图片位置及线框外观仍需目视核对。

## 150 份开源文档验收

按上游提交和 SHA-256 固定每份输入。原始 57 份清单和报告保存在 `tools/core.sha256`、`docs/baseline-57.json` 和 `docs/corpus-results.csv`。扩展集使用 `tools/corpus.sha256`，逐份结果见 [word-acceptance.csv](https://github.com/lihongjie0209/typst-more/blob/main/docs/word-acceptance.csv)，上一轮报告保存在 [results-150.csv](https://github.com/lihongjie0209/typst-more/blob/main/docs/results-150.csv)。空值表示该指标不适用或没有参考件。

| 文档来源 | 数量 | 覆盖 |
|---|---:|---|
| [python-docx](https://github.com/python-openxml/python-docx/tree/e45454602b53e8e572b179ccf1c91093ec9f4ed7/features/steps/test_files) | 41 | 表格、节与样式 |
| [python-mammoth](https://github.com/mwilliamson/python-mammoth/tree/99a5a90e1a27a4159e542e22104ebbf179439ef2/tests/test-data) | 16 | 正文、图片与注释，未选依赖外链图片的 external-picture |
| [docxcompose](https://github.com/4teamwork/docxcompose/tree/b8bac82507786aa350178ad39bfeb9555b3f7429/tests/docs) | 92 | 59 份单独文档与 33 份合并样本 |
| [python-docx-template](https://github.com/elapouya/python-docx-template/tree/1f143fbe86c19ecb28c3205d5f4b1547c7e2d7ad/tests/templates) | 1 | 东亚文字模板 |

### 本轮结果

| 参考环境及口径 | 修改前 | 修改后 | 原有通过转失败 |
|---|---:|---:|---:|
| LibreOffice 原始 57 份，唯一词 | 52/57 | 52/57 | 0 |
| LibreOffice 全集，唯一词 | 109/150 | 111/150 | 0 |
| LibreOffice 全集，含重复词 | 113/150 | 115/150 | 0 |
| Microsoft Word 可用参考，唯一词 | 65/126 | 114/126 | 0 |
| Microsoft Word 可用参考，含重复词 | 66/126 | 126/126 | 0 |

Word 组修改前使用上轮输出，本轮使用 Word 模式和本机 Office 字体。两组的差异包含字体变化。LibreOffice 组使用默认 Portable 模式。两种对照的输入和阈值均未改变。12 份未通过唯一词标准的 Word 参考件均含没有唯一词可测的非空页，保留原始结果。含重复词的检查采用已有的一对一匹配方法，位置阈值仍为中位数 15 pt、最大 30 pt。

两种模式均编译通过 150 份。Word 对照覆盖 162 页，综合均分从 77.77 升到 95.40。LibreOffice 对照覆盖 197 页，均分从 87.22 升到 88.15。Word 16.0.17932 批量导出跳过 22 份含外部关系或嵌入对象等的文件，m-endnotes 与 m-tiny-picture-target-base-relative 打开失败。两者均保留在 LibreOffice 全集。测试集以功能样本为主，长篇中文业务文档覆盖有限。不同字体、Office 版本会影响结果。

### 复现流程

需要 Poppler、LibreOffice、curl 和 Rust。Python 依赖仅用于评分、差异图和相应测试。以下命令在项目根目录执行。

```sh
python3 -m venv target/venv
. target/venv/bin/activate
python3 -m pip install -r tools/requirements.txt
bash tools/verify.sh
python3 tools/corpus.py --fidelity
python3 -m unittest discover -s tools
```

每次在 `target/corpus/run-*` 生成参考件、转换工程、逐页 report.json 和可选的 fidelity 目录。定位问题时先在 `src/word/tests.rs` 提取最小 XML，运行 `cargo test --locked --lib` 确认复现，再修复和重跑。用同一批参考件验证，最后重新生成全套参考件。以下 RUN 换成本次输出目录。

```sh
RUN=target/corpus/run-本次编号
python3 tools/corpus.py --refs "$RUN/refs" --core
python3 tools/corpus.py --refs "$RUN/refs" --repeats
python3 tools/corpus.py --fidelity
```

默认有新增失败或编译失败时返回非零。唯一词口径的已知差异记录在 corpus-known.txt 和 expanded-known.txt，重复词口径单列 repeats-known.txt。使用 `--strict` 要求每份通过。重复词按同页同词坐标距离由小到大进行一对一匹配，候选组合超过 65536 时按行和横坐标配对。两个仅含重复词的表格 p-tbl-cell-access、p-tbl-having-applied-style 分别匹配 31、51 个词，最大偏移 12.17、9.60 pt。

### Word 复核与评分

仅在装有 Word 的 WSL 宿主机上对可信文件批量导出。脚本禁用宏、只读打开临时副本，并按输入、脚本和 PDF 摘要复用缓存。更换 Word 版本或字体后加 `--refresh`。部分文档打开失败时第一条命令返回非零，请核对 index.json，再对已成功的参考件运行第二条命令。评分输出使用新目录。

```sh
python3 tools/word_batch.py target/corpus/inputs target/word
bash tools/verify-word.sh target/word
```

`verify-word.sh` 先验证两份中文样例，再执行 `python3 tools/corpus.py --word-refs target/word --repeats --strict --fidelity`。在 WSL 中默认读取本机 Arial、Arial Black、Calibri、Cambria、Times New Roman、Symbol、微软雅黑和宋体。也可以提前设置 `TYPST_MORE_FONT_PATHS` 指向本机已备好的字体目录。验收脚本不会将字体打包。Word 批量导出与验证分开，反复验证无需重新打开 Word。

Word 验收核对 DOCX、导出脚本和 PDF 摘要。已取得参考件的样本列在 `tools/word-coverage.txt`，减少覆盖、转换失败、逐页对照失败或空表格边框偏差超过 1 pt 都会导致命令返回非零。报告单列参考件覆盖数。要复测唯一词口径，沿用相同字体目录并去掉 `--repeats`，预期会报告 12 份失败。

scores.json 记录每页指标。差异图中红色为参考、蓝色为转换结果、黑色为重合字迹。评分按每项适用页的平均分计算，再按适用权重归一化。文字占 25（字符出现次数重合度），位置 20（15 pt 内匹配词），分页 15（纸张及逐页字符计数一致），样式 10（字体、字号、强调及颜色分布），表格 10（横竖线起点近似），图片 10（边界框距离 20 pt 内），视觉 10（54 DPI 模糊后的墨迹相似度）。线条可能来自其他图形，提取的字符差异也可能来自项目符号或分页。评分用于排序和定位，不替代逐页验收。

本轮 Word 模式覆盖奇偶分节、空白页、页脚定位、脚注字号、段落与下段同页、制表位、嵌套项目符号、东亚字体别名和行网格。两种模式都支持在列宽不全时按完整行的绝对单元格宽度推导列宽，并近似绘制空白 SmartArt 基本块列表。跨节复杂页眉、部分字体度量和 CJK 行网格仍为近似。布局分数不能保证逐像素一致。

## 已知边界

按正文文字及默认语言选择中西文排版参数，缺失字体时采用替代字体。分页及换行可能随字体变化。页面未指定尺寸时采用 Letter。支持版面相同的连续分节、首页和奇偶页页眉页脚，Portable 模式下奇偶分节按普通分页近似处理。尾注在文末另起一页，未覆盖分节重编号。简单制表位支持左对齐、居中、右对齐和点引导符。文字环绕、复杂图形、部分公式及复杂表格仍可能降级。旧版二进制 `.doc` 与加密文档暂不支持。

## 发布

将版本更新到 `Cargo.toml` 和 `Cargo.lock`，合入 `main` 后推送对应的 `v<版本号>` 标签。GitHub Actions 在 Rust、文档转换、打包和 Python 检查全部通过后核对标签与提交，再自动发布到 crates.io。普通分支推送、拉取请求和手动运行仅执行检查。

仓库维护者需在 [crates.io 设置](https://crates.io/crates/typst-more/settings) 中一次性配置 Trusted Publishing，绑定 `lihongjie0209/typst-more`、工作流 `ci.yml` 和环境 `crates-io`。发布任务通过 GitHub OIDC 换取短期令牌。
