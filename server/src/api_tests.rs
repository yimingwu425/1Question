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

async fn call_raw(
    app: &App,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, HeaderMap, Vec<u8>) {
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
async fn health_and_structured_internal_errors_do_not_leak_secrets() {
    let (_dir, app) = app();
    let (status, v) = call(&app, "GET", "/api/health", Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v["status"], "ok");
    assert_eq!(v["pdf_engine_ready"], pdf_engine::is_ready(&app));

    let (status, Json(v)) = internal("SELECT * FROM secret_table at /tmp/private/path.sqlite");
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(v["code"], "INTERNAL_ERROR");
    assert_eq!(v["retryable"], true);
    let req_id = v["request_id"].as_str().unwrap();
    assert_eq!(req_id.len(), 8);
    let serialized = v.to_string();
    assert!(!serialized.contains("SELECT"));
    assert!(!serialized.contains("/tmp/private"));
}

#[tokio::test]
async fn library_summary_and_folder_scans_routes_report_persisted_state() {
    let (_dir, app) = app();
    assert_eq!(
        call(&app, "GET", "/api/library-summary", Value::Null).await,
        (
            StatusCode::OK,
            json!({"total_questions": 0, "scanned_papers": []})
        )
    );
    assert_eq!(
        call(&app, "GET", "/api/folder-scans", Value::Null).await,
        (StatusCode::OK, json!({"scans": []}))
    );
    {
        let db = app.db.lock().unwrap();
        db.execute(
            "INSERT INTO folder_scans(id, folder_name, subjects, paper_count, question_count, total_bytes, years, scanned_at)
             VALUES('scan-1', '1Question-导入包-20261225-0320', '[\"9709\"]', 4, 28, 19293798, '[2024,2025]', '2026-12-25T03:20:00Z')",
            [],
        )
        .unwrap();
        let scanned = json!({
            "id": "9702_m24_12::q1",
            "subject": "9702",
            "source": "9702_m24_qp_12",
            "year": 2024,
            "paper_type": "paper1",
            "status": "unclassified",
            "legacy_metadata": { "paper": { "season": "m", "component": "1", "variant": "12" } }
        });
        db.execute(
            "INSERT INTO questions VALUES('9702_m24_12::q1','9702',?1)",
            [scanned.to_string()],
        )
        .unwrap();
    }
    let (_, summary) = call(&app, "GET", "/api/library-summary", Value::Null).await;
    assert_eq!(summary["total_questions"], 1);
    assert_eq!(summary["scanned_papers"].as_array().unwrap().len(), 1);
    let (_, qpacks_res) = call(&app, "GET", "/api/qpacks", Value::Null).await;
    assert_eq!(qpacks_res["scans"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn questions_route_accepts_multi_value_facets_and_basket_exports_pdf_formats() {
    let (_dir, app) = app();
    let qp_id = uuid::Uuid::new_v4().to_string();
    let ms_id = uuid::Uuid::new_v4().to_string();
    pdf_document::write_text_pdf(
        &app,
        &app.data.join("files").join(format!("{qp_id}.pdf")),
        "QP",
        &[vec![pdf_document::text(
            50.,
            60.,
            11.,
            "1 Calculate force. [4]",
        )]],
    )
    .unwrap();
    pdf_document::write_text_pdf(
        &app,
        &app.data.join("files").join(format!("{ms_id}.pdf")),
        "MS",
        &[vec![pdf_document::text(50., 60., 11., "1 F = ma [4]")]],
    )
    .unwrap();
    {
        let db = app.db.lock().unwrap();
        for (id, season, topic) in [("q1", "s", "A"), ("q2", "w", "B"), ("q3", "m", "C")] {
            let q = json!({
                "id": id,
                "subject": "9702",
                "kind": "real",
                "status": "reviewed",
                "source": format!("9702_{season}24_22"),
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
                    "question": {"confidence": "high", "needs_review": 0},
                    "paper": {"season": season, "component": "22", "variant": "2", "source_type": "past_paper"},
                    "tags": [{"tag_id": "9702.3.1", "syllabus_ref": "3.1", "tag_role": "primary", "topic": topic, "knowledge_point_cn": "牛顿第二定律"}]
                }
            });
            db.execute(
                "INSERT INTO questions VALUES(?1,'9702',?2)",
                params![id, q.to_string()],
            )
            .unwrap();
        }
    }
    let (status, body) = call(
        &app,
        "GET",
        "/api/questions?subject=9702&topic=A&topic=B&season=s&season=w",
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["questions"].as_array().unwrap().len(), 2);

    let (code, composed) = call(
        &app,
        "POST",
        "/api/basket/compose",
        json!({"subject": "9702", "ids": ["q1"], "title": "Dynamics Handout"}),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{composed}");
    let comp_id = composed["id"].as_str().unwrap().to_string();
    assert_eq!(composed["subject"], "9702");
    assert_eq!(composed["paperType"], "paper2");

    for fmt in ["student_pdf", "mark_scheme_pdf", "combined_pdf"] {
        let (exp_code, exp) = call(
            &app,
            "POST",
            &format!("/api/compositions/{comp_id}/export"),
            json!({"format": fmt}),
        )
        .await;
        assert_eq!(exp_code, StatusCode::OK, "{fmt}: {exp}");
        let (dl_code, headers, bytes) =
            call_raw(&app, "GET", exp["url"].as_str().unwrap(), None).await;
        assert_eq!(dl_code, StatusCode::OK);
        assert_eq!(
            headers.get("content-type").and_then(|v| v.to_str().ok()),
            Some("application/pdf")
        );
        assert!(lopdf::Document::load_mem(&bytes).unwrap().get_pages().len() >= 1);
    }
}
