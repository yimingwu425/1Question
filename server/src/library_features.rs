use super::*;
use std::collections::{BTreeMap, HashSet};

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CoverageQuery {
    subject: Option<String>,
    paper_type: Option<String>,
    year_from: Option<i64>,
    year_to: Option<i64>,
}
struct Bucket {
    meta: Value,
    questions: HashSet<String>,
    years: HashSet<i64>,
    marks: f64,
}
fn rounded(x: f64, digits: i32) -> f64 {
    let m = 10_f64.powi(digits);
    (x * m).round() / m
}
fn chapter(v: &Value) -> i64 {
    v["syllabus_ref"]
        .as_str()
        .unwrap_or("")
        .split('.')
        .next()
        .unwrap_or("")
        .parse()
        .unwrap_or(0)
}
fn title(v: &Value) -> &str {
    v["topic_cn"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| v["topic"].as_str())
        .unwrap_or("未归类")
}

fn summarize(subject: &str, qs: &[Value], catalog: &[Value], filter: &CoverageQuery) -> Value {
    let mut points: BTreeMap<String, Bucket> = BTreeMap::new();
    for p in catalog {
        if let Some(id) = p["tag_id"].as_str() {
            points.insert(
                id.into(),
                Bucket {
                    meta: p.clone(),
                    questions: HashSet::new(),
                    years: HashSet::new(),
                    marks: 0.0,
                },
            );
        }
    }
    let mut chapter_questions: BTreeMap<i64, HashSet<String>> = BTreeMap::new();
    let mut sample_questions = 0;
    let mut sample_marks = 0.0;
    let mut papers = HashSet::new();
    let mut unmatched = 0;
    let mut sample_years = Vec::new();
    for q in qs {
        let year = q["year"].as_i64();
        if filter
            .paper_type
            .as_ref()
            .is_some_and(|p| q["paper_type"].as_str() != Some(p.as_str()))
        {
            continue;
        }
        if filter.year_from.is_some_and(|a| year.is_none_or(|y| y < a))
            || filter.year_to.is_some_and(|b| year.is_none_or(|y| y > b))
        {
            continue;
        }
        sample_questions += 1;
        sample_marks += q["marks"].as_f64().unwrap_or(0.0);
        if let Some(p) = q["source"].as_str() {
            papers.insert(p.to_owned());
        }
        if let Some(y) = year {
            sample_years.push(y);
        }
        let id = q["id"].as_str().unwrap_or("").to_owned();
        let mut has_tag = false;
        if let Some(tags) = q["legacy_metadata"]["tags"].as_array() {
            for tag in tags {
                if let Some(b) = tag["tag_id"].as_str().and_then(|key| points.get_mut(key)) {
                    has_tag = true;
                    b.questions.insert(id.clone());
                    if let Some(y) = year {
                        b.years.insert(y);
                    }
                    b.marks += tag["weighted_marks_for_tag"].as_f64().unwrap_or(0.0);
                    chapter_questions
                        .entry(chapter(&b.meta))
                        .or_default()
                        .insert(id.clone());
                }
            }
        }
        if !has_tag {
            unmatched += 1;
        }
    }
    let grand: f64 = points.values().map(|p| p.marks).sum();
    let mut rows:Vec<Value>=points.iter().map(|(id,b)|json!({
        "tagId":id,"syllabusRef":b.meta["syllabus_ref"],"chapter":chapter(&b.meta),
        "topic":b.meta["topic"],"topicCn":b.meta["topic_cn"],"knowledgePointCn":b.meta["knowledge_point_cn"],"knowledgePointEn":b.meta["knowledge_point_en"],"originalKnowledgePointEn":b.meta["original_knowledge_point_en"],"originalKnowledgePointCn":b.meta["original_knowledge_point_cn"],"syllabusPage":b.meta["syllabus_page"],"syllabusSource":b.meta["syllabus_source"],"translationNote":b.meta["translation_note"],
        "questionCount":b.questions.len(),"marksTotal":rounded(b.marks,3),"marksPct":if grand>0.0{rounded(b.marks/grand*100.0,2)}else{0.0},
        "yearFirst":b.years.iter().min(),"yearLast":b.years.iter().max(),"yearsPresent":b.years.len()
    })).collect();
    rows.sort_by(|a, b| {
        b["marksTotal"]
            .as_f64()
            .partial_cmp(&a["marksTotal"].as_f64())
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a["tagId"].as_str().cmp(&b["tagId"].as_str()))
    });
    let mut chapters: BTreeMap<i64, Value> = BTreeMap::new();
    for b in points.values() {
        let c = chapter(&b.meta);
        let v=chapters.entry(c).or_insert_with(||json!({"chapter":c,"title":title(&b.meta),"titleEn":b.meta["topic"],"titleCn":b.meta["topic_cn"],"pointCount":0,"seenPointCount":0,"questionCount":chapter_questions.get(&c).map_or(0,|x|x.len()),"marksTotal":0.0}));
        v["pointCount"] = json!(v["pointCount"].as_u64().unwrap() + 1);
        if !b.questions.is_empty() {
            v["seenPointCount"] = json!(v["seenPointCount"].as_u64().unwrap() + 1);
        }
        v["marksTotal"] = json!(v["marksTotal"].as_f64().unwrap() + b.marks);
    }
    let mut chapters: Vec<Value> = chapters
        .into_values()
        .map(|mut c| {
            let m = c["marksTotal"].as_f64().unwrap();
            c["marksTotal"] = json!(rounded(m, 3));
            c["marksPct"] = json!(if grand > 0.0 {
                rounded(m / grand * 100.0, 2)
            } else {
                0.0
            });
            c
        })
        .collect();
    chapters.sort_by(|a, b| {
        b["marksTotal"]
            .as_f64()
            .partial_cmp(&a["marksTotal"].as_f64())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    json!({"subject":subject,"sample":{"questions":sample_questions,"papers":papers.len(),"marks":rounded(sample_marks,3),"yearFirst":sample_years.iter().min(),"yearLast":sample_years.iter().max()},"chapters":chapters,"points":rows,"taggedMarks":rounded(grand,3),"unclassifiedQuestions":unmatched,"basis":"原题库标签的加权分值；同一道题可关联多个考点，章节题数不相加。占比是样本分布，不是未来出题概率。"})
}

fn coverage_sql(
    db: &Connection,
    subject: &str,
    catalog: &[Value],
    filter: &CoverageQuery,
) -> Result<Value, ApiError> {
    let mut args = vec![subject.to_string()];
    let mut terms = vec!["b.subject=?1".to_string()];
    for (col, val) in [
        ("b.paper_type=", filter.paper_type.clone()),
        ("b.year>=", filter.year_from.map(|n| n.to_string())),
        ("b.year<=", filter.year_to.map(|n| n.to_string())),
    ] {
        if let Some(v) = val {
            args.push(v);
            terms.push(format!("{col}?{}", args.len()));
        }
    }
    let cond = terms.join(" AND ");
    let from = format!("FROM bank_index b WHERE {cond}");
    let stats=db.query_row(&format!("SELECT count(*),count(distinct source),coalesce(sum(marks),0),min(year),max(year) {from}"),rusqlite::params_from_iter(&args),|r|Ok(json!({"questions":r.get::<_,i64>(0)?,"papers":r.get::<_,i64>(1)?,"marks":rounded(r.get::<_,f64>(2)?,3),"yearFirst":r.get::<_,Option<i64>>(3)?,"yearLast":r.get::<_,Option<i64>>(4)?}))).map_err(internal)?;
    let joined=format!("FROM bank_index b JOIN question_tags t ON t.question_id=b.id JOIN syllabus_points s ON s.tag_id=t.tag_id AND s.subject=b.subject WHERE {cond}");
    let classified: i64 = db
        .query_row(
            &format!("SELECT count(distinct b.id) {joined}"),
            rusqlite::params_from_iter(&args),
            |r| r.get(0),
        )
        .map_err(internal)?;
    let mut st=db.prepare(&format!("SELECT t.tag_id,count(distinct b.id),coalesce(sum(t.weighted_marks),0),min(year),max(year),count(distinct year) {joined} GROUP BY t.tag_id")).map_err(internal)?;
    let map = st
        .query_map(rusqlite::params_from_iter(&args), |r| {
            Ok((
                r.get::<_, String>(0)?,
                (
                    r.get::<_, i64>(1)?,
                    r.get::<_, f64>(2)?,
                    r.get::<_, Option<i64>>(3)?,
                    r.get::<_, Option<i64>>(4)?,
                    r.get::<_, i64>(5)?,
                ),
            ))
        })
        .map_err(internal)?
        .collect::<rusqlite::Result<BTreeMap<_, _>>>()
        .map_err(internal)?;
    let mut st = db
        .prepare(&format!(
            "SELECT cast(t.syllabus_ref as integer),count(distinct b.id) {joined} GROUP BY 1"
        ))
        .map_err(internal)?;
    let chapter_counts = st
        .query_map(rusqlite::params_from_iter(&args), |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
        })
        .map_err(internal)?
        .collect::<rusqlite::Result<BTreeMap<_, _>>>()
        .map_err(internal)?;
    let grand = map.values().map(|x| x.1).sum::<f64>();
    let pct = |m: f64| {
        if grand > 0. {
            rounded(m / grand * 100., 2)
        } else {
            0.
        }
    };
    // Reuse the shared presentation shape/translated catalogue; no question JSON is loaded.
    let mut report = summarize(subject, &[], catalog, filter);
    report["sample"] = stats;
    report["unclassifiedQuestions"] =
        json!(report["sample"]["questions"].as_i64().unwrap() - classified);
    report["taggedMarks"] = json!(rounded(grand, 3));
    let mut chapters: BTreeMap<i64, (i64, f64)> = BTreeMap::new();
    let points = report["points"].as_array_mut().unwrap();
    for row in points.iter_mut() {
        if let Some(&(count, marks, first, last, years)) =
            map.get(row["tagId"].as_str().unwrap_or(""))
        {
            row["questionCount"] = json!(count);
            row["marksTotal"] = json!(rounded(marks, 3));
            row["marksPct"] = json!(pct(marks));
            row["yearFirst"] = json!(first);
            row["yearLast"] = json!(last);
            row["yearsPresent"] = json!(years);
            let v = chapters
                .entry(row["chapter"].as_i64().unwrap_or(0))
                .or_default();
            v.0 += 1;
            v.1 += marks;
        }
    }
    points.sort_by(|a, b| {
        b["marksTotal"]
            .as_f64()
            .partial_cmp(&a["marksTotal"].as_f64())
            .unwrap()
            .then_with(|| a["tagId"].as_str().cmp(&b["tagId"].as_str()))
    });
    let cs = report["chapters"].as_array_mut().unwrap();
    for c in cs.iter_mut() {
        let key = c["chapter"].as_i64().unwrap_or(0);
        let (seen, marks) = chapters.get(&key).copied().unwrap_or_default();
        c["seenPointCount"] = json!(seen);
        c["marksTotal"] = json!(rounded(marks, 3));
        c["marksPct"] = json!(pct(marks));
        c["questionCount"] = json!(chapter_counts.get(&key).copied().unwrap_or(0));
    }
    cs.sort_by(|a, b| {
        b["marksTotal"]
            .as_f64()
            .partial_cmp(&a["marksTotal"].as_f64())
            .unwrap()
    });
    Ok(report)
}

