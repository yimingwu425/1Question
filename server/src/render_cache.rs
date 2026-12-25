//! Immutable per-import pages. Background speculation is bounded and never recursive.
use super::*;
use std::{
    collections::hash_map::DefaultHasher,
    fs,
    hash::{Hash, Hasher},
    sync::{Arc, LazyLock},
};
use tokio::sync::{Mutex as AsyncMutex, Semaphore};
const VERSION: &str = "pdfcraft-0.20.0-192";
static STRIPES: LazyLock<Vec<AsyncMutex<()>>> =
    LazyLock::new(|| (0..64).map(|_| AsyncMutex::new(())).collect());
static RENDER: Semaphore = Semaphore::const_new(3);
static PREFETCH: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(1)));
pub fn init(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS rendered_pages(file_id TEXT NOT NULL,page INTEGER NOT NULL,version TEXT NOT NULL,size INTEGER NOT NULL,etag TEXT NOT NULL,touched INTEGER NOT NULL,PRIMARY KEY(file_id,page));
 CREATE INDEX IF NOT EXISTS rendered_lru ON rendered_pages(touched);
 CREATE TABLE IF NOT EXISTS rendered_regions(key TEXT PRIMARY KEY,size INTEGER NOT NULL,etag TEXT NOT NULL,touched INTEGER NOT NULL);
 CREATE INDEX IF NOT EXISTS rendered_regions_lru ON rendered_regions(touched);
 CREATE TABLE IF NOT EXISTS question_focus(question_id TEXT PRIMARY KEY,version TEXT NOT NULL,geometry TEXT NOT NULL);")
}
fn cap() -> u64 {
    std::env::var("STUDY_RENDER_CACHE_BYTES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(2 * 1024 * 1024 * 1024)
}
fn path(app: &App, id: &str, page: u32) -> PathBuf {
    app.data
        .join("renders/cache")
        .join(id)
        .join(format!("{page}_192.png"))
}
fn now_ns() -> i64 {
    chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
}
fn matches(h: &HeaderMap, tag: &str) -> bool {
    h.get("if-none-match")
        .and_then(|x| x.to_str().ok())
        .is_some_and(|s| {
            s.split(',')
                .any(|v| v.trim() == "*" || v.trim().trim_start_matches("W/") == tag)
        })
}
fn response(h: &HeaderMap, tag: &str, bytes: Vec<u8>) -> Response {
    let status = if matches(h, tag) {
        StatusCode::NOT_MODIFIED
    } else {
        StatusCode::OK
    };
    (
        status,
        [
            ("content-type", "image/png"),
            ("cache-control", "private, max-age=31536000, immutable"),
            ("etag", tag),
        ],
        if status == StatusCode::NOT_MODIFIED {
            vec![]
        } else {
            bytes
        },
    )
        .into_response()
}
async fn cached(
    app: &App,
    id: &str,
    page: u32,
    h: &HeaderMap,
    warm: bool,
) -> Result<Option<Response>, ApiError> {
    let dest = path(app, id, page);
    let meta = {
        let db = app.db.lock().unwrap();
        db.query_row(
            "SELECT etag,size,touched FROM rendered_pages WHERE file_id=?1 AND page=?2 AND version=?3",
            params![id, page, VERSION],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, u64>(1)?, r.get::<_, i64>(2)?)),
        )
        .optional()
        .map_err(internal)?
    };
    let Some((tag, size, touched)) = meta else {
        return Ok(None);
    };
    let Ok(fs_meta) = tokio::fs::metadata(&dest).await else {
        return Ok(None);
    };
    if fs_meta.len() != size {
        return Ok(None);
    }
    let bytes = if matches(h, &tag) {
        vec![]
    } else {
        match tokio::fs::read(&dest).await {
            Ok(b) => b,
            Err(_) => return Ok(None),
        }
    };
    let now = now_ns();
    if !warm && now.saturating_sub(touched) > 60_000_000_000 {
        let db = app.db.lock().unwrap();
        let _ = db.execute(
            "UPDATE rendered_pages SET touched=?1 WHERE file_id=?2 AND page=?3",
            params![now, id, page],
        );
    }
    Ok(Some(response(h, &tag, bytes)))
}
fn trim(app: &App, db: &Connection, limit: u64) -> Result<(), ApiError> {
    let mut total: u64 = db
        .query_row(
            "SELECT COALESCE(SUM(size),0) FROM rendered_pages",
            [],
            |r| r.get(0),
        )
        .map_err(internal)?;
    while total > limit {
        let (id,page,size):(String,u32,u64)=db.query_row("SELECT file_id,page,size FROM rendered_pages ORDER BY touched,file_id,page LIMIT 1",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(internal)?;
        uuid::Uuid::parse_str(&id).map_err(internal)?;
        if let Err(e) = fs::remove_file(path(app, &id, page)) {
            if e.kind() != std::io::ErrorKind::NotFound {
                return Err(internal(e));
            }
        }
        db.execute(
            "DELETE FROM rendered_pages WHERE file_id=?1 AND page=?2",
            params![id, page],
        )
        .map_err(internal)?;
        total = total.saturating_sub(size)
    }
    Ok(())
}
pub async fn fetch(app: &App, id: &str, page: u32, h: &HeaderMap) -> Result<Response, ApiError> {
    fetch_inner(app, id, page, h, false).await
}
async fn fetch_inner(
    app: &App,
    id: &str,
    page: u32,
    h: &HeaderMap,
    warm: bool,
) -> Result<Response, ApiError> {
    if !(1..=500).contains(&page) {
        return Err(bad("页码必须在 1–500 之间"));
    }
    let pdf = pdf_engine::source(app, id)?;
    if let Some(r) = cached(app, id, page, h, warm).await? {
        return Ok(r);
    }
    let mut hasher = DefaultHasher::new();
    (pdf.clone(), page).hash(&mut hasher);
    let _lock = STRIPES[hasher.finish() as usize % STRIPES.len()]
        .lock()
        .await;
    if let Some(r) = cached(app, id, page, h, warm).await? {
        return Ok(r);
    }
    let _permit = RENDER.acquire().await.map_err(internal)?;
    let dest = path(app, id, page);
    let dir = dest.parent().unwrap();
    fs::create_dir_all(dir).map_err(internal)?;
    let staging = tempfile::tempdir_in(dir).map_err(internal)?;
    let tmp = staging.path().join("page.png");
    // Adopt legacy flat page files on demand, without touching source PDFs.
    let legacy = app
        .data
        .join("renders")
        .join(format!("{id}-{page}-pdfcraft-0.20.0-192dpi.png"));
    if legacy.is_file() {
        fs::copy(&legacy, &tmp).map_err(internal)?;
    } else {
        pdf_engine::run(
            app,
            &[
                "render".into(),
                pdf.into_os_string(),
                "--page".into(),
                page.to_string().into(),
                "--dpi".into(),
                "192".into(),
                "--out".into(),
                tmp.clone().into_os_string(),
            ],
        )
        .await?;
    }
    let bytes = fs::read(&tmp).map_err(internal)?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(internal("渲染结果不是 PNG"));
    }
    let tag = format!("\"{:x}\"", Sha256::digest(&bytes));
    let size = bytes.len() as u64;
    {
        let db = app.db.lock().unwrap();
        if size <= cap() {
            fs::rename(&tmp, &dest).map_err(internal)?;
            db.execute(
                "INSERT OR REPLACE INTO rendered_pages VALUES(?1,?2,?3,?4,?5,?6)",
                params![
                    id,
                    page,
                    VERSION,
                    size,
                    tag,
                    if warm { now_ns() / 2 } else { now_ns() }
                ],
            )
            .map_err(internal)?;
            let _ = fs::remove_file(legacy);
        }
        trim(app, &db, cap())?;
    }
    Ok(response(h, &tag, bytes))
}
pub async fn http(
    State(app): State<App>,
    Path((id, page)): Path<(String, u32)>,
    h: HeaderMap,
) -> Result<Response, ApiError> {
    let r = fetch(&app, &id, page, &h).await?;
    if let Ok(permit) = PREFETCH.clone().try_acquire_owned() {
        tokio::spawn(async move {
            let _permit = permit;
            let n = get_import(&app, &id)
                .ok()
                .and_then(|v| v["pages"].as_u64())
                .unwrap_or(0);
            let mut headers = HeaderMap::new();
            headers.insert("if-none-match", "*".parse().unwrap());
            for p in [page.saturating_sub(1), page + 1] {
                if p > 0 && u64::from(p) <= n {
                    let _ = fetch_inner(&app, &id, p, &headers, true).await;
                }
            }
        });
    }
    Ok(r)
}

