//! A composition gets one immutable print snapshot. Preview and every export use the same bytes.
use super::*;
use native_assembler::{Packet, FILENAMES};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::Path as FsPath;

const VERSION: &str = "layout-v3";
const COUNTS: &str = "page-counts.json";
const COMBINED_PDF: &str = "04_Combined_QP_MS.pdf";
static LOCKS: std::sync::LazyLock<[tokio::sync::Mutex<()>; 32]> =
    std::sync::LazyLock::new(|| std::array::from_fn(|_| tokio::sync::Mutex::new(())));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExportFormat {
    StudentPdf,
    MarkSchemePdf,
    CombinedPdf,
    Zip,
    Folder,
}

impl ExportFormat {
    pub(crate) fn parse(s: &str) -> Result<Self, ApiError> {
        match s {
            "student_pdf" => Ok(Self::StudentPdf),
            "mark_scheme_pdf" => Ok(Self::MarkSchemePdf),
            "combined_pdf" => Ok(Self::CombinedPdf),
            "zip" => Ok(Self::Zip),
            "folder" => Ok(Self::Folder),
            _ => Err(bad(
                "导出格式只支持学生试卷 PDF、评分标准 PDF、合订 PDF、ZIP 或文件夹",
            )),
        }
    }

    pub(crate) fn parse_download(s: &str) -> Result<Self, ApiError> {
        match Self::parse(s)? {
            Self::Folder => Err(bad(
                "直接下载只支持学生试卷 PDF、评分标准 PDF、合订 PDF 或 ZIP",
            )),
            other => Ok(other),
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::StudentPdf => "student_pdf",
            Self::MarkSchemePdf => "mark_scheme_pdf",
            Self::CombinedPdf => "combined_pdf",
            Self::Zip => "zip",
            Self::Folder => "folder",
        }
    }

    pub(crate) fn file_suffix(self) -> &'static str {
        match self {
            Self::StudentPdf => "student",
            Self::MarkSchemePdf => "mark-scheme",
            Self::CombinedPdf => "combined",
            Self::Zip | Self::Folder => "zip",
        }
    }

    pub(crate) fn content_type(self) -> &'static str {
        match self {
            Self::StudentPdf | Self::MarkSchemePdf | Self::CombinedPdf => "application/pdf",
            Self::Zip | Self::Folder => "application/zip",
        }
    }

    pub(crate) fn download_filename(self) -> &'static str {
        match self {
            Self::StudentPdf => "01_Student_Paper.pdf",
            Self::MarkSchemePdf => "02_Mark_Scheme.pdf",
            Self::CombinedPdf => "1Question_Combined_QP_MS.pdf",
            Self::Zip | Self::Folder => "1Question_Paper.zip",
        }
    }

    pub(crate) fn is_pdf(self) -> bool {
        matches!(
            self,
            Self::StudentPdf | Self::MarkSchemePdf | Self::CombinedPdf
        )
    }
}

pub(crate) async fn combine_pdfs(
    app: &App,
    first: &FsPath,
    second: &FsPath,
    out: &FsPath,
) -> Result<(), ApiError> {
    pdf_engine::run(
        app,
        &[
            "combine".into(),
            first.to_path_buf().into_os_string(),
            second.to_path_buf().into_os_string(),
            "--out".into(),
            out.to_path_buf().into_os_string(),
        ],
    )
    .await?;
    Ok(())
}

fn composition_id(id: &str) -> Result<String, ApiError> {
    uuid::Uuid::parse_str(id)
        .map_err(|_| bad("试卷标识无效"))
        .map(|v| v.to_string())
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PreviewDocument {
    #[default]
    Student,
    MarkScheme,
    Summary,
}
impl PreviewDocument {
    fn index(self) -> usize {
        match self {
            Self::Student => 0,
            Self::MarkScheme => 1,
            Self::Summary => 2,
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::Student => "student",
            Self::MarkScheme => "mark_scheme",
            Self::Summary => "summary",
        }
    }
    fn pdf_name(self) -> &'static str {
        FILENAMES[self.index()]
    }
    fn preview_name(self, page: u32) -> String {
        format!("{}-{page:04}.png", self.key())
    }
    fn parse(s: &str) -> Option<Self> {
        match s {
            "student" => Some(Self::Student),
            "mark_scheme" => Some(Self::MarkScheme),
            "summary" => Some(Self::Summary),
            _ => None,
        }
    }
}