type CoverageCacheKey = (
    String,
    u64,
    i64,
    String,
    Option<String>,
    Option<i64>,
    Option<i64>,
);
static COVERAGE_CACHE: std::sync::LazyLock<
    Mutex<std::collections::HashMap<CoverageCacheKey, Value>>,
> = std::sync::LazyLock::new(Default::default);

pub async fn coverage(
    State(app): State<App>,
    Query(filter): Query<CoverageQuery>,
) -> Result<Json<Value>, ApiError> {
    let default_subject = packs::default_code();
    let subject = filter.subject.as_deref().unwrap_or(&default_subject);
    if packs::get(subject).is_none() {
        return Err(bad("请选择已安装的学科"));
    }
    if filter
        .paper_type
        .as_ref()
        .is_some_and(|p| packs::get(subject).is_none_or(|pack| pack.rules[p].is_null()))
    {
        return Err(bad("卷别无效"));
    }
    if [filter.year_from, filter.year_to]
        .into_iter()
        .flatten()
        .any(|y| !(1990..=2100).contains(&y))
        || filter
            .year_from
            .zip(filter.year_to)
            .is_some_and(|(a, b)| a > b)
    {
        return Err(bad("年份范围无效"));
    }
    let db = app.db.lock().unwrap();
    let token = bank::db_cache_token(&db);
    if let Some((ref inst, chg, ver)) = token {
        let key = (
            inst.clone(),
            chg,
            ver,
            subject.to_owned(),
            filter.paper_type.clone(),
            filter.year_from,
            filter.year_to,
        );
        if let Some(cached) = COVERAGE_CACHE.lock().unwrap().get(&key) {
            return Ok(Json(cached.clone()));
        }
    }
    fn read(db: &Connection, sql: &str, subject: &str) -> Result<Vec<Value>, ApiError> {
        let mut st = db.prepare(sql).map_err(internal)?;
        let rows = st
            .query_map([subject], |r| r.get::<_, String>(0))
            .map_err(internal)?;
        rows.map(|s| serde_json::from_str(&s.map_err(internal)?).map_err(internal))
            .collect()
    }
    let mut catalog = read(
        &db,
        "SELECT data FROM syllabus_points WHERE subject=?1",
        subject,
    )?;
    for p in &mut catalog {
        syllabus::overlay(subject, p);
    }
    if catalog.is_empty() {
        return Err(err(
            StatusCode::SERVICE_UNAVAILABLE,
            "考纲目录尚未迁入，请完成本地迁移",
        ));
    }
    let report = coverage_sql(&db, subject, &catalog, &filter)?;
    if let Some((inst, chg, ver)) = token {
        let mut cache = COVERAGE_CACHE.lock().unwrap();
        if cache.len() >= 32 {
            cache.clear();
        }
        cache.insert(
            (
                inst,
                chg,
                ver,
                subject.to_owned(),
                filter.paper_type.clone(),
                filter.year_from,
                filter.year_to,
            ),
            report.clone(),
        );
    }
    Ok(Json(report))
}