/// QPack regions use unrotated PDF coordinates. Render that exact clipping box, not a client-side
/// crop of the potentially rotated full page. Geometry, page and source are loaded from the bank.
pub async fn region(
    State(app): State<App>,
    Path((id, role, index)): Path<(String, String, usize)>,
    h: HeaderMap,
) -> Result<Response, ApiError> {
    let q = get_question(&app, &id)?;
    let (file_field, regions_field) = match role.as_str() {
        "qp" => ("qp_file_id", "qp_regions"),
        "ms" => ("ms_file_id", "ms_regions"),
        _ => return Err(bad("来源类型必须为 qp 或 ms")),
    };
    let file = q[file_field]
        .as_str()
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "原 PDF 尚未关联"))?;
    let value = q[regions_field]
        .as_array()
        .and_then(|regions| regions.get(index))
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "原卷裁切区域不存在"))?;
    let page = value["page"]
        .as_u64()
        .filter(|p| (1..=500).contains(p))
        .ok_or_else(|| bad("原卷区域页码无效"))? as usize;
    let bbox = pdf_document::Rect::from(&value["bbox"])?;
    let display_rotation = value["page_rotation"].as_i64();
    if display_rotation.is_some_and(|r| ![0, 90, 180, 270].contains(&r)) {
        return Err(bad("题库页面旋转角度无效"));
    }
    let pdf = pdf_engine::source(&app, file)?;
    let key = format!(
        "{:x}",
        Sha256::digest(format!(
            "{}:{file}:{page}:{}:{display_rotation:?}",
            pdf_document::RENDER_VERSION,
            bbox.value()
        ))
    );
    if let Some(hit) = cached_region(&app, &key, &h).await? {
        return Ok(hit);
    }
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    let _lock = STRIPES[hasher.finish() as usize % STRIPES.len()]
        .lock()
        .await;
    if let Some(hit) = cached_region(&app, &key, &h).await? {
        return Ok(hit);
    }
    let _permit = RENDER.acquire().await.map_err(internal)?;
    let dir = app.data.join("renders/regions");
    fs::create_dir_all(&dir).map_err(internal)?;
    let staging = tempfile::tempdir_in(&dir).map_err(internal)?;
    let rendered = pdf_document::render_preview_region(
        &app,
        &pdf,
        page,
        bbox,
        staging.path(),
        display_rotation,
    )
    .await?;
    let hash = rendered["image_sha256"]
        .as_str()
        .ok_or_else(|| internal("区域渲染缺少指纹"))?;
    let tmp = staging.path().join(format!("{hash}.png"));
    let bytes = fs::read(&tmp).map_err(internal)?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(internal("区域渲染结果不是 PNG"));
    }
    let etag = format!("\"{hash}\"");
    let size = bytes.len() as u64;
    let limit = region_cap();
    if size <= limit {
        let db = app.db.lock().unwrap();
        fs::rename(&tmp, region_path(&app, &key)).map_err(internal)?;
        db.execute(
            "INSERT OR REPLACE INTO rendered_regions VALUES(?1,?2,?3,?4)",
            params![key, size, etag, now_ns()],
        )
        .map_err(internal)?;
        trim_regions(&app, &db, limit)?;
    }
    Ok(region_response(&h, &etag, bytes))
}