// Pin snapshots until readers finish (including the render subprocess).
static PINS: std::sync::LazyLock<Mutex<std::collections::HashMap<PathBuf, usize>>> =
    std::sync::LazyLock::new(Default::default);
struct Pin(PathBuf);
impl Pin {
    fn new(p: PathBuf) -> Self {
        *PINS.lock().unwrap().entry(p.clone()).or_default() += 1;
        Self(p)
    }
}
impl std::ops::Deref for Pin {
    type Target = FsPath;
    fn deref(&self) -> &FsPath {
        &self.0
    }
}
impl Drop for Pin {
    fn drop(&mut self) {
        let mut pins = PINS.lock().unwrap();
        let n = pins.get_mut(&self.0).unwrap();
        *n -= 1;
        if *n == 0 {
            pins.remove(&self.0);
        }
    }
}
async fn snapshot(app: &App, id: &str) -> Result<Pin, ApiError> {
    let cache = app.data.join("renders").join("print").join(VERSION);
    let dst = cache.join(id);
    let pin = Pin::new(dst.clone());
    if dst.join(COUNTS).is_file() {
        return Ok(pin);
    }
    let mut h = DefaultHasher::new();
    dst.hash(&mut h);
    let _lock = LOCKS[h.finish() as usize % LOCKS.len()].lock().await;
    if dst.join(COUNTS).is_file() {
        return Ok(pin);
    }
    let plan_path = app.data.join("compositions").join(format!("{id}.json"));
    let raw = tokio::fs::read(plan_path)
        .await
        .map_err(|_| err(StatusCode::NOT_FOUND, "组卷记录不存在，请重新生成"))?;
    let plan = serde_json::from_slice(&raw).map_err(internal)?;
    let dir = tempfile::tempdir_in({
        tokio::fs::create_dir_all(&cache).await.map_err(internal)?;
        &cache
    })
    .map_err(internal)?;
    let packet = native_assembler::packet(app, &plan).await?;
    let mut counts = [0u32; FILENAMES.len()];
    for (i, (name, bytes)) in FILENAMES.into_iter().zip(packet.files).enumerate() {
        counts[i] = pdf_pages(&bytes)?;
        tokio::fs::write(dir.path().join(name), bytes)
            .await
            .map_err(internal)?;
    }
    tokio::fs::write(
        dir.path().join(COUNTS),
        serde_json::to_vec(&counts).map_err(internal)?,
    )
    .await
    .map_err(internal)?;
    tokio::fs::rename(dir.path(), &dst)
        .await
        .map_err(internal)?;
    {
        let pins = PINS.lock().unwrap();
        history::trim(&cache, true, 64, |p| pins.contains_key(p)).map_err(internal)?;
    }
    Ok(pin)
}

async fn page_count(dir: &FsPath, document: PreviewDocument) -> Result<u32, ApiError> {
    let data = tokio::fs::read(dir.join(COUNTS)).await.map_err(internal)?;
    let counts: [u32; FILENAMES.len()] = serde_json::from_slice(&data).map_err(internal)?;
    Ok(counts[document.index()])
}