pub async fn compose(
    State(app): State<App>,
    Json(input): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let layout = composition_layout(&input["layout"])?;
    let mut plan = composer::generate(&app, &input).await?;
    plan["layout"] = layout;
    store_plan(&app, plan)
}

// Keep the Unicode White_Space trim in sync with the composer form. Format
// characters (including BOM and ZWJ) are not whitespace or control characters.
pub(crate) fn layout_subtitle(value: &Value) -> Result<&str, ApiError> {
    let raw = match value {
        Value::Null => "",
        Value::String(s) => s,
        _ => return Err(bad("副标题必须是文本")),
    };
    let subtitle = raw.trim();
    if subtitle.chars().count() > 100 || raw.chars().any(char::is_control) {
        return Err(bad("副标题最多 100 字且不能包含控制字符"));
    }
    Ok(subtitle)
}

pub(crate) fn composition_layout(input: &Value) -> Result<Value, ApiError> {
    if !input.is_null() && !input.is_object() {
        return Err(bad("排版配置格式无效"));
    }
    let style = input["style"].as_str().unwrap_or("exam");
    if !["compact", "exam", "wide"].contains(&style)
        || (!input["style"].is_null() && !input["style"].is_string())
        || (!input["cover"].is_null() && !input["cover"].is_boolean())
    {
        return Err(bad("排版模式或封面配置无效"));
    }
    let subtitle = layout_subtitle(&input["subtitle"])?;
    let minutes = input["minutes"].as_u64();
    if !input["minutes"].is_null() && minutes.is_none_or(|v| !(1..=480).contains(&v)) {
        return Err(bad("建议时间应为 1–480 分钟的整数"));
    }
    Ok(
        json!({"style":style,"cover":input["cover"].as_bool().unwrap_or(true),"subtitle":subtitle,"minutes":minutes}),
    )
}

