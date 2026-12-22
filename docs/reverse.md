# Typst 到 Word

```sh
cargo run --locked -- project/main.typ -o output.docx
```

省略输出参数时生成同名 DOCX。CLI 拒绝覆盖已有文件。读取入口文件和相邻 `assets/` 的普通文件，资源合计限 128 MiB。Rust 也可以直接传入内存中的源码和资源。

```rust
let out = typst_more::docx::export(&source, &assets)?;
for warning in out.warnings {
    eprintln!("{warning}");
}
let bytes = out.bytes;
```

## 编辑器接入

```rust
fn export_preview(
    doc: &typst_layout::PagedDocument,
    source: &typst::syntax::Source,
) -> anyhow::Result<typst_more::docx::Export> {
    typst_more::docx::export_document(doc, source.clone())
}
```

入口文件可以有任意路径。使用与预览同一轮编译的入口 Source，保持 FileId 和语法树不变。接口借用排版结果，无需 World。include、import、编辑器内尚未保存的内容、项目字体选择和日期均由编辑器编译时确定。DOCX 引用字体名称，阅读端缺少字体时 Word 可能替换字体。

`export_document` 只返回转换阶段的警告，编译警告由编辑器保留。原有 `export` 继续进行独立编译并合并两个阶段的警告。两个入口共用同一套 DOCX 写入逻辑。页眉页脚中需要查询源码的上下文表达式仅对入口文件生效。其他 FileId 的 span 不参与入口源码匹配，子文件中依赖源码才能识别的动态域可能只保留排版后的文本。

## 实现原理

1. `src/compiler.rs` 复用已有 Typst World。源码经 Typst 0.15.1 求值和排版得到 PagedDocument。变量、循环、函数和样式在此阶段生效。没有读取原始 DOCX，也没有从 PDF 提取内容。
2. `src/docx.rs` 递归访问每页 Frame，组合嵌套坐标。每个 TextItem 保留 Unicode 文本、基线、字体、字号和颜色。先按基线分组，再按横坐标排序。同一行中的间隙用制表位表示，行间空白用段前距和固定行高表示。段落位置采用二十分之一磅，字号采用半磅。默认逐页分节，能确认同一段落跨页时合并相邻节。
3. `src/docx/structure.rs` 在几何排序前记录 Tag 的起止位置。heading 转大纲级别，table 和 cell 的列、行、跨列和跨行信息转为 Word 表格的 tblGrid、gridSpan 和 vMerge。网格不完整时退回定位文本。`src/docx/numbering.rs` 为可识别的简单项目符号和十进制列表生成 numbering.xml。
4. `src/docx/flow.rs` 跨页面记录 Typst 段落标签、原文和显式换行位置。按阅读顺序拼接各行后，逐字核对原文，并检查行距、缩进和行内间隙。符合条件的多行正文写为一个 `w:p`，保留各文字片段的样式。自动折行交给 Word，显式换行写为 `w:br`。根据文本框宽度设置右缩进，只有页面宽度可用时按左右对称估计。
5. `src/docx/styles.rs` 按正文及各级标题分组，跨页统计格式组合覆盖的字符数。将每组覆盖字符最多的组合写入 `word/styles.xml`，创建默认样式 `Normal` 和实际用到的 `Heading1` 至 `Heading9`。正文的粗体、斜体保留在文字片段上。段落通过 `w:pStyle` 引用样式，文字片段只写与该样式不同的属性。例如标题里的普通字重会显式关闭粗体。
6. `src/docx/native.rs` 先遍历页面，索引有标签的位置并检查脚注配对。按 Typst 的 artifact、link-marker、footnote 和 entry 标签区分正文、页眉、页脚和脚注。在正文分行前抽出这些内容，写入独立的 OOXML 部件。每个部件分别登记链接和所需的图片关系。
7. Rust 写入 WordprocessingML，将 PNG、JPEG、GIF 写入 word/media。普通位图和基础矩形、直线通过 VML 定位。复杂曲线和 SVG 通过 DrawingML 定位。使用 ZIP 封装正文、编号、资源、内容类型与关系文件，输出标准 .docx 扩展名的 OOXML 包。

## 限制