fn region_path(app: &App, key: &str) -> PathBuf {
    app.data.join("renders/regions").join(format!("{key}.png"))
}

fn region_cap() -> u64 {
    cap().min(256 * 1024 * 1024)
}

fn region_response(h: &HeaderMap, tag: &str, bytes: Vec<u8>) -> Response {
    // A later pack import can revise a question's regions without changing its question id.
    let mut response = response(h, tag, bytes);
    response.headers_mut().insert(
        "cache-control",
        "private, no-cache".parse().expect("static cache policy"),
    );
    response
}

async fn cached_region(app: &App, key: &str, h: &HeaderMap) -> Result<Option<Response>, ApiError> {
    let dest = region_path(app, key);
    let meta = {
        let db = app.db.lock().unwrap();
        db.query_row(
            "SELECT etag,size,touched FROM rendered_regions WHERE key=?1",
            [key],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, u64>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            },
        )
        .optional()
        .map_err(internal)?
    };
    let Some((tag, size, touched)) = meta else {
        return Ok(None);
    };
    let Ok(fs_meta) = tokio::fs::metadata(&dest).await else {
        return Ok(None);
    };
    if fs_meta.len() != size {
        return Ok(None);
    }
    let bytes = if matches(h, &tag) {
        Vec::new()
    } else {
        match tokio::fs::read(&dest).await {
            Ok(b) => b,
            Err(_) => return Ok(None),
        }
    };
    let now = now_ns();
    if now.saturating_sub(touched) > 60_000_000_000 {
        let db = app.db.lock().unwrap();
        let _ = db.execute(
            "UPDATE rendered_regions SET touched=?1 WHERE key=?2",
            params![now, key],
        );
    }
    Ok(Some(region_response(h, &tag, bytes)))
}