pub(crate) fn store_plan(app: &App, mut plan: Value) -> Result<Json<Value>, ApiError> {
    let id = uuid::Uuid::new_v4().to_string();
    let dto = public_plan(app, &id, &plan)?;
    let dir = app.data.join("compositions");
    std::fs::create_dir_all(&dir).map_err(internal)?;
    plan["createdAt"] = json!(now());
    let path = dir.join(format!("{id}.json"));
    let mut tmp = tempfile::NamedTempFile::new_in(&dir).map_err(internal)?;
    serde_json::to_writer(&mut tmp, &plan).map_err(internal)?;
    tmp.persist(&path).map_err(internal)?;
    history::trim(&dir, false, 200, |p| p == path).map_err(internal)?;
    Ok(dto)
}
fn public_plan(app: &App, id: &str, plan: &Value) -> Result<Json<Value>, ApiError> {
    if plan["questions"].as_array().is_none_or(|q| q.is_empty()) {
        return Err(bad("没有满足条件的题目，请扩大范围"));
    }
    let mut ids = BTreeMap::new();
    {
        let db = app.db.lock().unwrap();
        let mut st=db.prepare("SELECT id FROM bank_index WHERE subject=?1 AND source=?2 AND question_no=?3 ORDER BY id LIMIT 1").map_err(internal)?;
        let subject = plan["filters"]["subject"].as_str().unwrap_or("");
        for item in plan["questions"].as_array().into_iter().flatten() {
            let members = item["members"].as_array().into_iter().flatten();
            let replacements = item["replacementCandidates"]
                .as_array()
                .into_iter()
                .flatten();
            for q in std::iter::once(&item["question"])
                .chain(members)
                .chain(replacements)
            {
                if q["id"].is_string() {
                    continue;
                }
                let paper = q["paperId"].as_str().unwrap_or("");
                let num = q["questionRef"].as_str().unwrap_or("");
                let key = format!("{paper}::{num}");
                if ids.contains_key(&key) {
                    continue;
                }
                if let Some(id) = st
                    .query_row(params![subject, paper, num], |r| r.get::<_, String>(0))
                    .optional()
                    .map_err(internal)?
                {
                    ids.insert(key, id);
                }
            }
        }
    }
    let brief = |q: &Value| {
        let key = format!(
            "{}::{}",
            q["paperId"].as_str().unwrap_or(""),
            q["questionRef"].as_str().unwrap_or("")
        );
        let id = q["id"]
            .as_str()
            .or_else(|| ids.get(&key).map(String::as_str));
        json!({"id":id,"paperId":q["paperId"],"questionRef":q["questionRef"],"marks":q["marksTotal"],"year":q["year"],"topic":q["knowledgePointCn"]})
    };
    let questions: Vec<Value> = plan["questions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            let mut q = brief(&item["question"]);
            q["key"] = item["key"].clone();
            q["locked"] = json!(item["locked"] == true);
            q["section"] = item["section"].clone();
            q["members"] = json!(item["members"].as_array().map_or(0, |m| m.len()));
            q["previewQuestions"] = json!(item["members"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|member| {
                    let preview = brief(member);
                    preview["id"].is_string().then(|| {
                        json!({
                            "id":preview["id"], "questionRef":preview["questionRef"],
                        })
                    })
                })
                .collect::<Vec<_>>());
            q["replacementCandidates"] = json!(item["replacementCandidates"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|q| brief(q))
                .collect::<Vec<_>>());
            q
        })
        .collect();
    Ok(Json(
        json!({"id":id,"subject":plan["filters"]["subject"],"paperType":plan["paperType"],"mode":plan["mode"],"title":plan["title"],"layout":plan["layout"],"lockedQuestions":plan["lockedQuestions"],"lockedMarks":plan["lockedMarks"],"questions":questions,"actualQuestions":plan["actualQuestions"],"actualMarks":plan["actualMarks"],"printedMarks":plan["printedMarks"],"targetMarks":plan["targetMarks"],"exactTarget":plan["exactTarget"],"answerSections":plan["answerSections"],"warnings":plan["warnings"],"buckets":plan["buckets"],"excludedSummary":plan["excludedSummary"],"selectionEngine":"rust","downloadUrl":format!("/api/compositions/{id}/download")}),
    ))
}
pub async fn get_plan(
    State(app): State<App>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    uuid::Uuid::parse_str(&id).map_err(|_| bad("试卷标识无效"))?;
    let raw = tokio::fs::read(app.data.join("compositions").join(format!("{id}.json")))
        .await
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                err(StatusCode::NOT_FOUND, "选题方案不存在")
            } else {
                internal(e)
            }
        })?;
    let plan = serde_json::from_slice(&raw).map_err(internal)?;
    public_plan(&app, &id, &plan)
}
/// Edits create another immutable plan, so the reviewed original can always be restored.
pub async fn edit(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(input): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    uuid::Uuid::parse_str(&id).map_err(|_| bad("试卷标识无效"))?;
    let bytes = std::fs::read(app.data.join("compositions").join(format!("{id}.json")))
        .map_err(|_| err(StatusCode::NOT_FOUND, "选题方案不存在"))?;
    let mut plan: Value = serde_json::from_slice(&bytes).map_err(internal)?;
    let action = input["action"].as_str().unwrap_or("");
    if action == "layout" {
        plan["layout"] = composition_layout(&input["layout"])?;
        if let Some(title) = input["title"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if title.chars().count() > 120 {
                return Err(bad("试卷标题最多 120 字"));
            }
            plan["title"] = json!(title);
        }
        plan["parentId"] = json!(id);
        return store_plan(&app, plan);
    }
    let prevent_variants = plan["preventVariants"] != false;
    let has_sections = plan["answerSections"]
        .as_array()
        .is_some_and(|s| !s.is_empty());
    let index = input["index"]
        .as_u64()
        .ok_or_else(|| bad("缺少有效选题位置"))? as usize;
    let items = plan["questions"]
        .as_array_mut()
        .ok_or_else(|| bad("方案格式无效"))?;
    if index >= items.len() {
        return Err(bad("选题位置超出范围"));
    }
    if items[index]["locked"] == true && matches!(action, "remove" | "replace") {
        return Err(bad("这是必考锁定题。请先在本方案中解除锁定。"));
    }
    match action {
        "unlock" | "unlock_remove" => {
            if items[index]["locked"] != true {
                return Err(bad("这道题未在当前方案锁定"));
            }
            if action == "unlock_remove" {
                if items.len() <= 1 {
                    return Err(bad("练习至少保留一道题"));
                }
                items.remove(index);
            } else {
                items[index]["locked"] = json!(false);
            }
        }
        "move" => {
            let delta = input["delta"]
                .as_i64()
                .filter(|v| matches!(v, -1 | 1))
                .ok_or_else(|| bad("请指定上移或下移一位"))?;
            let next = (index as i64 + delta)
                .try_into()
                .ok()
                .filter(|&i: &usize| i < items.len())
                .ok_or_else(|| bad("选题位置超出范围"))?;
            if has_sections && items[index]["section"] != items[next]["section"] {
                return Err(bad("模拟试卷仅可在同一选答区内调整顺序"));
            }
            items.swap(index, next);
        }
        "remove" => {
            if items.len() <= 1 {
                return Err(bad("练习至少保留一道题"));
            }
            items.remove(index);
        }
        "replace" => {
            let q = get_question(
                &app,
                input["replacementId"]
                    .as_str()
                    .ok_or_else(|| bad("请选择替换题目"))?,
            )?;
            let replacement = items[index]["replacementCandidates"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|r| r["paperId"] == q["source"] && r["questionRef"] == q["question_no"])
                .cloned()
                .ok_or_else(|| bad("这道题不在同分值、同范围的替换列表中"))?;
            let members = replacement["__groupMembers"]
                .as_array()
                .cloned()
                .unwrap_or_else(|| vec![replacement.clone()]);
            let keys: HashSet<String> = items
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != index)
                .flat_map(|(_, item)| {
                    item["members"].as_array().into_iter().flatten().map(|m| {
                        format!(
                            "{}::{}",
                            m["paperId"].as_str().unwrap_or(""),
                            m["questionRef"].as_str().unwrap_or("")
                        )
                    })
                })
                .collect();
            if prevent_variants {
                let families: HashSet<_> = items
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != index)
                    .flat_map(|(_, item)| item["members"].as_array().into_iter().flatten())
                    .filter_map(composer::variant_family)
                    .collect();
                if members
                    .iter()
                    .filter_map(composer::variant_family)
                    .any(|family| families.contains(&family))
                    || composer::variant_family(&q).is_some_and(|f| families.contains(&f))
                {
                    return Err(bad("替换题与目前方案中的题目属于同一变体组"));
                }
            }
            if members.iter().any(|m| {
                keys.contains(&format!(
                    "{}::{}",
                    m["paperId"].as_str().unwrap_or(""),
                    m["questionRef"].as_str().unwrap_or("")
                ))
            }) {
                return Err(bad("替换题目已在当前方案中"));
            }
            let old = items[index].clone();
            let mut candidates = old["replacementCandidates"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            candidates.retain(|r| {
                !(r["paperId"] == replacement["paperId"]
                    && r["questionRef"] == replacement["questionRef"])
            });
            let mut previous = old["question"].clone();
            previous["__groupMembers"] = old["members"].clone();
            candidates.push(previous);
            items[index]["question"] = replacement.clone();
            items[index]["members"] = json!(members);
            items[index]["key"] = json!(format!(
                "{}::{}",
                replacement["paperId"].as_str().unwrap_or(""),
                replacement["questionRef"].as_str().unwrap_or("")
            ));
            items[index]["replacementCandidates"] = json!(candidates);
        }
        _ => return Err(bad("请选择排序、解除锁定、移除或同条件换题")),
    }
    composer::revise(&mut plan);
    plan["parentId"] = json!(id);
    store_plan(&app, plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_subtitle_trims_before_counting_and_preserves_format_characters() {
        let subtitle = "\u{feff}Class\u{200b} A\u{200d}";
        let input = json!({"subtitle": format!(" \u{3000}{subtitle}\u{a0} ")});
        let layout = composition_layout(&input).unwrap();
        assert_eq!(layout["subtitle"], subtitle);
        assert_eq!(composition_layout(&layout).unwrap(), layout);

        let boundary = "𠮷".repeat(100);
        let padded = json!(format!(" {boundary} "));
        assert_eq!(layout_subtitle(&padded).unwrap(), boundary);
        for invalid in [
            json!(format!("{boundary}X")),
            json!("\tClass A"),
            json!("A\u{85}"),
        ] {
            assert_eq!(
                layout_subtitle(&invalid).unwrap_err().0,
                StatusCode::BAD_REQUEST
            );
        }
    }

    #[tokio::test]
    async fn locked_items_require_explicit_edits_and_never_change_the_basket() {
        let dir = tempfile::tempdir().unwrap();
        let db = Connection::open_in_memory().unwrap();
        init_db(&db).unwrap();
        db.execute(
            "INSERT INTO baskets (subject, ids) VALUES ('9702', ?1)",
            [r#"["q1","q7"]"#],
        )
        .unwrap();
        let app = App {
            db: Arc::new(Mutex::new(db)),
            data: dir.path().into(),
            root: dir.path().into(),
        };
        let make = |n: usize, locked| {
            let q = json!({"id":format!("q{n}"),"paperId":"paper","questionRef":n.to_string(),"marksTotal":5});
            json!({"question":q,"members":[q],"key":format!("paper::{n}"),"locked":locked,"section":""})
        };
        let plan = json!({"filters":{"subject":"9702"},"paperType":"paper2","title":"Before",
            "targetMarks":10,"actualMarks":10,"printedMarks":10,"actualQuestions":2,"exactTarget":true,
            "questions":[make(1,true),make(2,false)],"warnings":[],"buckets":[],"answerSections":[]});
        let original = store_plan(&app, plan).unwrap().0;
        let id = original["id"].as_str().unwrap().to_owned();
        let (status, reopened) =
            crate::api_tests::call(&app, "GET", &format!("/api/compositions/{id}"), Value::Null)
                .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(reopened, original);
        let action = |input| edit(State(app.clone()), Path(id.clone()), Json(input));
        assert_eq!(
            action(json!({"action":"remove","index":0}))
                .await
                .unwrap_err()
                .0,
            StatusCode::BAD_REQUEST
        );
        let updated = action(json!({"action":"move","index":0,"delta":1}))
            .await
            .unwrap()
            .0;
        assert_ne!(updated["id"], id);
        assert_eq!(updated["lockedQuestions"], 1);
        assert_eq!(updated["lockedMarks"], 5.0);
        assert_eq!(updated["questions"][0]["id"], "q2");
        assert_eq!(updated["questions"][1]["id"], "q1");
        assert_eq!(updated["questions"][1]["locked"], true);
        assert_eq!(
            updated["questions"][1]["previewQuestions"],
            json!([{"id":"q1","questionRef":"1"}])
        );
        let unlocked = action(json!({"action":"unlock","index":0}))
            .await
            .unwrap()
            .0;
        assert_eq!(unlocked["lockedQuestions"], 0);
        assert_eq!(unlocked["lockedMarks"], 0.0);
        assert_eq!(unlocked["questions"][0]["locked"], false);
        assert_eq!(unlocked["actualMarks"], 10.0);
        let removed = action(json!({"action":"unlock_remove","index":0}))
            .await
            .unwrap()
            .0;
        assert_eq!(removed["actualMarks"], 5.0);
        assert_eq!(removed["lockedQuestions"], 0);
        assert_eq!(removed["questions"].as_array().unwrap().len(), 1);
        assert_eq!(removed["exactTarget"], false);
        assert_eq!(
            action(json!({"action":"unlock_remove","index":1}))
                .await
                .unwrap_err()
                .0,
            StatusCode::BAD_REQUEST
        );
        let basket: String = app
            .db
            .lock()
            .unwrap()
            .query_row("SELECT ids FROM baskets WHERE subject='9702'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(basket, r#"["q1","q7"]"#);
        let original =
            std::fs::read(dir.path().join("compositions").join(format!("{id}.json"))).unwrap();
        let original: Value = serde_json::from_slice(&original).unwrap();
        assert_eq!(original["questions"][0]["question"]["id"], "q1");
        assert_eq!(original["questions"][0]["locked"], true);
        let mut one = original.clone();
        one["questions"].as_array_mut().unwrap().pop();
        let single = store_plan(&app, one).unwrap().0;
        assert_eq!(
            edit(
                State(app),
                Path(single["id"].as_str().unwrap().into()),
                Json(json!({"action":"unlock_remove","index":0}))
            )
            .await
            .unwrap_err()
            .0,
            StatusCode::BAD_REQUEST
        );
    }

    #[test]
    fn weights_and_unique_chapter_counts() {
        let catalog = vec![
            json!({"tag_id":"a","syllabus_ref":"1.1","topic":"Mechanics"}),
            json!({"tag_id":"b","syllabus_ref":"1.2","topic":"Mechanics"}),
            json!({"tag_id":"c","syllabus_ref":"2.1","topic":"Waves"}),
        ];
        let qs = vec![
            json!({"id":"q1","source":"paper","marks":4,"year":2025,"legacy_metadata":{"tags":[{"tag_id":"a","weighted_marks_for_tag":3},{"tag_id":"b","weighted_marks_for_tag":1}]}}),
        ];
        let r = summarize("9702", &qs, &catalog, &CoverageQuery::default());
        assert_eq!(r["sample"]["questions"], 1);
        assert_eq!(r["chapters"][0]["questionCount"], 1);
        assert_eq!(r["points"][0]["marksPct"], 75.0);
        assert_eq!(r["chapters"][1]["marksPct"], 0.0);
        assert_eq!(r["points"].as_array().unwrap().len(), 3);
    }
}
