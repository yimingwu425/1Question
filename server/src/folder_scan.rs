//! Lightweight, entirely local fallback: conservatively index intact question groups without syllabus tags.
use super::*;
use pdf_document::{Document, Page, Rect};
use qpack::{load_doc, question_for_bank, save_source, sha, source_name, text, Published};
use std::{collections::BTreeMap, fs, sync::OnceLock};

fn bottom(page: &Page) -> f64 {
    page.lines
        .iter()
        .filter_map(|l| {
            (l.rect.1 > 100.
                && [
                    "©",
                    "Copyright Acknowledgements",
                    "Permission to reproduce",
                    "BLANK PAGE",
                ]
                .iter()
                .any(|p| l.text.starts_with(p)))
            .then_some(l.rect.1 - 8.)
        })
        .fold(page.height - 45., f64::min)
}
fn orient(Rect(x0, y0, x1, y1): Rect, w: f64, h: f64, rotation: i64) -> Rect {
    match rotation.rem_euclid(360) {
        90 => Rect(h - y1, x0, h - y0, x1),
        180 => Rect(w - x1, h - y1, w - x0, h - y0),
        270 => Rect(y0, w - x1, y1, w - x0),
        _ => Rect(x0, y0, x1, y1),
    }
}
fn display(p: &Page) -> Page {
    let mut output = p.clone();
    if p.rotation.rem_euclid(180) != 0 {
        std::mem::swap(&mut output.width, &mut output.height);
    }
    for line in &mut output.lines {
        line.rect = orient(line.rect, p.width, p.height, p.rotation);
    }
    output
}
fn structured_table(page: &Page) -> bool {
    ["Question", "Answer", "Marks"].iter().all(|s| {
        page.lines
            .iter()
            .any(|line| line.rect.1 < 130. && line.text.trim() == *s)
    })
}
fn top(page: &Page, ms: bool) -> f64 {
    if !ms {
        return 48.;
    }
    page.lines
        .iter()
        .filter(|l| l.rect.1 < 110. && ["Question", "Answer", "Marks"].contains(&l.text.trim()))
        .map(|l| l.rect.3 + 1.)
        .fold(48., f64::max)
}
fn add_region(regions: &mut Vec<Value>, raw: &Page, page: &Page, n: usize, r: Rect) {
    if !page.bounds().contains(r) || r.width() <= 0. || r.height() <= 0. {
        return;
    }
    let bounds = orient(r, page.width, page.height, -raw.rotation);
    let mut entry =
        json!({"page":n+1,"bbox":bounds.value(),"page_width":raw.width,"page_height":raw.height});
    let rotation = raw.rotation.rem_euclid(360);
    if rotation != 0 {
        entry["page_rotation"] = json!(rotation);
    }
    regions.push(entry);
}
fn candidates(doc: &Document, ms: bool) -> BTreeMap<u32, Vec<Value>> {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r"^([1-9]\d?)((?:\([a-z0-9]+\))*)\.?(?:$|\s+\S.*)").unwrap()
    });
    let displayed: Vec<_> = doc.pages.iter().map(display).collect();
    let mut starts = Vec::<(u32, usize, f64)>::new();
    let require_table = ms && displayed.iter().skip(1).any(structured_table);
    for (pi, p) in displayed.iter().enumerate().skip(1) {
        if require_table && !structured_table(p) {
            continue;
        }
        let mut found = p
            .lines
            .iter()
            .filter_map(|l| {
                let c = re.captures(&l.text)?;
                if l.rect.0 < 30.
                    || l.rect.0 > if ms { 110. } else { 85. }
                    || l.rect.1 < 45.
                    || l.rect.1 >= bottom(p)
                    || (!ms && !c[2].is_empty())
                {
                    return None;
                }
                Some((c[1].parse::<u32>().ok()?, l.rect.1))
            })
            .collect::<Vec<_>>();
        found.sort_by(|(_, a), (_, b)| a.total_cmp(b));
        for (n, y) in found {
            if n == starts.last().map_or(1, |(previous, _, _)| previous + 1) {
                starts.push((n, pi, y));
            }
        }
    }
    let mut result = BTreeMap::new();
    for (i, &(n, begin, y)) in starts.iter().enumerate() {
        let next = starts.get(i + 1);
        let end = next.map_or(doc.pages.len() - 1, |(_, pi, _)| *pi);
        let mut regions = Vec::new();
        for pi in begin..=end {
            let p = &displayed[pi];
            if p.lines.iter().any(|l| l.text.trim() == "BLANK PAGE") {
                continue;
            }
            let floor = top(p, ms);
            let top = if pi == begin {
                (y - 5.).max(floor)
            } else {
                floor
            };
            let mut stop = bottom(p);
            if let Some((_, _, y)) = next.filter(|_| pi == end) {
                stop = stop.min(*y - 3.);
            }
            if stop - top > if pi == begin { 16. } else { 24. } {
                add_region(
                    &mut regions,
                    &doc.pages[pi],
                    p,
                    pi,
                    Rect(24., top, p.width - 24., stop),
                );
            }
        }
        if !regions.is_empty() {
            result.insert(n, regions);
        }
    }
    result
}
fn mcq(doc: &Document) -> BTreeMap<u32, (String, Vec<Value>)> {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re =
        RE.get_or_init(|| regex::Regex::new(r"(?:^|[^\w/])([1-9][0-9]?)\s+([A-D])\b").unwrap());
    let mut answers = BTreeMap::new();
    let mut ambiguous = std::collections::BTreeSet::new();
    for (pi, raw) in doc.pages.iter().enumerate().skip(1) {
        let p = display(raw);
        for l in &p.lines {
            for c in re.captures_iter(&l.text) {
                let n = c[1].parse::<u32>().unwrap();
                let mut regions = Vec::new();
                let Rect(x0, y0, x1, y1) = l.rect;
                add_region(
                    &mut regions,
                    raw,
                    &p,
                    pi,
                    Rect(
                        (x0 - 2.).max(0.),
                        (y0 - 2.).max(0.),
                        (x1 + 2.).min(p.width),
                        (y1 + 2.).min(p.height),
                    ),
                );
                if !regions.is_empty() {
                    if answers
                        .get(&n)
                        .is_some_and(|(old, _): &(String, Vec<Value>)| old != &c[2])
                    {
                        ambiguous.insert(n);
                    }
                    answers.entry(n).or_insert((c[2].to_owned(), regions));
                }
            }
        }
    }
    for n in ambiguous {
        answers.remove(&n);
    }
    answers
}
fn content(doc: &Document, regions: &[Value]) -> String {
    regions
        .iter()
        .map(|r| {
            doc.pages[r["page"].as_u64().unwrap() as usize - 1].text(Rect::from(&r["bbox"]).ok())
        })
        .collect::<Vec<_>>()
        .join("\n")
}
fn pages(regions: &[Value]) -> Vec<Value> {
    regions.iter().map(|r| r["page"].clone()).collect()
}
fn marks(stem: &str) -> Option<u64> {
    static TOTAL_RE: OnceLock<regex::Regex> = OnceLock::new();
    static PARTS_RE: OnceLock<regex::Regex> = OnceLock::new();
    let total = TOTAL_RE
        .get_or_init(|| regex::Regex::new(r"(?im)\[?\s*Total\s*:\s*([0-9]{1,3})\s*\]?").unwrap());
    if let Some(c) = total.captures(stem) {
        return c[1].parse::<u64>().ok().filter(|n| *n > 0);
    }
    let parts = PARTS_RE.get_or_init(|| regex::Regex::new(r"(?m)\[([0-9]{1,3})\]\s*$").unwrap());
    let sum = parts
        .captures_iter(stem)
        .filter_map(|c| c[1].parse::<u64>().ok())
        .sum::<u64>();
    (sum > 0 && sum <= 500).then_some(sum)
}

