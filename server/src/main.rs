mod bank;
mod basket;
mod composer;
mod folder_scan;
mod history;
mod indexed;
mod library_features;
mod multilingual;
mod native_assembler;
mod native_packet;
mod packs;
mod pdf_document;
mod pdf_engine;
mod print_output;
mod qpack;
mod qpack_inbox;
mod render_cache;
mod semantic;
// Retained verifier for the pre-QPack proposal protocol, not an HTTP route.
#[cfg(test)]
mod source_validator;
mod syllabus;
use axum::{
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tower_http::services::ServeDir;

#[derive(Clone)]
struct App {
    db: Arc<Mutex<Connection>>,
    data: PathBuf,
    root: PathBuf,
}
type ApiError = (StatusCode, Json<Value>);
fn err(code: StatusCode, s: impl ToString) -> ApiError {
    (code, Json(json!({"error":s.to_string()})))
}
fn err_detail(
    status: StatusCode,
    message: impl ToString,
    code: &str,
    retryable: bool,
    hint: Option<&str>,
) -> ApiError {
    let mut body = json!({
        "error": message.to_string(),
        "code": code,
        "retryable": retryable,
    });
    if let Some(hint) = hint {
        body["hint"] = json!(hint);
    }
    (status, Json(body))
}
fn bad(s: impl ToString) -> ApiError {
    err(StatusCode::BAD_REQUEST, s)
}
fn internal(s: impl ToString) -> ApiError {
    let full = uuid::Uuid::new_v4().simple().to_string();
    let req_id = &full[..8];
    eprintln!("[ref:{req_id}] {}", s.to_string());
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({
            "error": "操作失败，请查看本地日志",
            "code": "INTERNAL_ERROR",
            "retryable": true,
            "hint": format!("请稍后重试；如问题持续，请查看本地日志（参考号：{req_id}）"),
            "request_id": req_id,
        })),
    )
}
fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}
fn init_db(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "PRAGMA foreign_keys=ON;
         PRAGMA journal_mode=WAL;
         PRAGMA synchronous=NORMAL;
         PRAGMA busy_timeout=5000;
         PRAGMA cache_size=-32000;
         PRAGMA temp_store=MEMORY;
         PRAGMA mmap_size=268435456;
CREATE TABLE IF NOT EXISTS questions(id TEXT PRIMARY KEY,subject TEXT NOT NULL,data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS imports(id TEXT PRIMARY KEY,hash TEXT NOT NULL UNIQUE,data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS exports(id TEXT PRIMARY KEY,path TEXT NOT NULL,created_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY,value TEXT NOT NULL);
INSERT OR IGNORE INTO settings(key,value) VALUES('__instance_id', lower(hex(randomblob(16))));
CREATE TABLE IF NOT EXISTS syllabus_points(subject TEXT NOT NULL,tag_id TEXT NOT NULL,data TEXT NOT NULL,PRIMARY KEY(subject,tag_id));
",
    )?;
    render_cache::init(db)?;
    indexed::init(db)?;
    qpack::init(db)?;
    folder_scan::init(db)?;
    multilingual::init(db)
}
fn get_question(app: &App, id: &str) -> Result<Value, ApiError> {
    let db = app.db.lock().unwrap();
    let d: String = db
        .query_row("SELECT data FROM questions WHERE id=?1", [id], |r| r.get(0))
        .map_err(|_| err(StatusCode::NOT_FOUND, "题目不存在"))?;
    serde_json::from_str(&d)
        .map(bank::normalize)
        .map_err(internal)
}
fn get_import(app: &App, id: &str) -> Result<Value, ApiError> {
    let db = app.db.lock().unwrap();
    let d: String = db
        .query_row("SELECT data FROM imports WHERE id=?1", [id], |r| r.get(0))
        .map_err(|_| err(StatusCode::NOT_FOUND, "导入记录不存在"))?;
    serde_json::from_str(&d).map_err(internal)
}
async fn guard(headers: HeaderMap, req: axum::extract::Request, next: Next) -> Response {
    let host = headers
        .get("host")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !(host == "127.0.0.1"
        || host.starts_with("127.0.0.1:")
        || host == "localhost"
        || host.starts_with("localhost:"))
    {
        return err(StatusCode::FORBIDDEN, "仅允许本机访问").into_response();
    }
    if let Some(origin) = headers.get("origin").and_then(|v| v.to_str().ok()) {
        let expected = format!("http://{host}");
        let dev = std::env::var("STUDY_DEV_ORIGIN").ok();
        if origin != expected && dev.as_deref() != Some(origin) {
            return err(StatusCode::FORBIDDEN, "跨站请求已拒绝").into_response();
        }
    } else if req.method() != axum::http::Method::GET
        && req.method() != axum::http::Method::HEAD
        && headers.get("x-study-client").is_none()
    {
        return err(StatusCode::FORBIDDEN, "本地请求需 X-Study-Client 标识").into_response();
    }
    let mut response = next.run(req).await;
    response
        .headers_mut()
        .insert("x-content-type-options", "nosniff".parse().unwrap());
    response
        .headers_mut()
        .insert("referrer-policy", "no-referrer".parse().unwrap());
    response
        .headers_mut()
        .insert("x-frame-options", "SAMEORIGIN".parse().unwrap());
    response
}
async fn question(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    Ok(Json(get_question(&app, &id)?))
}
async fn topics(State(app): State<App>) -> Result<Json<Value>, ApiError> {
    let db = app.db.lock().unwrap();
    let mut st=db.prepare("SELECT questions.subject, tags.value, count(DISTINCT questions.id) FROM questions,json_each(questions.data,'$.topics') tags WHERE tags.type='text' GROUP BY questions.subject,tags.value ORDER BY tags.value").map_err(internal)?;
    let rows=st.query_map([],|r|{let title:String=r.get(1)?;Ok(json!({"id":title,"title":title,"subject":r.get::<_,String>(0)?,"count":r.get::<_,i64>(2)?}))}).map_err(internal)?;
    Ok(Json(
        json!({"topics":rows.collect::<Result<Vec<_>,_>>().map_err(internal)?}),
    ))
}
async fn file(State(app): State<App>, Path(id): Path<String>) -> Result<Response, ApiError> {
    if uuid::Uuid::parse_str(&id).is_err() {
        return Err(bad("文件编号无效"));
    }
    let bytes = tokio::fs::read(app.data.join("files").join(format!("{id}.pdf")))
        .await
        .map_err(|_| err(StatusCode::NOT_FOUND, "原PDF暂未导入"))?;
    Ok((
        [
            ("content-type", "application/pdf"),
            ("content-disposition", "inline"),
        ],
        bytes,
    )
        .into_response())
}

#[derive(Deserialize)]
struct ExportRequest {
    question_ids: Vec<String>,
    #[serde(default)]
    mode: Option<String>,
}
async fn export_packet(
    State(app): State<App>,
    Json(req): Json<ExportRequest>,
) -> Result<Json<Value>, ApiError> {
    if req.question_ids.is_empty() || req.question_ids.len() > 100 {
        return Err(bad("请选择1至100道题"));
    }
    let mode = req.mode.unwrap_or("practice".into());
    if !["practice", "study"].contains(&mode.as_str()) {
        return Err(bad("导出模式无效"));
    }
    let mut questions = Vec::new();
    let mut warnings = Vec::new();
    for qid in req.question_ids {
        let q = get_question(&app, &qid)?;
        let file = q["qp_file_id"]
            .as_str()
            .ok_or(bad("这道题未导入原PDF，暂不能导出"))?;
        if uuid::Uuid::parse_str(file).is_err() {
            return Err(bad("无效的原卷文件标识"));
        }
        let qp = app.data.join("files").join(format!("{file}.pdf"));
        if !qp.exists() {
            return Err(bad("原卷文件不可用，请先完成文件导入"));
        }
        let ms = if let Some(id) = q["ms_file_id"]
            .as_str()
            .filter(|_| q["ms_pages"].as_array().is_some_and(|a| !a.is_empty()))
        {
            if uuid::Uuid::parse_str(id).is_err() {
                return Err(bad("无效的评分标准标识"));
            }
            Some(app.data.join("files").join(format!("{id}.pdf")))
        } else {
            None
        };
        if q["status"] != "reviewed" && q["status"] != "agent_verified" {
            warnings.push(format!("{} 为旧题库迁移记录，页码/题面尚待复核", qid))
        }
        questions.push(json!({"id":qid,"source":q["source"],"question_no":q["question_no"],"qp_path":qp,"qp_pages":q["qp_pages"],"ms_path":ms,"ms_pages":q["ms_pages"].as_array().cloned().unwrap_or_default(),"note":""}));
    }
    let id = uuid::Uuid::new_v4().to_string();
    let manifest = app.data.join("exports").join(format!("{id}.json"));
    let out = app.data.join("exports").join(format!("{id}.zip"));
    tokio::fs::write(
        &manifest,
        serde_json::to_vec(&json!({"questions":questions,"mode":mode})).unwrap(),
    )
    .await
    .map_err(internal)?;
    let archive = native_packet::export(&app, &json!({"questions":questions,"mode":mode})).await?;
    tokio::fs::write(&out, archive).await.map_err(internal)?;
    app.db
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO exports VALUES(?1,?2,?3)",
            params![id, out.to_string_lossy(), now()],
        )
        .map_err(internal)?;
    warnings.push("本阶段导出完整原卷页，可能包含同页相邻题；尚未按题精确裁切".into());
    Ok(Json(
        json!({"id":id,"url":format!("/api/exports/{id}"),"warnings":warnings}),
    ))
}
async fn download_export(
    State(app): State<App>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    if uuid::Uuid::parse_str(&id).is_err() {
        return Err(bad("无效编号"));
    }
    let exports_dir = app.data.join("exports");
    let stored_path: Option<String> = app
        .db
        .lock()
        .unwrap()
        .query_row("SELECT path FROM exports WHERE id=?1", [&id], |r| r.get(0))
        .optional()
        .map_err(internal)?;
    let path = match stored_path {
        Some(raw) => {
            let candidate = PathBuf::from(raw);
            let canonical_root = tokio::fs::canonicalize(&exports_dir)
                .await
                .map_err(|_| err(StatusCode::NOT_FOUND, "导出文件不存在"))?;
            let canonical = tokio::fs::canonicalize(&candidate)
                .await
                .map_err(|_| err(StatusCode::NOT_FOUND, "导出文件不存在"))?;
            if canonical.parent() != Some(canonical_root.as_path()) {
                return Err(err(StatusCode::NOT_FOUND, "导出文件不存在"));
            }
            canonical
        }
        None => exports_dir.join(format!("{id}.zip")),
    };
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|_| err(StatusCode::NOT_FOUND, "导出文件不存在"))?;
    let is_pdf = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
    let (content_type, disposition) = if is_pdf {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        let filename = if name.ends_with("-student.pdf") {
            "01_Student_Paper.pdf"
        } else if name.ends_with("-mark-scheme.pdf") {
            "02_Mark_Scheme.pdf"
        } else if name.ends_with("-combined.pdf") {
            "1Question_Combined_QP_MS.pdf"
        } else {
            "1Question_Paper.pdf"
        };
        (
            "application/pdf",
            format!("attachment; filename={filename}"),
        )
    } else {
        (
            "application/zip",
            "attachment; filename=study-packet.zip".into(),
        )
    };
    Ok((
        [
            ("content-type", content_type.to_string()),
            ("content-disposition", disposition),
        ],
        bytes,
    )
        .into_response())
}
async fn health(State(app): State<App>) -> Json<Value> {
    Json(json!({
        "status": "ok",
        "version": "0.1.0",
        "core": "rust",
        "app": "1Question",
        "mode": "local",
        "pdf_engine": "PdfCraft 0.20.0",
        "pdf_engine_ready": pdf_engine::is_ready(&app),
        "python_required": false,
    }))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() == 3 && args[1] == "--embedding-worker" {
        multilingual::worker(PathBuf::from(&args[2]))
    }
    let root = std::env::var("STUDY_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .unwrap()
                .to_path_buf()
        });
    let data = std::env::var("STUDY_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| root.join("data"));
    packs::start(&root, &data).map_err(std::io::Error::other)?;
    std::fs::create_dir_all(data.join("files"))?;
    std::fs::create_dir_all(data.join("exports"))?;
    let db = Connection::open(data.join("study.sqlite"))?;
    init_db(&db)?;
    packs::seed(&db)?;
    let app = App {
        db: Arc::new(Mutex::new(db)),
        data,
        root: root.clone(),
    };
    render_cache::reconcile(&app).map_err(|e| std::io::Error::other(e.1 .0.to_string()))?;
    let port = std::env::var("STUDY_PORT").unwrap_or("4317".into());
    let listener = tokio::net::TcpListener::bind(format!("127.0.0.1:{port}")).await?;
    let actual_port = listener.local_addr()?.port();
    let router = routes(app.clone());
    let url = format!("http://127.0.0.1:{actual_port}");
    if let Ok(ready) = std::env::var("STUDY_READY_FILE") {
        std::fs::write(ready, &url)?;
    }
    println!("1Question core ready: {url}");
    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    app.db
        .lock()
        .unwrap()
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")?;
    Ok(())
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("register SIGTERM");
        tokio::select! { _ = term.recv() => (), _ = tokio::signal::ctrl_c() => () }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

fn routes(app: App) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/qpacks/{id}", axum::routing::delete(qpack::uninstall))
        .route("/api/qpacks", get(qpack::list))
        .route("/api/qpacks/incoming/{key}", get(qpack_inbox::open))
        .route("/api/qpacks/preview", post(qpack::preview))
        .route("/api/qpacks/import", post(qpack::import))
        .route("/api/folder-scan", post(folder_scan::scan))
        .route("/api/folder-scans", get(folder_scan::list))
        .route("/api/subjects", get(packs::subjects))
        .route("/api/exports", post(export_packet))
        .route("/api/exports/{id}", get(download_export))
        .route("/api/questions", get(bank::questions))
        .route("/api/library-summary", get(bank::summary))
        .route("/api/filter-options", get(bank::options))
        .route("/api/syllabus/{subject}", get(syllabus::source))
        .route("/api/basket", get(basket::get).put(basket::save))
        .route("/api/basket/compose", post(basket::compose))
        .route("/api/basket/export", post(basket::export))
        .route("/api/coverage", get(library_features::coverage))
        .route(
            "/api/compositions",
            get(history::list).post(library_features::compose),
        )
        .route(
            "/api/compositions/{id}",
            get(library_features::get_plan).patch(library_features::edit),
        )
        .route(
            "/api/compositions/{id}/export",
            post(print_output::save_export),
        )
        .route(
            "/api/compositions/{id}/download",
            get(print_output::download),
        )
        .route(
            "/api/compositions/{id}/render-preview",
            post(print_output::render_preview),
        )
        .route(
            "/api/compositions/{id}/render-preview/{page}",
            get(print_output::preview_image),
        )
        .route(
            "/api/compositions/{id}/render-preview/{document}/{page}",
            get(print_output::preview_document_image),
        )
        .route(
            "/api/compositions/{id}/open-folder",
            post(print_output::open_folder),
        )
        .route("/api/questions/{id}", get(question))
        .route("/api/questions/{id}/focus", get(pdf_engine::focus))
        .route(
            "/api/questions/{id}/regions/{role}/{index}",
            get(render_cache::region),
        )
        .route("/api/topics", get(topics))
        .route("/api/files/{id}", get(file))
        .route("/api/files/{id}/info", get(pdf_engine::info))
        .route("/api/files/{id}/pages/{page}", get(render_cache::http))
        .fallback_service(
            ServeDir::new(app.root.join("web/dist")).append_index_html_on_directories(true),
        )
        .layer(DefaultBodyLimit::max(248 * 1024 * 1024))
        .layer(middleware::from_fn(guard))
        .with_state(app)
}
#[cfg(test)]
mod api_tests;