fn trim_regions(app: &App, db: &Connection, limit: u64) -> Result<(), ApiError> {
    let mut total: u64 = db
        .query_row(
            "SELECT coalesce(sum(size),0) FROM rendered_regions",
            [],
            |r| r.get(0),
        )
        .map_err(internal)?;
    while total > limit {
        let (key, size): (String, u64) = db
            .query_row(
                "SELECT key,size FROM rendered_regions ORDER BY touched LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(internal)?;
        if key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(internal("无效区域缓存记录"));
        }
        if let Err(error) = fs::remove_file(region_path(app, &key)) {
            if error.kind() != std::io::ErrorKind::NotFound {
                return Err(internal(error));
            }
        }
        db.execute("DELETE FROM rendered_regions WHERE key=?1", [key])
            .map_err(internal)?;
        total = total.saturating_sub(size);
    }
    Ok(())
}

pub fn reconcile(app: &App) -> Result<(), ApiError> {
    let db = app.db.lock().unwrap();
    let root = app.data.join("renders");
    let old = regex::Regex::new(r"^([0-9a-f-]{36})-[0-9]+-pdfcraft-0\.20\.0-192dpi\.png$").unwrap();
    if root.is_dir() {
        for file in fs::read_dir(&root).map_err(internal)? {
            let file = file.map_err(internal)?;
            let n = file.file_name();
            let name = n.to_string_lossy();
            if file.file_type().map_err(internal)?.is_file()
                && old
                    .captures(&name)
                    .is_some_and(|c| uuid::Uuid::parse_str(&c[1]).is_ok())
            {
                fs::remove_file(file.path()).map_err(internal)?;
            }
        }
    }
    // Only discard derived pages whose completed index write was lost; never visit original files.
    let cache = root.join("cache");
    if cache.is_dir() {
        for f in fs::read_dir(cache).map_err(internal)? {
            let f = f.map_err(internal)?;
            let id = f.file_name().to_string_lossy().to_string();
            if !f.file_type().map_err(internal)?.is_dir() || uuid::Uuid::parse_str(&id).is_err() {
                continue;
            }
            for p in fs::read_dir(f.path()).map_err(internal)? {
                let p = p.map_err(internal)?;
                let name = p.file_name();
                let Some(page) = name
                    .to_str()
                    .and_then(|v| v.strip_suffix("_192.png"))
                    .and_then(|v| v.parse::<u32>().ok())
                else {
                    continue;
                };
                if !db
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM rendered_pages WHERE file_id=?1 AND page=?2)",
                        params![id, page],
                        |r| r.get::<_, bool>(0),
                    )
                    .map_err(internal)?
                {
                    fs::remove_file(p.path()).map_err(internal)?
                }
            }
        }
    }
    trim_regions(app, &db, region_cap())?;
    trim(app, &db, cap())
}

