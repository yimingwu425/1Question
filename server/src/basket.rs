//! Persistent manual selection. Authoritative questions are reloaded at every export.
use super::*;
use std::collections::{HashMap, HashSet};

fn subject(v: &Value) -> Result<&str, ApiError> {
    v["subject"]
        .as_str()
        .filter(|s| packs::get(s).is_some())
        .ok_or_else(|| bad("请选择已安装学科"))
}
fn ids(v: &Value) -> Result<Vec<String>, ApiError> {
    let ids = v["ids"].as_array().ok_or_else(|| bad("试卷篮格式无效"))?;
    if ids.len() > 200 {
        return Err(bad("每个学科最多选择 200 条小问"));
    }
    let ids = ids
        .iter()
        .map(|v| {
            v.as_str()
                .map(str::to_owned)
                .ok_or_else(|| bad("题目标识无效"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if ids.iter().collect::<HashSet<_>>().len() != ids.len() {
        return Err(bad("试卷篮含有重复题目"));
    }
    Ok(ids)
}
fn hydrate(app: &App, subject: &str, ids: &[String]) -> Result<Vec<Value>, ApiError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let raw_by_id: HashMap<String, String> = {
        let db = app.db.lock().unwrap();
        let ids_json = serde_json::to_string(ids).map_err(internal)?;
        let mut stmt = db
            .prepare("SELECT id, data FROM questions WHERE id IN (SELECT value FROM json_each(?1))")
            .map_err(internal)?;
        let rows = stmt
            .query_map([ids_json], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(internal)?;
        rows.collect::<rusqlite::Result<_>>().map_err(internal)?
    };
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        let raw = raw_by_id
            .get(id)
            .ok_or_else(|| err(StatusCode::NOT_FOUND, "题目不存在"))?;
        let q: Value = serde_json::from_str(raw)
            .map(bank::normalize)
            .map_err(internal)?;
        if q["subject"] != subject {
            return Err(bad("请将不同学科分别组卷"));
        }
        if q["kind"] == "demo" {
            return Err(bad("演示题不能作为真题组卷"));
        }
        out.push(q);
    }
    Ok(out)
}
fn read_subject_ids(db: &Connection, s: &str) -> Result<Vec<String>, ApiError> {
    let raw: Option<String> = db
        .query_row(
            "SELECT ids FROM baskets WHERE subject=?1 UNION ALL SELECT value FROM settings WHERE key='basket:'||?1 LIMIT 1",
            [s],
            |r| r.get(0),
        )
        .optional()
        .map_err(internal)?;
    raw.map(|s| serde_json::from_str(&s))
        .transpose()
        .map_err(internal)
        .map(Option::unwrap_or_default)
}
pub async fn get(
    State(app): State<App>,
    Query(query): Query<bank::Filters>,
) -> Result<Json<Value>, ApiError> {
    if query.get("all").is_some_and(|v| v == "true" || v == "1") {
        let subject_codes: Vec<String> = packs::all().keys().cloned().collect();
        let ids_by_subject: Vec<(String, Vec<String>)> = {
            let db = app.db.lock().unwrap();
            subject_codes
                .into_iter()
                .map(|code| Ok((code.clone(), read_subject_ids(&db, &code)?)))
                .collect::<Result<_, ApiError>>()?
        };
        let mut baskets = serde_json::Map::new();
        for (code, item_ids) in ids_by_subject {
            let qs = hydrate(&app, &code, &item_ids)?;
            baskets.insert(code, json!(qs));
        }
        return Ok(Json(json!({"baskets": baskets, "maxItems": 200})));
    }
    let default_subject = packs::default_code();
    let s = query
        .get("subject")
        .map(String::as_str)
        .unwrap_or(&default_subject);
    subject(&json!({"subject":s}))?;
    let item_ids = {
        let db = app.db.lock().unwrap();
        read_subject_ids(&db, s)?
    };
    let qs = hydrate(&app, s, &item_ids)?;
    Ok(Json(
        json!({"subject":s,"ids":item_ids,"questions":qs,"maxItems":200}),
    ))
}
pub async fn save(
    State(app): State<App>,
    Json(input): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let s = subject(&input)?;
    let ids = ids(&input)?;
    hydrate(&app, s, &ids)?;
    app.db.lock().unwrap().execute("INSERT INTO baskets(subject,ids) VALUES(?1,?2) ON CONFLICT(subject) DO UPDATE SET ids=excluded.ids",params![s,serde_json::to_string(&ids).map_err(internal)?]).map_err(internal)?;
    Ok(Json(json!({"saved":true,"ids":ids})))
}
fn validated_basket(
    app: &App,
    input: &Value,
) -> Result<(String, Vec<String>, Vec<Value>), ApiError> {
    let s = subject(input)?.to_owned();
    let ids = ids(input)?;
    if ids.is_empty() {
        return Err(bad("先选几道题加入试卷篮"));
    }
    let qs = hydrate(app, &s, &ids)?;
    let kinds: HashSet<_> = qs.iter().map(|q| bank::text(q, "paper_type")).collect();
    if kinds.len() != 1 {
        return Err(bad("请将不同卷别分别组卷，选择题与结构题需要分开"));
    }
    Ok((s, ids, qs))
}

fn basket_title(input: &Value) -> String {
    input["title"]
        .as_str()
        .unwrap_or("Selected practice")
        .chars()
        .take(120)
        .collect::<String>()
}

pub async fn compose(
    State(app): State<App>,
    Json(input): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let (s, _ids, qs) = validated_basket(&app, &input)?;
    if qs.iter().any(|q| q["legacy_metadata"].is_null()) {
        return Err(bad(
            "所选题目包含尚未迁移的旧题记录，暂不支持在智能组卷中排版，请直接导出原卷 ZIP",
        ));
    }
    if qs
        .iter()
        .any(|q| q["source"].as_str().is_none() || q["question_no"].as_str().is_none())
    {
        return Err(bad("所选题目尚未具有可靠的原题映射，请先核对来源"));
    }
    let title = basket_title(&input);
    let mut plan = composer::manual(&qs, &s, &title)?;
    plan["layout"] = library_features::composition_layout(&input["layout"])?;
    library_features::store_plan(&app, plan)
}

pub async fn export(
    State(app): State<App>,
    Json(input): Json<Value>,
) -> Result<Response, ApiError> {
    let (s, ids, qs) = validated_basket(&app, &input)?;
    let format_raw = match &input["format"] {
        Value::Null => "zip",
        Value::String(v) => v.as_str(),
        _ => return Err(bad("导出格式无效")),
    };
    let format = print_output::ExportFormat::parse_download(format_raw)?;
    if qs.iter().any(|q| q["legacy_metadata"].is_null()) {
        let Json(mut result) = export_packet(
            State(app.clone()),
            Json(ExportRequest {
                question_ids: ids,
                mode: Some("practice".into()),
            }),
        )
        .await?;
        result["path"] = json!(app
            .data
            .join("exports")
            .join(format!("{}.zip", result["id"].as_str().unwrap())));
        result["format"] = json!("complete_source_pages");
        return Ok(Json(result).into_response());
    }
    if qs
        .iter()
        .any(|q| q["source"].as_str().is_none() || q["question_no"].as_str().is_none())
    {
        return Err(bad("所选题目尚未具有可靠的原题映射，请先核对来源"));
    }
    let title = basket_title(&input);
    let mut plan = composer::manual(&qs, &s, &title)?;
    plan["layout"] = library_features::composition_layout(&Value::Null)?;
    let packet = native_assembler::packet(&app, &plan).await?;
    let id = uuid::Uuid::new_v4().to_string();
    let dir = app.data.join("exports");
    tokio::fs::create_dir_all(&dir).await.map_err(internal)?;
    let temp = tempfile::tempdir_in(&dir).map_err(internal)?;
    let path = if format.is_pdf() {
        let out = dir.join(format!("{id}-{}.pdf", format.file_suffix()));
        let staged = temp.path().join("paper.pdf");
        match format {
            print_output::ExportFormat::StudentPdf => {
                tokio::fs::write(&staged, &packet.files[0])
                    .await
                    .map_err(internal)?;
            }
            print_output::ExportFormat::MarkSchemePdf => {
                tokio::fs::write(&staged, &packet.files[1])
                    .await
                    .map_err(internal)?;
            }
            print_output::ExportFormat::CombinedPdf => {
                let qp_tmp = temp.path().join("student.pdf");
                let ms_tmp = temp.path().join("mark-scheme.pdf");
                tokio::fs::write(&qp_tmp, &packet.files[0])
                    .await
                    .map_err(internal)?;
                tokio::fs::write(&ms_tmp, &packet.files[1])
                    .await
                    .map_err(internal)?;
                print_output::combine_pdfs(&app, &qp_tmp, &ms_tmp, &staged).await?;
            }
            _ => unreachable!(),
        }
        tokio::fs::rename(&staged, &out).await.map_err(internal)?;
        out
    } else {
        let out = dir.join(format!("{id}.zip"));
        let staged = temp.path().join("paper.zip");
        let bytes = tokio::task::spawn_blocking(move || packet.zip())
            .await
            .map_err(internal)??;
        tokio::fs::write(&staged, bytes).await.map_err(internal)?;
        tokio::fs::rename(&staged, &out).await.map_err(internal)?;
        out
    };
    let db_result = app.db.lock().unwrap().execute(
        "INSERT INTO exports(id,path,created_at) VALUES(?1,?2,?3)",
        params![id, path.to_string_lossy(), now()],
    );
    if let Err(e) = db_result {
        let _ = tokio::fs::remove_file(&path).await;
        return Err(internal(e));
    }
    Ok(Json(json!({
        "id": id,
        "url": format!("/api/exports/{id}"),
        "path": path,
        "format": format.as_str(),
    }))
    .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn persisted_order_and_invalid_updates_preserve_the_basket() {
        let dir = tempfile::tempdir().unwrap();
        let db = Connection::open_in_memory().unwrap();
        init_db(&db).unwrap();
        for (id, s) in [("a", "9702"), ("b", "9702"), ("c", "9708")] {
            db.execute(
                "INSERT INTO questions VALUES(?1,?2,?3)",
                params![
                    id,
                    s,
                    json!({"id":id,"subject":s,"kind":"real"}).to_string()
                ],
            )
            .unwrap();
        }
        let app = App {
            db: Arc::new(Mutex::new(db)),
            data: dir.path().into(),
            root: dir.path().into(),
        };
        let Json(empty) = get(
            State(app.clone()),
            Query(bank::Filters::from([("subject".into(), "9702".into())])),
        )
        .await
        .unwrap();
        assert_eq!(empty["ids"], json!([]));
        let _ = save(
            State(app.clone()),
            Json(json!({"subject":"9702","ids":["b","a"]})),
        )
        .await
        .unwrap();
        assert!(save(
            State(app.clone()),
            Json(json!({"subject":"9702","ids":["a","c"]}))
        )
        .await
        .is_err());
        assert!(save(
            State(app.clone()),
            Json(json!({"subject":"9702","ids":["a","a"]}))
        )
        .await
        .is_err());
        let Json(b) = get(
            State(app.clone()),
            Query(bank::Filters::from([("subject".into(), "9702".into())])),
        )
        .await
        .unwrap();
        assert_eq!(b["ids"], json!(["b", "a"]));
        assert_eq!(b["questions"][0]["id"], "b");
        assert_eq!(b["questions"][1]["id"], "a");
        let Json(all) = get(
            State(app),
            Query(bank::Filters::from([("all".into(), "true".into())])),
        )
        .await
        .unwrap();
        assert_eq!(all["baskets"]["9702"].as_array().unwrap().len(), 2);
    }
}
