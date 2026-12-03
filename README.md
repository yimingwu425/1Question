# 1Question

独立的本地题库与组卷工作台。提供考纲分布、题库挑题、智能组卷与数据包管理四个入口。运行时由 Rust、SQLite、React 和 PdfCraft 组成；桌面窗口由 Tauri 启动。软件不连接其他应用或模型账户。

## 本地开发

需要 Node/npm、Rust 及官方 PdfCraft CLI 0.20.0。将 `STUDY_PDFCRAFT_BIN` 指向 PdfCraft 可执行文件，然后：

```sh
npm --prefix web ci
./scripts/run-local.sh
# 或启动桌面窗口
./scripts/desktop-dev.sh
```

网页服务默认绑定 `127.0.0.1:4317`。默认数据目录为 `data/`，可通过 `STUDY_DATA_DIR` 指定。数据目录中的既有题库会继续使用原有 SQLite 文件；不会删除历史表。桌面包使用独立的应用标识和数据目录。

```sh
cargo test --locked --manifest-path server/Cargo.toml
npm --prefix web test
npm --prefix web run build
```

## 导入真题与 .1qpack

- 在「数据包管理」拖入或选取 .1qpack，核对新增/覆盖数量后确认导入。外部引用模式需要选择原件目录进行 SHA-256 匹配。
- 也可直接扫描本机 QP/MS 文件夹。可识别的整题按年份、卷别建立索引，保留未标考纲状态，不猜分值或答案。
- 外部 AI 生产说明和调用示例见 [离线生产 SOP](tools/qpack_pipeline/AI_SOP.md)。端内不登录模型，也不访问其他应用。
- 完整回归：安装 tools/qpack_pipeline/requirements.txt 和 Poppler（pdftotext）后运行 ./scripts/test-all.sh。

随软件提供的组卷规格参考 Cambridge International 官方
[9701](https://www.cambridgeinternational.org/Images/664563-2025-2027-syllabus.pdf)、
[9702](https://www.cambridgeinternational.org/Images/664565-2025-2027-syllabus.pdf)、
[9708](https://www.cambridgeinternational.org/Images/697423-2026-2028-syllabus.pdf) 和
[9709](https://www.cambridgeinternational.org/Images/697427-2026-2027-syllabus.pdf) 考纲。