pub(crate) fn init(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS folder_scans(
            id TEXT PRIMARY KEY,
            folder_name TEXT NOT NULL,
            subjects TEXT NOT NULL,
            paper_count INTEGER NOT NULL,
            question_count INTEGER NOT NULL,
            total_bytes INTEGER NOT NULL,
            years TEXT NOT NULL,
            scanned_at TEXT NOT NULL
        );",
    )
}

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn sanitize_folder_name(raw: Option<&str>, subjects: &[String]) -> String {
    let cleaned: String = raw
        .map(percent_decode)
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '/' | '\\'))
        .collect::<String>()
        .trim()
        .chars()
        .take(120)
        .collect();
    if !cleaned.is_empty() {
        cleaned
    } else if !subjects.is_empty() {
        format!("{} 本地原卷", subjects.join(" / "))
    } else {
        "本地原卷扫描".to_string()
    }
}

pub(crate) fn list_from_db(db: &Connection) -> Result<Vec<Value>, ApiError> {
    let mut stmt = db
        .prepare(
            "SELECT id, folder_name, subjects, paper_count, question_count, total_bytes, years, scanned_at
             FROM folder_scans ORDER BY scanned_at DESC, rowid DESC",
        )
        .map_err(internal)?;
    let mut rows = stmt.query([]).map_err(internal)?;
    let mut scans = Vec::new();
    while let Some(row) = rows.next().map_err(internal)? {
        let subjects: Value =
            serde_json::from_str(&row.get::<_, String>(2).map_err(internal)?).unwrap_or(json!([]));
        let years: Value =
            serde_json::from_str(&row.get::<_, String>(6).map_err(internal)?).unwrap_or(json!([]));
        scans.push(json!({
            "id": row.get::<_, String>(0).map_err(internal)?,
            "folder_name": row.get::<_, String>(1).map_err(internal)?,
            "subjects": subjects,
            "paper_count": row.get::<_, i64>(3).map_err(internal)?,
            "question_count": row.get::<_, i64>(4).map_err(internal)?,
            "total_bytes": row.get::<_, i64>(5).map_err(internal)?,
            "years": years,
            "scanned_at": row.get::<_, String>(7).map_err(internal)?,
        }));
    }
    Ok(scans)
}

