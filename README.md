<div align="center">

<img src="desktop/icons/v2/128x128@2x.png" width="96" height="96" alt="1Question Logo" />

<h1>1Question</h1>

<p>
  <strong>独立的本地题库与智能组卷工作台</strong><br />
  <sub>Offline-first Local Question Bank &amp; Paper Assembly Workbench</sub>
</p>

<p>
  <img src="https://img.shields.io/badge/Rust-2021-orange?style=flat-square&logo=rust&logoColor=white" alt="Rust 2021" />
  <img src="https://img.shields.io/badge/Axum-0.8-black?style=flat-square" alt="Axum 0.8" />
  <img src="https://img.shields.io/badge/SQLite-Local-003B57?style=flat-square&logo=sqlite&logoColor=white" alt="SQLite Local" />
  <img src="https://img.shields.io/badge/React-19-4D6BFE?style=flat-square&logo=react&logoColor=white" alt="React 19" />
  <img src="https://img.shields.io/badge/Tauri-2-24C8DB?style=flat-square&logo=tauri&logoColor=white" alt="Tauri 2" />
  <img src="https://img.shields.io/badge/PdfCraft-0.20.0-4D6BFE?style=flat-square" alt="PdfCraft 0.20.0" />
  <img src="https://img.shields.io/badge/Offline-First-2EA043?style=flat-square" alt="Offline First" />
</p>

<p>
  <a href="#四大工作台入口">四大工作台入口</a> ·
  <a href="#架构与数据流">架构与数据流</a> ·
  <a href="#本地开发">本地开发</a> ·
  <a href="#导入真题与-1qpack">导入真题与 .1qpack</a> ·
  <a href="#测试与考纲参考">测试与考纲参考</a>
</p>

</div>

> [!IMPORTANT]
> **离线与隐私边界**：`1Question` 运行时由 **Rust、SQLite、React 和 PdfCraft** 组成，桌面窗口由 **Tauri** 启动。软件完全本地运行，**不连接其他应用，也不在端内登录或访问任何模型账户**。

---

## 四大工作台入口

<table>
  <tr>
    <td width="50%">
      <strong>考纲分布</strong><br />
      <sub>按官方考纲章节与考点层级查看题库覆盖度，追踪已标定与未标考纲题目分布。</sub>
    </td>
    <td width="50%">
      <strong>题库挑题</strong><br />
      <sub>按年份、卷别、题号与考纲标签检索与筛选本地真题，支持精细化单题挑选。</sub>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <strong>智能组卷</strong><br />
      <sub>依据组卷规格与考纲权重快速生成试卷，结合 PdfCraft 完成本地排版与输出。</sub>
    </td>
    <td width="50%">
      <strong>数据包管理</strong><br />
      <sub>拖入或选取 <code>.1qpack</code> 数据包，或直接扫描本机 QP/MS 文件夹完成入库与校验。</sub>
    </td>
  </tr>
</table>

---

## 架构与数据流

```mermaid
flowchart LR
  In1[".1qpack 数据包<br/>(离线生产 / 外部引用校验)"] --> Core["1Question 本地核心<br/>Rust + SQLite + PdfCraft 0.20.0"]
  In2["本机 QP / MS 文件夹<br/>(含 1Paper 导出结果)"] --> Core
  Core --> M1["考纲分布"]
  Core --> M2["题库挑题"]
  Core --> M3["智能组卷"]
  Core --> M4["数据包管理"]
```

---

## 本地开发

### 环境依赖

需要 **Node / npm**、**Rust** 及官方 **PdfCraft CLI 0.20.0**。启动前将环境变量 `STUDY_PDFCRAFT_BIN` 指向 PdfCraft 可执行文件：

```sh
export STUDY_PDFCRAFT_BIN=/path/to/pdfcraft
npm --prefix web ci
```

### 启动本地服务或桌面端

```sh
# 启动本地网页服务（默认绑定 http://127.0.0.1:4317）
./scripts/run-local.sh

# 或启动 Tauri 桌面窗口
./scripts/desktop-dev.sh
```

> [!NOTE]
> **数据目录说明**：默认数据目录为 `data/`，可通过 `STUDY_DATA_DIR` 指定。数据目录中的既有题库会继续使用原有 SQLite 文件，不会删除历史表。桌面包使用独立的应用标识（`local.1question.desktop`）与单独的数据目录。

---

## 导入真题与 .1qpack

- **`.1qpack` 数据包导入**：在「数据包管理」拖入或选取 `.1qpack`，核对新增与覆盖数量后确认导入。外部引用模式需要选择原件目录进行 **SHA-256** 匹配。
- **直接扫描本机文件夹**：直接扫描本机 QP/MS 文件夹（支持接收从 1Paper 导出的文件夹）。可识别的整题按年份、卷别建立索引，保留未标考纲状态，**不猜分值或答案**。
- **离线生产规范**：外部 AI 生产说明和调用示例见 [`tools/qpack_pipeline/AI_SOP.md`](tools/qpack_pipeline/AI_SOP.md)。端内不登录模型，也不访问其他应用。

---

## 测试与考纲参考

<details>
<summary><strong>测试、构建与完整回归（Tests &amp; Full Regression）</strong></summary>

```sh
# Rust 后端单元测试
cargo test --locked --manifest-path server/Cargo.toml

# 前端测试与构建（构建前自动校验设计令牌、格式与 Lint）
npm --prefix web test
npm --prefix web run build
```

完整回归测试：安装 `tools/qpack_pipeline/requirements.txt` 与 Poppler（`pdftotext`）后运行：

```sh
./scripts/test-all.sh
```

</details>

<details>
<summary><strong>参考考纲（Cambridge International Official Syllabuses）</strong></summary>

随软件提供的组卷规格参考以下 Cambridge International 官方考纲：

| 科目代码 | 适用考季 | 官方考纲 PDF |
| :---: | :---: | :--- |
| **9701** | 2025–2027 | [Chemistry 9701 Syllabus](https://www.cambridgeinternational.org/Images/664563-2025-2027-syllabus.pdf) |
| **9702** | 2025–2027 | [Physics 9702 Syllabus](https://www.cambridgeinternational.org/Images/664565-2025-2027-syllabus.pdf) |
| **9708** | 2026–2028 | [Economics 9708 Syllabus](https://www.cambridgeinternational.org/Images/697423-2026-2028-syllabus.pdf) |
| **9709** | 2026–2027 | [Mathematics 9709 Syllabus](https://www.cambridgeinternational.org/Images/697427-2026-2027-syllabus.pdf) |

</details>
