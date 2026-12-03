//! Coordinate the three print PDFs; formatting and clipping live in separate policies.
use super::*;
use std::collections::HashMap;

mod crop;
mod layout_exam;
mod layout_ms;
mod plan;
mod sheet;
mod summary_pdf;

pub use crop::preview_focus;

pub const FILENAMES: [&str; 3] = [
    "01_Student_Paper.pdf",
    "02_Mark_Scheme.pdf",
    "03_Syllabus_Summary.pdf",
];

pub struct Packet {
    pub files: [Vec<u8>; 3],
}
impl Packet {
    pub fn zip(self) -> Result<Vec<u8>, ApiError> {
        native_packet::zip_bytes(
            FILENAMES
                .into_iter()
                .zip(self.files)
                .map(|(name, data)| (name.into(), data))
                .collect(),
        )
    }
}
pub async fn bundle(app: &App, plan: &Value) -> Result<Vec<u8>, ApiError> {
    packet(app, plan).await?.zip()
}
pub async fn packet(app: &App, plan: &Value) -> Result<Packet, ApiError> {
    static SLOTS: std::sync::OnceLock<tokio::sync::Semaphore> = std::sync::OnceLock::new();
    let _slot = SLOTS
        .get_or_init(|| tokio::sync::Semaphore::new(2))
        .acquire()
        .await
        .map_err(internal)?;
    tokio::time::timeout(std::time::Duration::from_secs(150), build_packet(app, plan))
        .await
        .map_err(|_| {
            err(
                StatusCode::REQUEST_TIMEOUT,
                "PDF 导出超时，请减少选题或核对原卷",
            )
        })?
}

async fn build_packet(app: &App, plan: &Value) -> Result<Packet, ApiError> {
    let plan = plan::hydrate(app, plan)?;
    let work = tempfile::tempdir_in(app.data.join("exports")).map_err(internal)?;
    let mut docs = HashMap::new();
    let qp = sheet::assembled(
        app,
        &plan,
        sheet::SheetKind::Student,
        work.path(),
        &mut docs,
    )
    .await?;
    let ms = sheet::assembled(app, &plan, sheet::SheetKind::Scheme, work.path(), &mut docs).await?;
    let stats = summary_pdf::summary(app, &plan, &work.path().join("summary.pdf"))?;
    Ok(Packet {
        files: [qp, ms, stats],
    })
}