async fn render_page(
    app: &App,
    dir: &FsPath,
    document: PreviewDocument,
    page: u32,
) -> Result<PathBuf, ApiError> {
    let out = dir.join(document.preview_name(page));
    if out.is_file() {
        return Ok(out);
    }
    let mut h = DefaultHasher::new();
    out.hash(&mut h);
    let _lock = LOCKS[h.finish() as usize % LOCKS.len()].lock().await;
    if out.is_file() {
        return Ok(out);
    }
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let _slot = SLOTS.acquire().await.map_err(internal)?;
    let staging = tempfile::tempdir_in(dir).map_err(internal)?;
    let tmp = staging.path().join("preview.png");
    pdf_engine::run(
        app,
        &[
            "render".into(),
            dir.join(document.pdf_name()).into_os_string(),
            "--page".into(),
            page.to_string().into(),
            "--dpi".into(),
            "120".into(),
            "--out".into(),
            tmp.clone().into_os_string(),
        ],
    )
    .await?;
    tokio::fs::rename(tmp, &out).await.map_err(internal)?;
    Ok(out)
}

#[derive(Deserialize, Default)]
pub struct PreviewOptions {
    pages: Option<Vec<u32>>,
    all: Option<bool>,
    #[serde(default)]
    document: PreviewDocument,
}
pub async fn render_preview(
    State(app): State<App>,
    Path(id): Path<String>,
    input: Option<Json<PreviewOptions>>,
) -> Result<Json<Value>, ApiError> {
    let id = composition_id(&id)?;
    let req = input.map(|Json(v)| v).unwrap_or_default();
    if req.all == Some(true) && req.pages.is_some() {
        return Err(bad("请在全部页面与指定页码之间选择一种"));
    }
    let dir = snapshot(&app, &id).await?;
    let total = page_count(&dir, req.document).await?;
    let wanted = if req.all == Some(true) {
        (1..=total).collect()
    } else {
        req.pages.unwrap_or_else(|| (1..=total.min(3)).collect())
    };
    if wanted.is_empty()
        || wanted.iter().any(|n| *n == 0 || *n > total)
        || wanted
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len()
            != wanted.len()
    {
        return Err(bad(format!("页码必须在 1–{total} 之间且不能重复")));
    }
    let mut pages = Vec::new();
    for n in wanted {
        render_page(&app, &dir, req.document, n).await?;
        pages.push(json!({"page":n,"url":format!("/api/compositions/{id}/render-preview/{}/{n}", req.document.key())}));
    }
    Ok(Json(
        json!({"document":req.document.key(),"totalPages":total,"pages":pages}),
    ))
}

pub async fn preview_image(
    State(app): State<App>,
    Path((id, page)): Path<(String, u32)>,
) -> Result<Response, ApiError> {
    preview_image_for(&app, id, PreviewDocument::Student, page).await
}

pub async fn preview_document_image(
    State(app): State<App>,
    Path((id, document, page)): Path<(String, String, u32)>,
) -> Result<Response, ApiError> {
    let document = PreviewDocument::parse(&document)
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "预览文档不存在"))?;
    preview_image_for(&app, id, document, page).await
}

async fn preview_image_for(
    app: &App,
    id: String,
    document: PreviewDocument,
    page: u32,
) -> Result<Response, ApiError> {
    let id = composition_id(&id)?;
    let dir = app
        .data
        .join("renders")
        .join("print")
        .join(VERSION)
        .join(id);
    let _pin = Pin::new(dir.clone());
    if !dir.join(COUNTS).is_file() || page == 0 || page > page_count(&dir, document).await? {
        return Err(err(StatusCode::NOT_FOUND, "预览页不存在"));
    }
    let bytes = tokio::fs::read(dir.join(document.preview_name(page)))
        .await
        .map_err(|_| err(StatusCode::NOT_FOUND, "预览页尚未渲染"))?;
    Ok((
        [
            ("content-type", "image/png"),
            ("cache-control", "private, max-age=3600"),
        ],
        bytes,
    )
        .into_response())
}

async fn read_packet(dir: &FsPath) -> Result<Packet, ApiError> {
    let mut out = [vec![], vec![], vec![]];
    for (i, n) in FILENAMES.into_iter().enumerate() {
        out[i] = tokio::fs::read(dir.join(n)).await.map_err(internal)?;
    }
    Ok(Packet { files: out })
}