跨页合并要求相邻页的纸张尺寸相同，同一普通段落连续出现在前页末尾和后页开头，且所有片段的原文和行距都能核对。遇到表格、定位图片、页眉页脚文字干扰或不规则行距时会保留分页，无法跨这些页重排。显式分页仍然分节。样式从排版结果推断，无法恢复原始 Word 的自定义样式名。标题识别依赖 Typst 的 heading 标签。行距和缩进仍单独定位，表格单元格文字仍使用直接格式。修改样式时，局部覆盖的属性保持原值，大幅调高字号可能受固定行高限制。复杂多级编号主要保留排版结果。带分隔线的增广矩阵、带编号的公式等暂不支持的结构会保留定位文字和图形，并产生警告。复杂图形与正文混排时可能拆成多个对象，跨对象的旋转和裁剪可能近似。暂不支持直接嵌入 PDF 图片。部分表格线条以独立绘图对象表示。CLI 暂不支持任意外部模块及包导入。不同机器的本地字体会影响版面。

## 表格往返验收

使用 [LibreOffice OOXML 测试目录](https://github.com/LibreOffice/core/tree/31445f4fa9a527ad954063e0a1fa3a4dc72a241b/sw/qa/extras/ooxmlexport/data) 中的 57 份样本。文件名和 SHA-256 固定在 `tools/table-corpus.sha256`。其中 55 份含正文表格，另两份没有正文表格，检查是否错误生成表格。

```sh
python3 tools/table_corpus.py target/table-acceptance
python3 tools/word_batch.py --allow-links target/table-acceptance/docx target/table-acceptance/word
bash tools/verify-tables.sh
```

第一步完成双向转换，核对表格层次、行及单元格顺序、跨行跨列、行首行尾省略的网格列、重复表头标记和各格文字。文字对比忽略空白、零宽空格、已删除和移走的旧内容。第二步依赖桌面版 Word，输入仅限本地生成的可信文件。第三步在 Word 编辑自建样例并保存重开，核对 40 行跨页数据的重复表头、嵌套表格和两处单元格修改，再做一次双向转换。

[本轮结果](table-results.csv)覆盖 78 张表、280 行、950 个单元格，包括 3 张内表、126 个 gridSpan、17 个 vMerge、21 个 gridBefore 和 6 个 gridAfter。57 份输出均可由 Word 导出 PDF。结构和规范化文字匹配不保证字体、行高、边框和分页完全相同。

同纸张且脚注不冲突的跨页表格由 Word 自动分页，保留首部连续表头，按横坐标恢复跨页长行中的分列。跨页网格线按统一边框近似。单元格内的强制分页改为换行并给出警告。省略列使用带 metadata 的占位单元格，保留与真实空白单元格的区别。跨纸张或脚注区域的表格可能降级为定位文字。

## 可编辑公式

`src/docx/equation.rs` 从 Typst 求值后的公式标签读取内容，和 Word 读取器共用 `src/math.rs` 中的公式树。行内公式写入 `m:oMath`，独立公式用 `m:oMathPara` 包裹。支持分式、平方根、指定次数的根式、右侧上下标及嵌套。普通矩阵用 m:m 保留行、列、单元格和嵌套公式，外围括号用 m:d 表示。求和、连乘和积分写入 m:nary，带下限的 lim 写入 m:limLow。写入原生公式后跳过重复的字形和分数线。页尾公式的结束标签有时位于下一页，因此每页结束时也会处理已采集的公式。Typst 上下标节点未显式记录运算范围。导出时将后续项目归入运算符，遇到同层的加减号、常用关系符或逗号等停止。复杂表达式的分组可能和作者意图不同。Word 会自行计算公式高度和间距，往返排版可能有差异。

- `cargo test --locked --test math` 检查独立公式的居中缩进，并对 10 个字母、5 个数字和 6 种结构组成的 300 个公式逐项核对首次导出和往返导出后的节点、参数位置及文本。另测矩阵定界符、嵌套单元格、带上下限和不带上下限的积分、连乘、求和及极限。
- `bash tools/verify-math.sh` 在支持 Windows 互操作的 WSL 上调用桌面版 Word。检查 300 个公式能否被 Word 识别，再用 5 个混合行内和独立公式的样例检查编辑能力。将第二个公式的分母从 3 改成 7，保存重开，检查指数和根次数，并在 DOCX → Typst → DOCX 后核对公式总数和新分母。另用 operators.typ 在 Word 内将第一组矩阵第 2 行第 2 列从 4 改成 9，将求和上限从 n 改成 k，保存重开并验证往返后的编辑结果。脚本另存修改后的文件，保留原样例。

### LibreOffice 数学样本

样本来自 [LibreOffice core 的 OOXML 导出测试目录](https://github.com/LibreOffice/core/tree/31445f4fa9a527ad954063e0a1fa3a4dc72a241b/sw/qa/extras/ooxmlexport/data)，版本固定为 `31445f4fa9a527ad954063e0a1fa3a4dc72a241b`。其中 24 份 `math-*.docx` 的校验值保存在 `tools/math-corpus.sha256`。脚本使用 curl 下载并校验，复跑使用本地缓存。输出目录需为新路径。

```sh
python3 tools/math_corpus.py target/math-acceptance
python3 tools/word_batch.py target/math-acceptance/docx target/math-acceptance/word
```

第一步在本地执行 Word → Typst → Word，生成 Typst PDF 并按顺序检查公式。第二步可选，需要 WSL 和桌面版 Word，仅打开重新生成的 DOCX。本轮 24 份都能由 Word 导出 PDF。[逐份结果](math-results.csv) 中 input 和 output 为正文 OMML 公式数量，matched 为同一位置上结构及文本均匹配的公式数量。开工前保留 59/101 个原生公式，按最终标准逐项匹配 41/101 个，修改后两项都为 101/101。缺失一个公式可能导致后续索引错位。

验收核对节点嵌套、参数顺序、文字、分式类型、运算符、定界符、重音、上下横线和部分边框属性。忽略文字片段拆分、颜色、字号等样式差异。上点的独立码位和组合码位按同一重音处理。未验证所有属性和像素位置，也不能推断所有手写公式都能往返。

从 Word 读取的多重积分等使用 `lr(...)` 保存运算范围。只有上下两项、间距明确为零且无定界符的向量按无横线分式写入，其他无定界符向量按多行公式写入。带圆括号的无横线分式优先生成 `binom`。边框线宽和内边距使用近似值。

## 矢量图形

`docx::export` 和 `docx::export_document` 共用绘图处理。独立曲线和可识别的绘图组按描边、变换及裁剪计算可见范围。直接定位在画布上的文字标签与图形一起导出。包含正文、超链接或表格等结构的容器继续逐项处理，避免把整段正文转成图片。

每个矢量图在 Word 中只占一个浮动对象。图片的主引用指向透明 PNG，`asvg:svgBlip` 扩展引用 SVG。PNG 默认每磅 2 像素，最长边限制为 4096 像素。页眉、页脚在各自的关系文件中登记两种资源。绘图中的文字标签可能以轮廓保留，需要编辑时请修改 Typst 源文件。

## 原生页眉、页码、超链接和脚注

| 功能 | 导出行为 | 当前边界 |
|---|---|---|
| 页眉页脚 | 生成 header 和 footer 部件，支持文字、位图和简单表格。连续相同的内容通过省略重复引用继承上一节 | 首页与奇偶页根据已排版页面和常用 context 条件识别。缺少对应页面时无法恢复未执行分支 |
| 页码 | 常见十进制页码与总页数写成 PAGE 和 NUMPAGES 域，保留缓存结果 | 复杂自定义计数器、罗马数字和任意计算表达式可能只保留显示文本 |
| 超链接 | HTTP、HTTPS、mailto 链接写入对应部件的关系文件。Typst 标签目标映射到 Word 书签，支持向前和向后跳转 | 任意坐标目标或无法解析的标签可能只保留文本。测试不访问外部网站 |
| 脚注 | 使用 footnotes.xml 与原生引用，保留文字格式和脚注内链接 | 跨页索引引用和条目，按脚注分隔线恢复续页内容。无法确定配对或续页边界时保留定位文字与原编号，并产生警告。长脚注的既有折行会写入手动换行 |

在安装桌面版 Word 的 Windows 上从 WSL 运行以下命令，指定尚未创建的目录。脚本用临时副本进行编辑，保留修改前后 DOCX 与 PDF。

```sh
bash tools/verify-native.sh target/native-check
```

- `tests/fixtures/native.typ` 生成两页文档。Word 修改页眉和页脚文字，删除第一条脚注并增加新脚注，插入分页、更新域、保存重开。验证三页均继承更新后的页眉，页脚依次显示 Sheet 1 of 3、Sheet 2 of 3 和 Sheet 3 of 3。检查脚注顺序、外链地址及内部链接跳转。
- `tests/fixtures/variants.typ` 生成三页文档，验证首页、偶数页、奇数页分别显示 Cover、Even、Odd 及对应页码。

公开集的 150 份工程中有 26 份生成页眉或页脚引用。4 份含 PAGE 域，2 份含 NUMPAGES 域。9 份共含 63 个超链接元素，可能包含同一链接的多个文字片段。7 份共生成 28 条原生脚注，其中 c-aatmay 包含 19 条。上述计数用于检查结构覆盖，不能等同于每个对象都经过交互编辑。

### 跨页脚注与特殊字符

`src/docx/native.rs` 在写出页面前收集整份文档的脚注位置，按引用顺序为条目分配 Word ID。当脚注跨页时，下一页从脚注分隔线之后恢复收集，避免把页眉或正文写进脚注。若引用在前页且两页的尺寸和页眉页脚兼容，导出器会让 Word 在同一节内安排脚注。分隔线缺失或条目不匹配时会给出警告。

```sh
bash tools/verify-notes.sh target/notes-check
```

脚本在 Windows Word 内打开 early-note 和 continued-note 两份样例，分别验证两页和三页的排版。修改脚注并保存重开，检查脚注数量、文字、链接数量和正文。还可以将反向验收生成的 docx 目录作为第二个参数，加入 c-aatmay 回归。仅传入本地转换生成的可信文件。

```sh
bash tools/verify-notes.sh target/notes-public-check target/reverse-run/docx
```

c-aatmay 的第 14 条脚注编号原先在 Typst 第 9 页末尾，正文引用和注释文字在第 10 页。Word 将该脚注移到引用所在的第 10 页，整份文档仍为 11 页。测试在 Word 内修改该脚注，重开后确认保留原链接、19 条脚注和未改动的正文。

正向转换将 Word 的 `w:softHyphen` 解析为 U+00AD，反向导出时写回原生 `w:softHyphen`。反向验收表中的 softHyphen 统计正文、页眉页脚及脚注 XML 内的 U+00AD 和 w:softHyphen 元素，zeroWidthSpace 统计 U+200B。XML 中记录的次数与 PDF 中抽取到的次数可能不同。样例 c-aatmay 的正文及脚注 XML 在 Word 编辑前后都保留 17 个软连字符及 2 个零宽空格。

## 复验

复用正向 Word 模式的 150 个已验收工程，需在有 Windows Word 的 WSL 下运行。先把 TYPST_MORE_FONT_PATHS 设为正向验收使用的字体目录。第一个参数指向正向验收输出中的 converted，第二个参数指向原始 Word 参考 PDF 缓存，第三个参数是新目录。

```sh
python3 tools/reverse.py target/corpus/run-本次编号/converted target/word target/reverse-run
python3 tools/reverse.py target/corpus/run-本次编号/converted target/word target/reverse-run --check-only --strict
```

第一条命令重新生成 DOCX，调用 Word 导出 PDF，检查 OOXML 并输出 results.csv 与 comparison.json。第二条命令只核对缓存和对照结果，在存在任何未通过样本时返回非零。正向工程的 main.pdf 只参与对照。两组验收沿用 tools/compare.py 的含重复词阈值。报告 csv 中的 typst 和 original_word 是两组结果，空值表示未取得原生 Word 参考。新增列 headerReference、footerReference、PAGE、NUMPAGES、hyperlink 和 footnoteReference 统计相应 XML 引用、域和链接。脚本检查脚注配对、页眉页脚引用、书签与链接关系。仅反向导出的受信样例允许普通网页或邮件超链接，原始文档筛选规则保持不变。其中 p 和 br 分别统计 document.xml 中的段落和换行，包含表格单元格及定位用空段。pStyle 统计显式样式引用。验收脚本检查每个引用对应的段落样式已定义，并核对标题级别。

| 对照 | 首轮 | 第二轮 | 最终 |
|---|---:|---:|---:|
| Typst PDF 与反向 DOCX 经 Word 导出的 PDF | 115/150 | 145/150 | 149/150 |
| 初始 Word PDF 与往返后 Word PDF | 96/126 | 124/126 | 126/126 |

全部 150 份重新生成的 DOCX 均成功打开并导出。另有两份中文样例共四页，两组对照均通过。原始公开集有 24 份缺少 Word 参考件，未计入第二组。第一组中 c-aatmay 未通过，改用原生软连字符后，Word PDF 中普通短横线数量从 38 个降到与 Typst 基准一致的 23 个，但提取文本中仍缺少 17 个软连字符及 2 个零宽空格。另有脚注编号所在页及部分词语位置偏差。反向 DOCX 的 XML 仍保留对应字符。字符和位置比较标准未调整。已有的 Typst 工程主要由本项目生成，结果不能推及任意手写 Typst 工程。

## 编辑验收

同一批 150 份工程启用段落合并后，15 份的段落数下降，合计从 1590 降到 1468，保留了 4 处显式换行。两组版面对照通过数保持不变。段落数用于排查变化，不能单独衡量编辑质量。

在安装了桌面版 Word 和 Calibri 的 Windows 上，从 WSL 执行以下命令，输出目录需尚未创建。

```sh
bash tools/verify-edit.sh target/edit-check
```

脚本将 `tests/fixtures/reflow.typ` 转换为 DOCX，在 Word 第一段开头插入文字，另存并重新打开。断言编辑前后均有两段、首段无手动换行、标记词 ReflowTarget 的行号增加。本次实测从第 4 行移到第 5 行。输出目录保留两份 DOCX 和对应的 PDF，便于人工检查。

### 原生样式验收

同一条 `bash tools/verify-edit.sh target/edit-check` 命令还会用 `tests/fixtures/styles.typ` 生成 `styles.docx`。脚本按 Word 内置样式编号选中正文和一级标题，修改字号与颜色，另存为 `restyled.docx`。重新打开后检查两处一级标题从 18 磅变为 16 磅，三段正文从 12 磅变为 11 磅，同时检查颜色、二级标题、局部强调色和粗体。两份 PDF 可用来比较修改前后的版面。

本轮 150 份公开样本中共检查 1039 个显式样式引用，其中 12 份文档含 22 个标题段落。两组版面对照仍为 149/150 和 126/126。样式编辑在上述专用样例上验证。

### 跨页编辑验收

`src/docx/flow.rs` 在所有页面收集完成后检查段落起止标签。用连续行估计行距，从续页首行和前页末行推算上下页边距。完整核对文字、手动换行位置和几何信息后，合并为一个 Word 段落。Word 据可用高度自行分页，编辑后换页的位置可能与 Typst 略有不同。

`bash tools/verify-edit.sh target/edit-check` 还会执行 `tools/word-cross-page.ps1`。使用 `tests/fixtures/cross-page.typ` 生成两页文档，测试以下三个状态，每次另存后重新打开，再检查全文和标记词。每份文件都必须只有一个段落和一个节，且无手动换行或分页符。

| 文件 | 操作 | MovingTarget 所在页 |
|---|---|---:|
| cross-page.docx | 初始导出 | 1 |
| expanded.docx | 段首插入三句文字 | 2 |
| restored.docx | 删除插入内容，恢复原文 | 1 |

150 份公开工程和两份中文回归样例未触发新的跨页合并规则。跨页效果用上述独立样例验证。Rust 测试另覆盖连续两段中文跨页、手动换行、保留后续段落、显式分页及页面尺寸变化。

脚本还将 Word 另存的 restored.docx 用 `--word-layout` 转回 Typst，再导出 DOCX，重复相同的编辑操作。往返样例的标记词仍按第 1、2、1 页移动。直接导出的三个状态均为两页，往返后的三个状态分别为两页、三页、两页。两条路径的行距有差异，验收检查文本和跨页移动，不要求每次换页的位置完全相同。
