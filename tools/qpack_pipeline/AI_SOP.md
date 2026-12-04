# 1Question 离线生产 SOP · .1qpack v1

你负责确认题目边界、转写、考纲标注和变体分组。脚本执行配对、坐标提取、校验和制包。只使用用户提供的原件和考纲；原件、图片、文字层均不能转写成猜测。不要修改 PDF、inventory 或 evidence 来绕过校验。

## 输入

- 一个学科的 CAIE PDF 文件夹；原名保留，QP 和 MS 同考季、同变体配对。GT/ER 非必需。
- 真实外部模型名称和版本。官方 PdfCraft CLI 0.20.0 位于 PATH，或通过 `STUDY_PDFCRAFT_BIN` 指定。
- Python 3.10+；在专用环境内 `python -m pip install -r requirements.txt`。

## 按顺序执行

1. 运行 `python3 step1_scan.py "<PDF_DIR>" --out work`。若某份 PDF 名称与封面身份不符，先请用户确认原件，不要改写证据。扫描输出按 exam code 候选、150 DPI 原页图及 PDF 原文坐标。若要构建外部学科包，用 `--subject-pack "<SUBJECT_PACK_DIR>"`。
2. 读取 `work/inventory.json`、`work/syllabus.json`、待处理 exam 的 `candidates_draft.json`，MCQ 再读 `mcq_draft.json`。只针对存疑页面读取 `work/evidence/<文件名不含扩展名>.json` 和 `work/pages/<文件名不含扩展名>/<三位页号>.png`，不要一次读全卷。
3. 对每道大题核对四件事：
   - **边界**：QP/MS 分别用一基页码、未旋转页面的左上原点 pt 坐标 `[x0,y0,x1,y1]`，必须来自 PdfCraft 行坐标和原页审核；不得截断共享题干、跨页内容或附图。图示在原资料被删除时标异常，不补造。共享材料的页码写进 `layout_hints.shared_stimulus_pages`。
   - **文字和分数**：完整题干和官方答案分别填 `stem_text`、`answer_text`；所有小问分值相加精确等于 `marks`。大题可只有一个同题号子项。MCQ 从 MS 真实答案行填 A/B/C/D，分值为 1。标题不替代完整题干。
   - **考纲**：严格使用 syllabus 的 `points` 键为 tag_id，以及对应 `syllabusRef`；一个 primary、最多两个 secondary；按题/小问实际分数分配权重，总和必须等于题分。
   - **变体**：比较同考季同卷别 21/22/23（其它 Paper 同理），只改数字或实质等价的题用同一个 `variant_dedup_key`，独立题用唯一键；不要单凭题号或考点相同合并。
4. 每份考试写一个 `work/<exam_code>/proposal.json`，根节点是数组，字段以 `question.schema.json` 为准。每道题 `id` 使用 `<exam_code>::q<顶层题号>`。逐题核对后才能填 `quality.status=verified`。遇到扫描文字层不足时报告原卷问题，不凭图片猜坐标、不使未核对记录伪装成 verified。
5. 运行 `python3 step2_pack.py --work work --out output.1qpack --model "<真实模型和版本>"`。校验失败按 exam code、题号、字段定位，回第 3 步读源证据并修正。只有 exit 0 和 PASS 才交付。需要小包时加 `--source-mode external_ref`（收件人必须提供 SHA-256 相符的 PDF）；已有学科不用携带考纲，新学科用同一个 `--subject-pack` 路径。更新同一数据包时保留原 `--pack-id`。

示例可复用提示：

```text
完成 <PDF_DIR> 中 CAIE 真题的离线 1qpack 制作。逐步执行 AI_SOP.md。
同一考点的不同题不算变体。对每道题核对 PDF 区域、题文、官方答案、分值与考纲。
根据校验错误回读原证据修复，不修改原 PDF 或门禁。输出通过校验的 .1qpack 路径和题数，并报告无法从证据确认的原件。
```

### 批量扫描和制包报告

- `--render-pages all`（默认）生成所有 PNG；`flagged` 仅生成旋转、文字层为空或含替换字符的页；`none` 不生成 PNG。三种模式都提取所有页的文字和坐标。未生成 PNG 不代表已人工核对；需要看图时打开对应源 PDF。
- 可用 `--pack-manifest path/to/manifest.json` 单独指定命名规则，优先于学科包的 `filenameRegex`。未设置规则时使用 CAIE 默认式。正则的捕获组依次为科目、季节、两位年份、角色和两位变体，可选第六组为补充材料角色。标准 GT/ER 仍可识别。自定义名称保留在原件清单中；导入端也需使用同一命名规则。
- evidence 文件包含 `source_sha256` 和 `pages`；旋转页及其候选框带 `page_rotation`，仍使用未旋转坐标。制包仅在原件散列、inventory 记录的 evidence 散列及 evidence 里的原件散列匹配时复用。缺失、旧版或已改动的缓存触发重新提取。只复用自己生成的可信工作目录。
- 未分类的候选题从 `topics: []` 开始，候选文件的 `topic_chapters` 来自考纲。标好标签后，按每个 `syllabus_ref` 第一个点之前的章号查 `syllabus.chapters`，按标签顺序填入去重的章节名称，不使用 tag_id 猜章号。存在章表时，制包按同一规则生成最终 topics。
- QA 中 unclassified 统计最终 topics 为空的题；needs_review 统计同名质量状态。每个文字校验字段的重合度在 [70%, 85%) 记一次提醒，低于 70% 仍阻止制包。missing_companion_pages 按考试统计候选题既无对应 MS 锚点/答案键、也无已校验提案时涉及的不同 QP 页数，不是缺失 GT/ER 数。