#[cfg(test)]
mod region_tests {
    use super::*;
    use axum::body::to_bytes;

    #[tokio::test]
    async fn renders_both_persisted_roles_in_correct_geometry_and_revalidates_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let files = tmp.path().join("files");
        fs::create_dir_all(&files).unwrap();
        let db = Connection::open_in_memory().unwrap();
        init_db(&db).unwrap();
        let app = App {
            root: PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .unwrap()
                .to_path_buf(),
            data: tmp.path().to_path_buf(),
            db: Arc::new(Mutex::new(db)),
        };
        let qp = uuid::Uuid::new_v4().to_string();
        let ms = uuid::Uuid::new_v4().to_string();
        let raw = files.join(format!("{ms}.pdf"));
        let rotated = files.join(format!("{qp}.pdf"));
        pdf_document::write_text_pdf(
            &app,
            &raw,
            "Test",
            &[vec![pdf_document::text(60., 80., 11., "Original question")]],
        )
        .unwrap();
        pdf_engine::report(
            &app,
            json!([
                pdf_document::step("doc_open", json!({"path":raw})),
                pdf_document::step("page_rotate", json!({"doc":1,"degrees":90})),
                pdf_document::step("doc_save", json!({"doc":1,"path":rotated,"full":true})),
            ]),
        )
        .await
        .unwrap();
        let question = json!({
            "id":"9702_s24_22::q3","subject":"9702","qp_file_id":qp,"ms_file_id":ms,
            "qp_regions":[{"page":1,"bbox":[40,60,440,160],"page_width":595,"page_height":842,"page_rotation":90}],
            "ms_regions":[{"page":1,"bbox":[40,60,440,260],"page_width":595,"page_height":842}]
        });
        let id = question["id"].as_str().unwrap().to_owned();
        app.db
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO questions(id,subject,data) VALUES(?1,'9702',?2)",
                params![id, question.to_string()],
            )
            .unwrap();
        for (role, ratio) in [("qp", 0.25), ("ms", 2.0)] {
            let request = Path((id.clone(), role.into(), 0));
            let rendered = region(State(app.clone()), request, HeaderMap::new())
                .await
                .unwrap();
            assert_eq!(rendered.status(), StatusCode::OK);
            let etag = rendered.headers()["etag"].clone();
            let png = to_bytes(rendered.into_body(), 10 * 1024 * 1024)
                .await
                .unwrap();
            let w = u32::from_be_bytes(png[16..20].try_into().unwrap());
            let h = u32::from_be_bytes(png[20..24].try_into().unwrap());
            assert!(
                (f64::from(w) / f64::from(h) - ratio).abs() < 0.02,
                "{role}: {w} x {h}"
            );
            let mut headers = HeaderMap::new();
            headers.insert("if-none-match", etag);
            let hit = region(
                State(app.clone()),
                Path((id.clone(), role.into(), 0)),
                headers,
            )
            .await
            .unwrap();
            assert_eq!(hit.status(), StatusCode::NOT_MODIFIED);
        }
        assert_eq!(
            region(State(app), Path((id, "qp".into(), 1)), HeaderMap::new())
                .await
                .unwrap_err()
                .0,
            StatusCode::NOT_FOUND
        );
    }
}