async fn combined_pdf(app: &App, dir: &FsPath) -> Result<PathBuf, ApiError> {
    let out = dir.join(COMBINED_PDF);
    if out.is_file() {
        return Ok(out);
    }
    let mut h = DefaultHasher::new();
    out.hash(&mut h);
    let _lock = LOCKS[h.finish() as usize % LOCKS.len()].lock().await;
    if out.is_file() {
        return Ok(out);
    }
    let staging = tempfile::tempdir_in(dir).map_err(internal)?;
    let tmp = staging.path().join("combined.pdf");
    combine_pdfs(app, &dir.join(FILENAMES[0]), &dir.join(FILENAMES[1]), &tmp).await?;
    tokio::fs::rename(tmp, &out).await.map_err(internal)?;
    Ok(out)
}

async fn pdf_bytes_for(
    app: &App,
    dir: &FsPath,
    format: ExportFormat,
) -> Result<Vec<u8>, ApiError> {
    let path = match format {
        ExportFormat::StudentPdf => dir.join(FILENAMES[0]),
        ExportFormat::MarkSchemePdf => dir.join(FILENAMES[1]),
        ExportFormat::CombinedPdf => combined_pdf(app, dir).await?,
        ExportFormat::Zip | ExportFormat::Folder => unreachable!(),
    };
    tokio::fs::read(path).await.map_err(internal)
}

pub async fn download(
    State(app): State<App>,
    Path(id): Path<String>,
    Query(query): Query<ExportOptions>,
) -> Result<Response, ApiError> {
    let id = composition_id(&id)?;
    let format = ExportFormat::parse_download(query.format.as_deref().unwrap_or("zip"))?;
    let dir = snapshot(&app, &id).await?;
    let bytes = if format.is_pdf() {
        pdf_bytes_for(&app, &dir, format).await?
    } else {
        let packet = read_packet(&dir).await?;
        tokio::task::spawn_blocking(move || packet.zip())
            .await
            .map_err(internal)??
    };
    Ok((
        [
            ("content-type", format.content_type().to_string()),
            (
                "content-disposition",
                format!("attachment; filename={}", format.download_filename()),
            ),
        ],
        bytes,
    )
        .into_response())
}