pub async fn list(State(app): State<App>) -> Result<Json<Value>, ApiError> {
    let db = app.db.lock().unwrap();
    Ok(Json(json!({"scans": list_from_db(&db)?})))
}

struct Pair {
    qp: (Value, PathBuf),
    ms: (Value, PathBuf),
    pack: Arc<packs::Pack>,
    questions: Vec<Value>,
    bytes: usize,
}
pub async fn scan(
    State(app): State<App>,
    headers: HeaderMap,
    form: axum::extract::Multipart,
) -> Result<Json<Value>, ApiError> {
    let raw_folder_name = headers
        .get("x-folder-name")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let (_, files) = qpack::read_upload(form, false, &app.data).await?;
    let stage = tempfile::tempdir_in(&app.data).map_err(internal)?;
    let mut pairs = BTreeMap::<String, BTreeMap<String, (Value, tempfile::NamedTempFile)>>::new();
    for (filename, bytes) in files {
        let meta = source_name(&filename)
            .ok_or_else(|| bad(format!("原件文件名不符合当前学科规则：{filename}")))?;
        if ["qp", "ms"].contains(&text(&meta, "role")) {
            pairs
                .entry(text(&meta, "exam_code").into())
                .or_default()
                .insert(text(&meta, "role").into(), (meta, bytes));
        }
    }
    let mut eligible = Vec::new();
    let mut warnings = Vec::new();
    for (exam, mut input) in pairs {
        let (Some((mut qp, qb)), Some((mut ms, mb))) = (input.remove("qp"), input.remove("ms"))
        else {
            warnings.push(format!("{exam}: 缺少 QP/MS 配对"));
            continue;
        };
        let Some(pack) = packs::get(text(&qp, "subject")) else {
            warnings.push(format!("{exam}: 学科包未安装"));
            continue;
        };
        let paper = &pack.manifest["papers"][text(&qp, "paper_type")];
        if paper.is_null() {
            warnings.push(format!("{exam}: 未安装卷别规则"));
            continue;
        }
        let multi = paper["formatType"] == "mcq_omr";
        let qpath = stage.path().join(text(&qp, "filename"));
        let mpath = stage.path().join(text(&ms, "filename"));
        let qb = fs::read(qb.path()).map_err(internal)?;
        let mb = fs::read(mb.path()).map_err(internal)?;
        if !qb.starts_with(b"%PDF-") || !mb.starts_with(b"%PDF-") {
            warnings.push(format!("{exam}: 原件不是 PDF"));
            continue;
        }
        fs::write(&qpath, &qb).map_err(internal)?;
        fs::write(&mpath, &mb).map_err(internal)?;
        let (p, a) = match (
            load_doc(&app, &qp, &qpath).await,
            load_doc(&app, &ms, &mpath).await,
        ) {
            (Ok(p), Ok(a)) => (p, a),
            (Err((_, Json(e))), _) | (_, Err((_, Json(e)))) => {
                warnings.push(format!("{exam}: {}", text(&e, "error")));
                continue;
            }
        };
        qp["sha256"] = json!(sha(&qb));
        ms["sha256"] = json!(sha(&mb));
        qp["pages"] = json!(p.pages.len());
        ms["pages"] = json!(a.pages.len());
        let mut ms_regions = candidates(&a, true);
        let mut keys = if multi { mcq(&a) } else { BTreeMap::new() };
        let mut qs = Vec::new();
        for (n, qr) in candidates(&p, false) {
            let stem = content(&p, &qr);
            let (answer_key, ar, max) = if multi {
                let Some((key, ar)) = keys.remove(&n) else {
                    warnings.push(format!("{exam} Q{n}: 缺少明确答案"));
                    continue;
                };
                (json!(key), ar, 1)
            } else {
                let Some(ar) = ms_regions.remove(&n) else {
                    warnings.push(format!("{exam} Q{n}: 缺少可定位的 MS"));
                    continue;
                };
                let Some(max) = marks(&stem) else {
                    warnings.push(format!("{exam} Q{n}: 分值未可靠定位"));
                    continue;
                };
                (Value::Null, ar, max)
            };
            let answer = content(&a, &ar);
            if stem.is_empty() || answer.is_empty() {
                warnings.push(format!("{exam} Q{n}: PDF 文字层不足"));
                continue;
            }
            let q = json!({
                "id":format!("{exam}::q{n}"),"subject":qp["subject"],"source":text(&qp,"filename").trim_end_matches(".pdf"),
                "paper_type":qp["paper_type"],"year":qp["year"],"season":qp["season"],"component":qp["component"],"variant":qp["variant"],
                "source_type":"past_paper","question_no":n.to_string(),"top_no":n.to_string(),"marks":max,
                "title":format!("{exam} Q{n}"),"stem_text":stem,"answer_text":answer,"mcq_answer":answer_key,
                "qp_pages":pages(&qr),"qp_regions":qr,"ms_pages":pages(&ar),"ms_regions":ar,
                "topics":[],"syllabus_tags":[],"variant_dedup_key":format!("{exam}::q{n}"),
                "quality":{"status":"unclassified","confidence":"medium","exception_flags":[]}
            });
            qs.push(q);
        }
        if !qs.is_empty() {
            eligible.push(Pair {
                qp: (qp, qpath),
                ms: (ms, mpath),
                pack,
                questions: qs,
                bytes: qb.len().saturating_add(mb.len()),
            });
        } else {
            warnings.push(format!("{exam}: 未定位到可构建的整题"));
        }
    }
    if eligible.is_empty() {
        return Err(bad(format!(
            "没有可建索引的 QP/MS 整题。{}",
            warnings.join("；")
        )));
    }
    let verified = qpack::verify_existing(&app, eligible.iter().flat_map(|p| [&p.qp.0, &p.ms.0]))?;
    let mut db = app.db.lock().unwrap();
    let tx = db.transaction().map_err(internal)?;
    let mut published = Published::new();
    let mut inserted = 0;
    let mut subjects_set = std::collections::BTreeSet::new();
    let mut years_set = std::collections::BTreeSet::new();
    let mut total_bytes = 0usize;
    let mut total_questions = 0usize;
    for pair in &eligible {
        let qp = save_source(&app, &tx, &pair.qp.0, &pair.qp.1, &mut published, &verified)?;
        let ms = save_source(&app, &tx, &pair.ms.0, &pair.ms.1, &mut published, &verified)?;
        subjects_set.insert(text(&pair.qp.0, "subject").to_owned());
        if let Some(year) = pair.qp.0["year"].as_i64() {
            years_set.insert(year);
        }
        total_bytes = total_bytes.saturating_add(pair.bytes);
        total_questions += pair.questions.len();
        for q in &pair.questions {
            let mapped = question_for_bank(q.clone(), &pair.pack, &qp, &ms);
            inserted += tx
                .execute(
                    "INSERT OR IGNORE INTO questions(id,subject,data) VALUES(?1,?2,?3)",
                    params![text(q, "id"), text(q, "subject"), mapped.to_string()],
                )
                .map_err(internal)?;
        }
    }
    let subjects: Vec<String> = subjects_set.into_iter().collect();
    let years: Vec<i64> = years_set.into_iter().collect();
    let subjects_json = json!(subjects).to_string();
    let years_json = json!(years).to_string();
    let folder_name = sanitize_folder_name(raw_folder_name.as_deref(), &subjects);
    let question_count = total_questions;
    let scanned_at = now();
    let existing_id: Option<String> = tx
        .query_row(
            "SELECT id FROM folder_scans WHERE folder_name=?1 AND subjects=?2 LIMIT 1",
            params![&folder_name, &subjects_json],
            |r| r.get(0),
        )
        .optional()
        .map_err(internal)?;
    let batch_id = if let Some(id) = existing_id {
        tx.execute(
            "UPDATE folder_scans
             SET paper_count=?1, question_count=?2, total_bytes=?3, years=?4, scanned_at=?5
             WHERE id=?6",
            params![
                eligible.len() as i64,
                question_count as i64,
                total_bytes as i64,
                &years_json,
                &scanned_at,
                &id,
            ],
        )
        .map_err(internal)?;
        id
    } else {
        let id = uuid::Uuid::new_v4().to_string();
        tx.execute(
            "INSERT INTO folder_scans(id, folder_name, subjects, paper_count, question_count, total_bytes, years, scanned_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                &id,
                &folder_name,
                &subjects_json,
                eligible.len() as i64,
                question_count as i64,
                total_bytes as i64,
                &years_json,
                &scanned_at,
            ],
        )
        .map_err(internal)?;
        id
    };
    tx.commit().map_err(internal)?;
    published.committed = true;
    let batch = json!({
        "id": batch_id,
        "folder_name": folder_name,
        "subjects": subjects,
        "paper_count": eligible.len(),
        "question_count": question_count,
        "total_bytes": total_bytes,
        "years": years,
        "scanned_at": scanned_at,
    });
    Ok(Json(json!({
        "new_questions": inserted,
        "indexed_papers": eligible.len(),
        "warnings": warnings,
        "status": "unclassified",
        "batch": batch
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_total_wins_over_submarks() {
        assert_eq!(marks("Part A [3]\nPart B [2]\n[Total: 7]"), Some(7));
        assert_eq!(marks("Part A [3]\nPart B [2]"), Some(5));
        assert_eq!(marks("No marks"), None);
    }
}
