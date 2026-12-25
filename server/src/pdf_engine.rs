//! Existing PdfCraft engine, invoked by Rust; no custom PDF parser or renderer.
use super::*;
pub(super) fn source(app: &App, id: &str) -> Result<PathBuf, ApiError> {
    uuid::Uuid::parse_str(id).map_err(|_| bad("文件标识无效"))?;
    let path = app.data.join("files").join(format!("{id}.pdf"));
    if !path.is_file() {
        return Err(err(StatusCode::NOT_FOUND, "原 PDF 不存在"));
    }
    Ok(path)
}
fn binary(app: &App) -> PathBuf {
    if let Some(env_bin) = std::env::var_os("STUDY_PDFCRAFT_BIN") {
        return PathBuf::from(env_bin);
    }
    #[cfg(windows)]
    let candidates = [
        app.root.join("bin/pdfcraft-cli.exe"),
        app.root.join(".toolchain/pdfcraft-cli/bin/pdfcraft-cli.exe"),
        app.root.join(".toolchain/pdfcraft-cli/pdfcraft-cli.exe"),
    ];
    #[cfg(not(windows))]
    let candidates = [
        app.root
            .join(".toolchain/pdfcraft-cli/bin/pdfcraft-cli-0.20.0-macos-universal/pdfcraft-cli"),
        app.root.join("bin/pdfcraft-cli"),
        app.root.join(".toolchain/pdfcraft-cli/pdfcraft-cli"),
    ];
    for candidate in &candidates {
        if candidate.is_file() {
            return candidate.clone();
        }
    }
    candidates[0].clone()
}
pub(crate) fn is_ready(app: &App) -> bool {
    binary(app).is_file()
}
pub(crate) async fn run(
    app: &App,
    args: &[std::ffi::OsString],
) -> Result<std::process::Output, ApiError> {
    run_with_binary(&binary(app), args, std::time::Duration::from_secs(45)).await
}
async fn run_with_binary(
    bin: &std::path::Path,
    args: &[std::ffi::OsString],
    timeout: std::time::Duration,
) -> Result<std::process::Output, ApiError> {
    let mut cmd = tokio::process::Command::new(bin);
    cmd.args(args).kill_on_drop(true);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = tokio::time::timeout(timeout, cmd.output())
        .await
        .map_err(|_| {
            err_detail(
                StatusCode::REQUEST_TIMEOUT,
                "PDF 页面处理超时，请打开原文核对",
                "PDF_ENGINE_TIMEOUT",
                true,
                Some("PDF 渲染超时，请点击重试或直接打开完整原卷。"),
            )
        })?
        .map_err(|_| {
            err_detail(
                StatusCode::SERVICE_UNAVAILABLE,
                "本地 PDF 引擎尚未就绪，可使用兼容预览",
                "PDF_ENGINE_UNAVAILABLE",
                false,
                Some("本地 PDF 引擎未就绪，请检查 PdfCraft 安装或使用完整原卷预览。"),
            )
        })?;
    if !out.status.success() {
        eprintln!(
            "PdfCraft error: {} {}",
            String::from_utf8_lossy(&out.stderr)
                .chars()
                .take(1000)
                .collect::<String>(),
            String::from_utf8_lossy(&out.stdout)
                .chars()
                .take(1000)
                .collect::<String>()
        );
        return Err(err_detail(
            StatusCode::UNPROCESSABLE_ENTITY,
            "PDF 引擎无法处理该页，请打开原文核对",
            "PDF_PAGE_UNPROCESSABLE",
            false,
            Some("该 PDF 页面可能存在格式异常，请打开完整原卷核对。"),
        ));
    }
    Ok(out)
}
pub(crate) async fn report(app: &App, steps: Value) -> Result<Value, ApiError> {
    let dir = app.data.join("renders");
    std::fs::create_dir_all(&dir).map_err(internal)?;
    let script = dir.join(format!("inspect-{}.json", uuid::Uuid::new_v4()));
    std::fs::write(&script, serde_json::to_vec(&steps).map_err(internal)?).map_err(internal)?;
    let out = run(
        app,
        &[
            "run".into(),
            "--script".into(),
            script.clone().into_os_string(),
            "--report".into(),
        ],
    )
    .await;
    let _ = std::fs::remove_file(script);
    let out = out?;
    let v: Value = serde_json::from_slice(&out.stdout).map_err(internal)?;
    if v["ok"] != true
        || v["steps"]
            .as_array()
            .is_none_or(|s| s.iter().any(|s| s["status"] != "ok"))
    {
        return Err(err_detail(
            StatusCode::BAD_REQUEST,
            "PDF 文字层无法完整读取，请查看原件",
            "PDF_TEXT_LAYER_UNREADABLE",
            false,
            Some("该 PDF 页面文字层不完整或为扫描件，请直接查看原卷。"),
        ));
    }
    Ok(v)
}
pub(crate) async fn stimulus_available(app: &App, id: &str) -> Result<bool, ApiError> {
    let path = source(app, id)?;
    let dir = app.data.join("renders");
    std::fs::create_dir_all(&dir).map_err(internal)?;
    let cache = dir.join(format!("stimulus-{id}-pdfcraft-0.20.0.json"));
    if let Ok(bytes) = std::fs::read(&cache) {
        if let Ok(v) = serde_json::from_slice::<Value>(&bytes) {
            if let Some(ok) = v["available"].as_bool() {
                return Ok(ok);
            }
        }
    }
    let output = run(app, &["text".into(), path.into_os_string()]).await?;
    let text = String::from_utf8_lossy(&output.stdout).to_lowercase();
    let available =
        text.len() > 300 && !text.contains("content removed") && !text.contains("uhpryhg");
    std::fs::write(cache,serde_json::to_vec(&json!({"available":available,"engine":"PdfCraft 0.20.0","basis":"Full source text checked for the original omitted-content markers; uncertain text excluded."})).map_err(internal)?).map_err(internal)?;
    Ok(available)
}
pub async fn focus(
    State(app): State<App>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let q = get_question(&app, &id)?;
    let version=format!("focus-v3:{:x}",Sha256::digest(q.to_string()));
    {
      let db=app.db.lock().unwrap();
      if let Some(s)=db.query_row("SELECT geometry FROM question_focus WHERE question_id=?1 AND version=?2",params![id,version],|r|r.get::<_,String>(0)).optional().map_err(internal)?{return Ok(Json(serde_json::from_str(&s).map_err(internal)?))}
    }
    let result=locate(&app,&q).await?;
    if result.0["located"]==true {
       app.db.lock().unwrap().execute("INSERT OR REPLACE INTO question_focus VALUES(?1,?2,?3)",params![id,version,result.0.to_string()]).map_err(internal)?;
    }
    Ok(result)
}
async fn locate(app:&App,q:&Value)->Result<Json<Value>,ApiError>{
    let number = q["question_no"]
        .as_str()
        .unwrap_or("")
        .split('(')
        .next()
        .unwrap_or("");
    let page = q["qp_pages"]
        .as_array()
        .and_then(|p| p.first())
        .and_then(Value::as_u64);
    let Some(page) = page else {
        return focus_fallback(&app, &q).await;
    };
    if number.parse::<u16>().is_err() || page == 0 || page > 500 {
        return focus_fallback(&app, &q).await;
    }
    let Some(file_id) = q["qp_file_id"].as_str() else {
        return focus_fallback(&app, &q).await;
    };
    let input = source(&app, file_id)?;
    let dir = app.data.join("renders");
    std::fs::create_dir_all(&dir).map_err(internal)?;
    let script = dir.join(format!("focus-{}.json", uuid::Uuid::new_v4()));
    let steps = json!([{"tool":"doc_open","args":{"path":input}},{"tool":"text_find","args":{"doc":1,"query":number,"start_page":page,"limit":500}}]);
    std::fs::write(&script, serde_json::to_vec(&steps).map_err(internal)?).map_err(internal)?;
    let result = run(
        &app,
        &[
            "run".into(),
            "--script".into(),
            script.clone().into_os_string(),
            "--report".into(),
        ],
    )
    .await;
    let _ = std::fs::remove_file(&script);
    let Ok(output) = result else {
        return focus_fallback(&app, &q).await;
    };
    let report: Value = serde_json::from_slice(&output.stdout).map_err(internal)?;
    let found = &report["steps"][1]["result"][0];
    if found["complete"] != true || found["warning_count"].as_u64().unwrap_or(1) > 0 {
        return focus_fallback(&app, &q).await;
    }
    let matches: Vec<&Value> = found["matches"]
        .as_array()
        .map(|ms| {
            ms.iter()
                .filter(|m| {
                    m["page"].as_u64() == Some(page)
                        && m["text"].as_str() == Some(number)
                        && m["rects"].as_array().is_some_and(|r| r.len() == 1)
                        && m["rects"][0][0]
                            .as_f64()
                            .is_some_and(|x| (20.0..=100.0).contains(&x))
                        && m["rects"][0][1].as_f64().is_some_and(|y| y > 36.0)
                })
                .collect()
        })
        .unwrap_or_default();
    if matches.len() != 1 {
        return focus_fallback(&app, &q).await;
    }
    // A preview can trim before the next unique question label on this same
    // page; otherwise retain the page below this start, including diagrams.
    let extra = report_page_geometry(&app, &input, page, number).await;
    let mut result = json!({"located":true,"page":page,"questionNo":number,"y":matches[0]["rects"][0][1],"renderDpi":192,"method":"unique_source_text_position"});
    if let Ok((width, height, end)) = extra {
        result["pageWidth"] = json!(width);
        result["pageHeight"] = json!(height);
        result["endY"] = json!(end);
    }
    Ok(Json(result))
}
async fn focus_fallback(app: &App, q: &Value) -> Result<Json<Value>, ApiError> {
    let fallback = async {
        let id = q["qp_file_id"].as_str().ok_or_else(|| bad("缺少原卷"))?;
        let path = source(app, id)?;
        native_assembler::preview_focus(app, q, &path).await
    };
    match tokio::time::timeout(std::time::Duration::from_secs(8), fallback).await {
        Ok(Ok(v)) => Ok(Json(v)),
        _ => Ok(Json(json!({"located":false}))),
    }
}
async fn report_page_geometry(
    app: &App,
    input: &std::path::Path,
    page: u64,
    number: &str,
) -> Result<(f64, f64, f64), ApiError> {
    let next = number.parse::<u32>().map_err(internal)? + 1;
    let r=report(app,json!([
        {"tool":"doc_open","args":{"path":input}},
        {"tool":"doc_info","args":{"doc":1}},
        {"tool":"text_find","args":{"doc":1,"query":next.to_string(),"start_page":page,"limit":500}}
    ])).await?;
    let p = &r["steps"][1]["result"][0]["pages"][page as usize - 1];
    let w = p["width"].as_f64().ok_or_else(|| bad("原页宽度缺失"))?;
    let h = p["height"].as_f64().ok_or_else(|| bad("原页高度缺失"))?;
    let found = &r["steps"][2]["result"][0];
    let ys = found["matches"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| {
            m["page"] == page
                && m["text"] == next.to_string()
                && m["rects"].as_array().is_some_and(|r| r.len() == 1)
                && m["rects"][0][0]
                    .as_f64()
                    .is_some_and(|x| (20.0..=100.0).contains(&x))
        })
        .filter_map(|m| m["rects"][0][1].as_f64())
        .collect::<Vec<_>>();
    let end =
        if found["complete"] == true && found["warning_count"].as_u64() == Some(0) && ys.len() == 1
        {
            (ys[0] - 7.).max(0.)
        } else {
            h
        };
    Ok((w, h, end))
}
pub async fn info(State(app): State<App>, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    let path = source(&app, &id)?;
    let out = run(&app, &["info".into(), path.into_os_string()]).await?;
    let info: Value = serde_json::from_slice(&out.stdout).map_err(internal)?;
    Ok(Json(
        json!({"pages":info["pdf_pages"].as_u64().or_else(||info["pages"].as_u64()),"engine":"PdfCraft","version":"0.20.0"}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn run_with_binary_emits_unavailable_code_for_missing_binary() {
        let missing = PathBuf::from("/nonexistent-1question-pdfcraft-binary");
        let (status, Json(v)) =
            run_with_binary(&missing, &[], std::time::Duration::from_secs(1))
                .await
                .unwrap_err();
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(v["code"], "PDF_ENGINE_UNAVAILABLE");
        assert_eq!(v["retryable"], false);
        assert!(v["error"].as_str().is_some_and(|s| !s.is_empty()));
        assert!(v["hint"].as_str().is_some_and(|s| !s.is_empty()));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn run_with_binary_emits_timeout_and_unprocessable_codes() {
        let (status, Json(v)) = run_with_binary(
            std::path::Path::new("/bin/sleep"),
            &["2".into()],
            std::time::Duration::from_millis(20),
        )
        .await
        .unwrap_err();
        assert_eq!(status, StatusCode::REQUEST_TIMEOUT);
        assert_eq!(v["code"], "PDF_ENGINE_TIMEOUT");
        assert_eq!(v["retryable"], true);
        assert!(v["hint"].as_str().is_some_and(|s| !s.is_empty()));

        let (status, Json(v)) = run_with_binary(
            std::path::Path::new("/bin/sh"),
            &["-c".into(), "exit 1".into()],
            std::time::Duration::from_secs(2),
        )
        .await
        .unwrap_err();
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(v["code"], "PDF_PAGE_UNPROCESSABLE");
        assert_eq!(v["retryable"], false);
        assert!(v["hint"].as_str().is_some_and(|s| !s.is_empty()));
    }
}

