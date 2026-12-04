use super::*;
pub fn overlay(subject: &str, p: &mut Value) {
    let Some(pack) = packs::get(subject) else {
        return;
    };
    let id = p["tag_id"].as_str().unwrap_or("").to_owned();
    let entry = &pack.syllabus["points"][&id];
    if entry.is_null() {
        return;
    }
    let chapter = p["syllabus_ref"]
        .as_str()
        .unwrap_or("")
        .split('.')
        .next()
        .unwrap_or("")
        .to_owned();
    if p["topic"].is_null() || p["topic"] == p["topic_cn"] {
        if let Some(en) = pack.syllabus["chaptersEn"][&chapter].as_str() {
            p["topic"] = json!(en);
        }
    }
    if let Some(cn) = pack.syllabus["chapters"][&chapter].as_str() {
        p["original_topic_cn"] = p["topic_cn"].clone();
        p["topic_cn"] = json!(format!("{chapter} {cn}"));
    }
    p["original_knowledge_point_en"] = p["knowledge_point_en"].clone();
    p["original_knowledge_point_cn"] = p["knowledge_point_cn"].clone();
    p["knowledge_point_en"] = entry["en"].clone();
    p["knowledge_point_cn"] = entry["cn"].clone();
    p["syllabus_page"] = entry["page"].clone();
    p["syllabus_source"] = pack.syllabus["source"].clone();
    p["syllabus_sha256"] = pack.syllabus["sourceSha256"].clone();
    p["translation_note"] = pack.syllabus["translationNote"].clone();
}
pub async fn source(
    State(_app): State<App>,
    Path(subject): Path<String>,
) -> Result<Response, ApiError> {
    let p = packs::get(&subject).ok_or_else(|| bad("学科包未安装"))?;
    let bytes = tokio::fs::read(p.dir.join("syllabus.pdf"))
        .await
        .map_err(|_| err(StatusCode::NOT_FOUND, "本地考纲副本不存在"))?;
    Ok((
        [
            ("content-type", "application/pdf"),
            ("content-disposition", "inline"),
        ],
        bytes,
    )
        .into_response())
}