#[derive(Deserialize, Default)]
pub struct ExportOptions {
    format: Option<String>,
}
pub async fn save_export(
    State(app): State<App>,
    Path(id): Path<String>,
    input: Option<Json<ExportOptions>>,
) -> Result<Json<Value>, ApiError> {
    let composition = composition_id(&id)?;
    let format_raw = input
        .and_then(|Json(v)| v.format)
        .unwrap_or_else(|| "zip".into());
    let format = ExportFormat::parse(&format_raw)?;
    let dir = snapshot(&app, &composition).await?;
    let id = uuid::Uuid::new_v4().to_string();
    let root = app.data.join("exports");
    tokio::fs::create_dir_all(&root).await.map_err(internal)?;
    let temp = tempfile::tempdir_in(&root).map_err(internal)?;
    if format.is_pdf() {
        let pdf_path = root.join(format!("{id}-{}.pdf", format.file_suffix()));
        let bytes = pdf_bytes_for(&app, &dir, format).await?;
        let result = async {
            let staged = temp.path().join("paper.pdf");
            tokio::fs::write(&staged, bytes).await.map_err(internal)?;
            tokio::fs::rename(&staged, &pdf_path)
                .await
                .map_err(internal)?;
            app.db
                .lock()
                .unwrap()
                .execute(
                    "INSERT INTO exports(id,path,created_at) VALUES(?1,?2,?3)",
                    params![id, pdf_path.to_string_lossy(), now()],
                )
                .map_err(internal)?;
            Ok::<(), ApiError>(())
        }
        .await;
        if let Err(e) = result {
            let _ = tokio::fs::remove_file(&pdf_path).await;
            return Err(e);
        }
        return Ok(Json(json!({
            "id": id,
            "url": format!("/api/exports/{id}"),
            "path": pdf_path,
            "format": format.as_str(),
        })));
    }
    let zip = root.join(format!("{id}.zip"));
    let folder = root.join(format!("{id}-paper"));
    let packet = read_packet(&dir).await?;
    if format == ExportFormat::Folder {
        let stage = temp.path().join("folder");
        tokio::fs::create_dir(&stage).await.map_err(internal)?;
        for (name, bytes) in FILENAMES.into_iter().zip(&packet.files) {
            tokio::fs::write(stage.join(name), bytes)
                .await
                .map_err(internal)?;
        }
        tokio::fs::write(stage.join(".composition-id"), &composition)
            .await
            .map_err(internal)?;
        tokio::fs::rename(&stage, &folder).await.map_err(internal)?;
    }
    let result = async {
        let bytes = tokio::task::spawn_blocking(move || packet.zip())
            .await
            .map_err(internal)??;
        tokio::fs::write(temp.path().join("paper.zip"), bytes)
            .await
            .map_err(internal)?;
        tokio::fs::rename(temp.path().join("paper.zip"), &zip)
            .await
            .map_err(internal)?;
        app.db
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO exports(id,path,created_at) VALUES(?1,?2,?3)",
                params![id, zip.to_string_lossy(), now()],
            )
            .map_err(internal)?;
        Ok::<(), ApiError>(())
    }
    .await;
    if let Err(e) = result {
        let _ = tokio::fs::remove_file(&zip).await;
        if format == ExportFormat::Folder {
            let _ = tokio::fs::remove_dir_all(&folder).await;
        }
        return Err(e);
    }
    Ok(Json(json!({
        "id": id,
        "url": format!("/api/exports/{id}"),
        "path": if format == ExportFormat::Folder { folder } else { zip },
        "format": format.as_str(),
    })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenOptions {
    export_id: String,
}
pub async fn open_folder(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(input): Json<OpenOptions>,
) -> Result<Json<Value>, ApiError> {
    let composition = composition_id(&id)?;
    let export = composition_id(&input.export_id)?;
    let root = app.data.join("exports");
    let folder = root.join(format!("{export}-paper"));
    let canonical = tokio::fs::canonicalize(&folder)
        .await
        .map_err(|_| err(StatusCode::NOT_FOUND, "导出目录不存在"))?;
    let root = tokio::fs::canonicalize(root).await.map_err(internal)?;
    let belongs = canonical.parent() == Some(root.as_path())
        && canonical.file_name() == folder.file_name()
        && tokio::fs::read_to_string(canonical.join(".composition-id"))
            .await
            .is_ok_and(|v| v == composition);
    if !belongs {
        return Err(err(StatusCode::NOT_FOUND, "该组卷没有对应的导出目录"));
    }
    #[cfg(target_os = "macos")]
    let mut command = tokio::process::Command::new("/usr/bin/open");
    #[cfg(target_os = "windows")]
    let mut command = tokio::process::Command::new("explorer.exe");
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut command = tokio::process::Command::new("xdg-open");
    command.arg(&canonical).spawn().map_err(internal)?;
    Ok(Json(json!({"path":canonical,"opened":true})))
}

fn pdf_pages(bytes: &[u8]) -> Result<u32, ApiError> {
    let n = lopdf::Document::load_mem(bytes)
        .map_err(internal)?
        .get_pages()
        .len();
    u32::try_from(n)
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| bad("PDF 没有可显示页面"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_generated_pdf_bytes_and_rejects_non_pdf() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("test.pdf");
        let app = App {
            db: Arc::new(Mutex::new(Connection::open_in_memory().unwrap())),
            data: dir.path().into(),
            root: dir.path().into(),
        };
        pdf_document::write_text_pdf(&app, &p, "Count", &[vec![], vec![]]).unwrap();
        assert_eq!(pdf_pages(&std::fs::read(p).unwrap()).unwrap(), 2);
        assert!(pdf_pages(b"invalid").is_err());
    }
}
