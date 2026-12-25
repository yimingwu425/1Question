use super::*;
use axum::{
    body::{to_bytes, Body},
    http::Request,
};
use tower::ServiceExt;

fn app() -> (tempfile::TempDir, App) {
    let dir = tempfile::tempdir().unwrap();
    for sub in ["files", "exports"] {
        std::fs::create_dir(dir.path().join(sub)).unwrap();
    }
    let db = Connection::open_in_memory().unwrap();
    init_db(&db).unwrap();
    let app = App {
        db: Arc::new(Mutex::new(db)),
        data: dir.path().into(),
        root: PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .into(),
    };
    (dir, app)
}
pub(super) async fn call(app: &App, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("Host", "localhost")
        .header("X-Study-Client", "test")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = routes(app.clone()).oneshot(req).await.unwrap();
    let status = res.status();
    (
        status,
        serde_json::from_slice(&to_bytes(res.into_body(), 1 << 20).await.unwrap()).unwrap(),
    )
}
#[tokio::test]
async fn legacy_null_exports_on_fresh_db() {
    let (_dir, app) = app();
    let file = uuid::Uuid::new_v4().to_string();
    let pdf = app.data.join("files").join(format!("{file}.pdf"));
    pdf_document::write_text_pdf(
        &app,
        &pdf,
        "Source",
        &[vec![pdf_document::text(50., 60., 11., "Question")]],
    )
    .unwrap();
    let q = json!({"id":"one","subject":"9702","source":"9702_s24_qp_21","question_no":"1","paper_type":"paper2","qp_pages":[1],"qp_file_id":file});
    app.db
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO questions VALUES('one','9702',?1)",
            [q.to_string()],
        )
        .unwrap();
    for (url, input) in [
        (
            "/api/exports",
            json!({"question_ids":["one"],"mode":"study"}),
        ),
        (
            "/api/basket/export",
            json!({"subject":"9702","ids":["one"]}),
        ),
    ] {
        let (status, v) = call(&app, "POST", url, input).await;
        assert_eq!(status, StatusCode::OK, "{v}");
        let zip = std::fs::File::open(
            app.data
                .join("exports")
                .join(format!("{}.zip", v["id"].as_str().unwrap())),
        )
        .unwrap();
        assert!(zip::ZipArchive::new(zip)
            .unwrap()
            .by_name("student.pdf")
            .is_ok());
    }
}
#[tokio::test]
async fn composition_history_handles_fresh_and_legacy_files() {
    let (_dir, app) = app();
    assert_eq!(
        call(&app, "GET", "/api/compositions", Value::Null).await,
        (StatusCode::OK, json!({"compositions":[]}))
    );
    let d = app.data.join("compositions");
    std::fs::create_dir(&d).unwrap();
    let mut p = json!({"title":"Old","filters":{"subject":"9702"},"paperType":"paper2","mode":"paper","actualMarks":12,"targetMarks":20,"actualQuestions":2});
    for i in 0..2 {
        if i == 1 {
            p["title"] = json!("New");
            p["createdAt"] = json!("2100-01-01T00:00:00Z");
        }
        std::fs::write(
            d.join(format!("{}.json", uuid::Uuid::new_v4())),
            p.to_string(),
        )
        .unwrap();
    }
    let (code, v) = call(&app, "GET", "/api/compositions", Value::Null).await;
    assert_eq!(code, StatusCode::OK);
    let rows = v["compositions"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["title"], "New");
    assert_eq!(rows[1]["subject"], "9702");
    assert_eq!(rows[1]["questionCount"], 2);
    assert!(rows[1]["createdAt"].is_string());
}
#[tokio::test]
async fn uninstall_prunes_only_unreferenced_sources_and_basket_items() {
    let (_dir, app) = app();
    let mut paths = vec![];
    {
        let db = app.db.lock().unwrap();
        for (pack, sources) in [
            ("drop", json!([{"sha256":"a"},{"sha256":"b"}])),
            ("keep", json!([{"sha256":"b"}])),
        ] {
            db.execute(
                "INSERT INTO qpacks VALUES(?1,'now',?2)",
                params![pack, json!({"sources":sources}).to_string()],
            )
            .unwrap();
            db.execute(
                "INSERT INTO questions VALUES(?1,'9702',?2)",
                params![pack, json!({"id":pack}).to_string()],
            )
            .unwrap();
            db.execute("INSERT INTO qpack_questions VALUES(?1,?1)", [pack])
                .unwrap();
        }
        for hash in ["a", "b"] {
            let id = uuid::Uuid::new_v4().to_string();
            db.execute("INSERT INTO imports VALUES(?1,?2,'{}')", params![id, hash])
                .unwrap();
            let path = app.data.join("files").join(format!("{id}.pdf"));
            std::fs::write(&path, b"fixture").unwrap();
            paths.push(path);
        }
        db.execute(
            "INSERT INTO baskets VALUES('9702','[\"drop\",\"keep\"]')",
            [],
        )
        .unwrap();
    }
    let (code, v) = call(&app, "DELETE", "/api/qpacks/drop", Value::Null).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert_eq!(v["removed_questions"], 1);
    assert!(!paths[0].exists());
    assert!(paths[1].is_file());
    assert_eq!(
        app.db
            .lock()
            .unwrap()
            .query_row("SELECT ids FROM baskets", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "[\"keep\"]"
    );
    assert_eq!(
        call(&app, "DELETE", "/api/qpacks/drop", Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}

async fn call_raw(app: &App, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("Host", "localhost")
        .header("X-Study-Client", "test");
    let req_body = if let Some(v) = body {
        builder = builder.header("content-type", "application/json");
        Body::from(v.to_string())
    } else {
        Body::empty()
    };
    let req = builder.body(req_body).unwrap();
    let res = routes(app.clone()).oneshot(req).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = to_bytes(res.into_body(), 8 << 20).await.unwrap().to_vec();
    (status, headers, bytes)
}

#[tokio::test]
async fn basket_compose_and_pdf_export_formats_work_end_to_end() {
    let (_dir, app) = app();
    let qp_id = uuid::Uuid::new_v4().to_string();
    let ms_id = uuid::Uuid::new_v4().to_string();
    let qp_path = app.data.join("files").join(format!("{qp_id}.pdf"));
    let ms_path = app.data.join("files").join(format!("{ms_id}.pdf"));
    pdf_document::write_text_pdf(
        &app,
        &qp_path,
        "QP Source",
        &[vec![pdf_document::text(50., 60., 11., "1 Calculate force. [4]")]],
    )
    .unwrap();
    pdf_document::write_text_pdf(
        &app,
        &ms_path,
        "MS Source",
        &[vec![pdf_document::text(50., 60., 11., "1 F = ma [4]")]],
    )
    .unwrap();

    let q = json!({
        "id": "9702_s24_22::q1",
        "subject": "9702",
        "kind": "real",
        "status": "reviewed",
        "source": "9702_s24_22",
        "question_no": "1",
        "paper_type": "paper2",
        "year": 2024,
        "marks": 4,
        "qp_file_id": qp_id,
        "qp_pages": [1],
        "qp_regions": [{"page": 1, "bbox": [24.0, 24.0, 570.0, 710.0], "page_width": 595.0, "page_height": 842.0}],
        "ms_file_id": ms_id,
        "ms_pages": [1],
        "ms_regions": [{"page": 1, "bbox": [24.0, 24.0, 570.0, 710.0], "page_width": 595.0, "page_height": 842.0}],
        "text": "Calculate force.",
        "legacy_metadata": {
            "paper_id": "9702_s24_22",
            "question_ref": "1",
            "marks_total": 4,
            "year": 2024,
            "paper_type": "paper2",
            "qp_pages": [1],
            "ms_pages": [1],
            "tags": [{
                "tag_id": "9702.3.1",
                "syllabus_ref": "3.1",
                "knowledge_point_cn": "牛顿第二定律"
            }]
        }
    });
    app.db
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO questions VALUES(?1,'9702',?2)",
            params!["9702_s24_22::q1", q.to_string()],
        )
        .unwrap();

    // 1. POST /api/basket/compose persists composition with default layout
    let (code, composed) = call(
        &app,
        "POST",
        "/api/basket/compose",
        json!({
            "subject": "9702",
            "ids": ["9702_s24_22::q1"],
            "title": "Dynamics Handout"
        }),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{composed}");
    let comp_id = composed["id"].as_str().unwrap().to_string();
    assert_eq!(composed["title"], "Dynamics Handout");
    assert_eq!(composed["subject"], "9702");
    assert_eq!(composed["paperType"], "paper2");
    assert_eq!(composed["layout"]["style"], "exam");
    assert_eq!(composed["layout"]["cover"], true);
    let (get_code, fetched) = call(&app, "GET", &format!("/api/compositions/{comp_id}"), Value::Null).await;
    assert_eq!(get_code, StatusCode::OK, "{fetched}");
    assert_eq!(fetched["id"], comp_id);

    // 2. POST /api/compositions/{id}/export for student_pdf, mark_scheme_pdf, combined_pdf
    let mut page_counts = std::collections::HashMap::new();
    for fmt in ["student_pdf", "mark_scheme_pdf", "combined_pdf"] {
        let (exp_code, exp) = call(
            &app,
            "POST",
            &format!("/api/compositions/{comp_id}/export"),
            json!({"format": fmt}),
        )
        .await;
        assert_eq!(exp_code, StatusCode::OK, "{fmt}: {exp}");
        assert_eq!(exp["format"], fmt);
        let path = PathBuf::from(exp["path"].as_str().unwrap());
        assert!(path.is_file(), "expected file on disk for {fmt}");
        assert_eq!(path.extension().and_then(|e| e.to_str()), Some("pdf"));

        let url = exp["url"].as_str().unwrap();
        let (dl_code, headers, bytes) = call_raw(&app, "GET", url, None).await;
        assert_eq!(dl_code, StatusCode::OK);
        assert_eq!(
            headers.get("content-type").and_then(|v| v.to_str().ok()),
            Some("application/pdf")
        );
        let disp = headers
            .get("content-disposition")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        assert!(disp.ends_with(".pdf"), "unexpected disposition: {disp}");
        let pages = lopdf::Document::load_mem(&bytes).unwrap().get_pages().len();
        assert!(pages >= 1);
        page_counts.insert(fmt, pages);
    }
    assert_eq!(
        page_counts["combined_pdf"],
        page_counts["student_pdf"] + page_counts["mark_scheme_pdf"]
    );

    // 3. Default omitted format and explicit zip / folder preserve existing behavior
    let (def_code, def_exp) = call(
        &app,
        "POST",
        &format!("/api/compositions/{comp_id}/export"),
        json!({}),
    )
    .await;
    assert_eq!(def_code, StatusCode::OK, "{def_exp}");
    assert_eq!(def_exp["format"], "zip");
    let (zip_code, zip_headers, zip_bytes) =
        call_raw(&app, "GET", def_exp["url"].as_str().unwrap(), None).await;
    assert_eq!(zip_code, StatusCode::OK);
    assert_eq!(
        zip_headers.get("content-type").and_then(|v| v.to_str().ok()),
        Some("application/zip")
    );
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes)).unwrap();
    assert!(archive.by_name("01_Student_Paper.pdf").is_ok());

    let (folder_code, folder_exp) = call(
        &app,
        "POST",
        &format!("/api/compositions/{comp_id}/export"),
        json!({"format": "folder"}),
    )
    .await;
    assert_eq!(folder_code, StatusCode::OK, "{folder_exp}");
    assert_eq!(folder_exp["format"], "folder");
    assert!(PathBuf::from(folder_exp["path"].as_str().unwrap()).is_dir());

    // 4. GET /api/compositions/{id}/download?format=...
    let (dl_comb_code, dl_comb_headers, dl_comb_bytes) = call_raw(
        &app,
        "GET",
        &format!("/api/compositions/{comp_id}/download?format=combined_pdf"),
        None,
    )
    .await;
    assert_eq!(dl_comb_code, StatusCode::OK);
    assert_eq!(
        dl_comb_headers
            .get("content-type")
            .and_then(|v| v.to_str().ok()),
        Some("application/pdf")
    );
    assert_eq!(
        lopdf::Document::load_mem(&dl_comb_bytes)
            .unwrap()
            .get_pages()
            .len(),
        page_counts["combined_pdf"]
    );
    let (dl_bad_code, _, _) = call_raw(
        &app,
        "GET",
        &format!("/api/compositions/{comp_id}/download?format=folder"),
        None,
    )
    .await;
    assert_eq!(dl_bad_code, StatusCode::BAD_REQUEST);

    // 5. POST /api/basket/export with student_pdf, combined_pdf, and default zip
    for (body, expected_fmt, expected_ct) in [
        (
            json!({"subject": "9702", "ids": ["9702_s24_22::q1"], "format": "student_pdf"}),
            "student_pdf",
            "application/pdf",
        ),
        (
            json!({"subject": "9702", "ids": ["9702_s24_22::q1"], "format": "combined_pdf"}),
            "combined_pdf",
            "application/pdf",
        ),
        (
            json!({"subject": "9702", "ids": ["9702_s24_22::q1"]}),
            "zip",
            "application/zip",
        ),
    ] {
        let (b_code, b_exp) = call(&app, "POST", "/api/basket/export", body).await;
        assert_eq!(b_code, StatusCode::OK, "{b_exp}");
        assert_eq!(b_exp["format"], expected_fmt);
        let (dl_code, dl_headers, _) =
            call_raw(&app, "GET", b_exp["url"].as_str().unwrap(), None).await;
        assert_eq!(dl_code, StatusCode::OK);
        assert_eq!(
            dl_headers.get("content-type").and_then(|v| v.to_str().ok()),
            Some(expected_ct)
        );
    }
}

