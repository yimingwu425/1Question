//! Validate the offline v1 format before touching the active catalog or question bank.
use super::*;
use axum::extract::Multipart;
use pdf_document::{Document, Rect};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::Read,
    path::Path as FsPath,
    sync::OnceLock,
};
use tempfile::{NamedTempFile, TempDir};
use zip::ZipArchive;

const MIB: usize = 1024 * 1024;
const PACK_LIMIT: usize = 96 * MIB;
pub(crate) const PDF_LIMIT: usize = 25 * MIB;
const TOTAL_LIMIT: usize = 240 * MIB;
const META_FILES: [&str; 4] = [
    "manifest.json",
    "syllabus.json",
    "composer_rules.json",
    "syllabus.pdf",
];
const MANIFEST_SCHEMA: &str = include_str!("../../tools/qpack_pipeline/manifest.schema.json");
const QUESTION_SCHEMA: &str = include_str!("../../tools/qpack_pipeline/question.schema.json");
pub(crate) use bank::text;

fn schema(v: &Value, manifest: bool) -> Result<(), String> {
    static MANIFEST: OnceLock<jsonschema::Validator> = OnceLock::new();
    static QUESTION: OnceLock<jsonschema::Validator> = OnceLock::new();
    let (slot, spec) = if manifest {
        (&MANIFEST, MANIFEST_SCHEMA)
    } else {
        (&QUESTION, QUESTION_SCHEMA)
    };
    slot.get_or_init(|| {
        let mut schema: Value = serde_json::from_str(spec).unwrap();
        // Only the filename spelling is pack-defined; verify all derived identity fields below.
        let field = if manifest {
            &mut schema["properties"]["sources"]["items"]["properties"]["filename"]
        } else {
            &mut schema["properties"]["source"]
        };
        field.as_object_mut().unwrap().remove("pattern");
        jsonschema::validator_for(&schema).unwrap()
    })
    .validate(v)
    .map_err(|e| format!("{}: {}", e.instance_path, e))
}
// JSON Schema treats 1.0 as an integer; serde_json stores it as a float.
fn require_integer(v: &Value, field: &str) -> Result<(), ApiError> {
    if v.is_u64() {
        Ok(())
    } else {
        Err(bad(format!("{field}: 需要无小数的整数 JSON 值")))
    }
}
fn verify_integer_fields(q: &Value) -> Result<(), ApiError> {
    for f in ["marks", "year"] {
        require_integer(&q[f], f)?;
    }
    for role in ["qp", "ms"] {
        for pos in q[format!("{role}_pages")].as_array().unwrap() {
            require_integer(pos, &format!("{role}_pages"))?;
        }
        for r in q[format!("{role}_regions")].as_array().unwrap() {
            require_integer(&r["page"], &format!("{role}_regions.page"))?;
        }
    }
    for s in q["subparts"].as_array().unwrap() {
        require_integer(&s["marks"], "subparts.marks")?;
    }
    let hints = &q["layout_hints"];
    require_integer(
        &hints["answer_lines_recommended"],
        "layout_hints.answer_lines_recommended",
    )?;
    for page in hints["shared_stimulus_pages"].as_array().unwrap() {
        require_integer(page, "layout_hints.shared_stimulus_pages")?;
    }
    Ok(())
}
pub(crate) fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub(crate) fn source_name(name: &str) -> Option<Value> {
    source_with(name, None)
}
fn safe_pdf(name: &str) -> bool {
    name.len() <= 255
        && name.to_ascii_lowercase().ends_with(".pdf")
        && !name.starts_with('.')
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':'))
}
fn source_with(name: &str, supplied: Option<&packs::Pack>) -> Option<Value> {
    if !safe_pdf(name) {
        return None;
    }
    let registry = packs::all();
    for pack in supplied.into_iter().chain(
        registry
            .values()
            .map(|p| p.as_ref())
            .filter(|p| supplied.is_none_or(|s| s.manifest["id"] != p.manifest["id"])),
    ) {
        if let Some(caps) = pack.filename_re.as_ref().and_then(|re| re.captures(name)) {
            if caps
                .get(1)
                .is_some_and(|m| pack.manifest["id"] == m.as_str())
            {
                return source_meta(name, &caps);
            }
        }
    }
    static NAME: OnceLock<regex::Regex> = OnceLock::new();
    let caps = NAME
        .get_or_init(|| {
            regex::Regex::new(
                r"(?i)^([0-9]{4})_([msw])([0-9]{2})_(?:(qp|ms)_([0-9]{2})|(gt|er))\.pdf$",
            )
            .unwrap()
        })
        .captures(name)?;
    let pack = supplied
        .filter(|p| p.manifest["id"] == &caps[1])
        .or_else(|| registry.get(&caps[1]).map(|p| p.as_ref()));
    if caps.get(4).is_some() && pack.is_some_and(|p| p.filename_re.is_some()) {
        return None;
    }
    source_meta(name, &caps)
}
fn source_meta(name: &str, caps: &regex::Captures<'_>) -> Option<Value> {
    for n in [1, 2, 3] {
        caps.get(n)?;
    }
    let variant = caps.get(5).map_or("", |m| m.as_str());
    let role = caps
        .get(4)
        .or_else(|| caps.get(6))?
        .as_str()
        .to_ascii_lowercase();
    let season = caps[2].to_ascii_lowercase();
    if !["m", "s", "w"].contains(&season.as_str())
        || caps[3].len() != 2
        || !caps[3].bytes().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    if !matches!(role.as_str(), "gt" | "er")
        && (!matches!(role.as_str(), "qp" | "ms")
            || variant.len() != 2
            || !variant.bytes().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    if matches!(role.as_str(), "gt" | "er") && !variant.is_empty() {
        return None;
    }
    let component = variant.get(..1).unwrap_or("");
    let exam = format!(
        "{}_{}{}{}",
        &caps[1],
        &season,
        &caps[3],
        if variant.is_empty() {
            String::new()
        } else {
            format!("_{variant}")
        }
    );
    Some(json!({"filename":name,"subject":&caps[1],"role":role,
        "exam_code":exam,"paper_type":if component.is_empty(){String::new()}else{format!("paper{component}")},
        "season":season,"year":2000+caps[3].parse::<u64>().ok()?,"variant":variant,"component":component}))
}

struct Checked {
    manifest: Value,
    questions: Vec<Value>,
    sources: Vec<(Value, Option<PathBuf>)>,
    stage: TempDir,
    subject_pack: Option<packs::Pack>,
    missing: Vec<String>,
}

fn member<R: Read + std::io::Seek>(
    zip: &mut ZipArchive<R>,
    name: &str,
    max: usize,
) -> Result<Vec<u8>, ApiError> {
    let f = zip.by_name(name).map_err(|e| bad(format!("{name}: {e}")))?;
    if f.is_dir() || f.size() > max as u64 {
        return Err(bad(format!("{name}: 文件太大或不是文件")));
    }
    let mut bytes = Vec::new();
    f.take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(bad)?;
    if bytes.len() > max {
        return Err(bad(format!("{name}: 文件超过上限")));
    }
    Ok(bytes)
}

pub(crate) async fn read_upload(
    mut form: Multipart,
    accepts_pack: bool,
    data: &FsPath,
) -> Result<(Option<NamedTempFile>, BTreeMap<String, NamedTempFile>), ApiError> {
    let mut pack = None;
    let mut sources = BTreeMap::new();
    let mut total = 0usize;
    while let Some(mut field) = form.next_field().await.map_err(bad)? {
        let name = field.file_name().unwrap_or("").to_owned();
        let is_pack = field.name() == Some("pack")
            && accepts_pack
            && name.to_ascii_lowercase().ends_with(".1qpack")
            && pack.is_none();
        let key = if accepts_pack {
            name.to_ascii_lowercase()
        } else {
            name.clone()
        };
        let is_source = field.name() == Some("sources")
            && safe_pdf(&name)
            && (accepts_pack || source_name(&name).is_some())
            && !sources.contains_key(&key);
        if !is_pack && !is_source {
            return Err(bad(format!("无效或重复的上传项：{name}")));
        }
        use tokio::io::AsyncWriteExt;
        let tmp = NamedTempFile::new_in(data).map_err(internal)?;
        let mut out = tokio::fs::File::from_std(tmp.reopen().map_err(internal)?);
        let mut len = 0;
        while let Some(chunk) = field.chunk().await.map_err(bad)? {
            total += chunk.len();
            if total > TOTAL_LIMIT
                || len + chunk.len() > if is_pack { PACK_LIMIT } else { PDF_LIMIT }
            {
                return Err(bad("数据包或原卷超过导入上限，请分批导入"));
            }
            len += chunk.len();
            out.write_all(&chunk).await.map_err(internal)?;
        }
        out.flush().await.map_err(internal)?;
        if is_pack {
            pack = Some(tmp);
        } else {
            sources.insert(key, tmp);
        }
    }
    Ok((pack, sources))
}

fn inspect_zip(
    app: &App,
    bytes: NamedTempFile,
    mut external: BTreeMap<String, NamedTempFile>,
) -> Result<Checked, ApiError> {
    let mut archive =
        ZipArchive::new(bytes.reopen().map_err(internal)?).map_err(|e| bad(format!("ZIP: {e}")))?;
    if archive.len() > 2006 {
        return Err(bad("ZIP 文件数量超出上限"));
    }
    let mut names = HashSet::new();
    let mut expanded = 0u64;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(bad)?;
        if entry.enclosed_name().is_none()
            || entry.is_symlink()
            || !names.insert(entry.name().to_owned())
        {
            return Err(bad("ZIP 含不安全或重复的路径"));
        }
        expanded = expanded
            .checked_add(entry.size())
            .ok_or_else(|| bad("ZIP 解包尺寸超出上限"))?;
        if expanded > TOTAL_LIMIT as u64 {
            return Err(bad("ZIP 解包尺寸超出上限"));
        }
    }
    let mf = member(&mut archive, "pack_manifest.json", 2 * MIB)?;
    let manifest: Value = serde_json::from_slice(&mf).map_err(bad)?;
    schema(&manifest, true).map_err(|e| bad(format!("pack_manifest.json {e}")))?;
    for f in ["schema_version", "question_count"] {
        require_integer(&manifest[f], f)?;
    }
    for source in manifest["sources"].as_array().unwrap() {
        for f in ["year", "pages"] {
            require_integer(&source[f], &format!("sources.{f}"))?;
        }
    }
    chrono::DateTime::parse_from_rfc3339(text(&manifest, "created_at"))
        .map_err(|e| bad(format!("created_at: {e}")))?;
    let questions_file = member(&mut archive, "questions.jsonl", 24 * MIB)?;
    if sha(&questions_file) != text(&manifest, "sha256_questions_jsonl") {
        return Err(bad("questions.jsonl SHA-256 校验失败"));
    }
    let mut questions = Vec::new();
    for (line, row) in std::str::from_utf8(&questions_file)
        .map_err(bad)?
        .lines()
        .enumerate()
    {
        let q: Value = serde_json::from_str(row)
            .map_err(|e| bad(format!("questions.jsonl:{} {e}", line + 1)))?;
        schema(&q, false).map_err(|e| {
            bad(format!(
                "questions.jsonl:{} {} {e}",
                line + 1,
                text(&q, "id")
            ))
        })?;
        verify_integer_fields(&q).map_err(|(status, Json(mut e))| {
            e["error"] = json!(format!("{}: {}", text(&q, "id"), text(&e, "error")));
            (status, Json(e))
        })?;
        questions.push(q);
    }
    if Some(questions.len() as u64) != manifest["question_count"].as_u64() {
        return Err(bad("questions.jsonl 行数与 question_count 不符"));
    }
    let mut allowed = HashSet::from([
        "pack_manifest.json".to_owned(),
        "questions.jsonl".to_owned(),
    ]);
    let stage = tempfile::tempdir_in(&app.data).map_err(internal)?;
    let has_subject = names.iter().any(|n| n.starts_with("subject_pack/"));
    let mut subject_pack = None;
    let subject = text(&manifest, "subject");
    if has_subject {
        let dir = stage.path().join("subject");
        fs::create_dir(&dir).map_err(internal)?;
        for name in META_FILES {
            let member_name = format!("subject_pack/{name}");
            if name != "syllabus.pdf" || names.contains(&member_name) {
                let data = member(&mut archive, &member_name, 20 * MIB)?;
                fs::write(dir.join(name), data).map_err(internal)?;
                allowed.insert(member_name);
            }
        }
        for prefix in ["subject_pack/"] {
            if names.contains(prefix) {
                allowed.insert(prefix.into());
            }
        }
        subject_pack = Some(packs::load(subject, &dir).map_err(bad)?);
    } else if packs::get(subject).is_none() {
        return Err(bad("学科未安装，数据包必须携带 subject_pack"));
    }
    let embedded = manifest["source_mode"] == "embedded";
    if embedded && !external.is_empty() {
        return Err(bad("内嵌数据包不接受附加原件"));
    }
    let mut missing = Vec::new();
    let mut files = Vec::new();
    let mut used = HashSet::new();
    let mut ids = HashSet::new();
    for source in manifest["sources"].as_array().unwrap() {
        let name = text(source, "filename");
        let derived = source_with(name, subject_pack.as_ref())
            .ok_or_else(|| bad(format!("sources.filename: {name}")))?;
        if derived["subject"] != subject
            || !used.insert(name)
            || !ids.insert(text(source, "file_id"))
            || [
                "role",
                "exam_code",
                "paper_type",
                "season",
                "year",
                "variant",
                "component",
            ]
            .iter()
            .any(|key| source[*key] != derived[*key])
        {
            return Err(bad(format!("sources identity 冲突：{name}")));
        }
        let bytes = if embedded {
            let path = format!("sources/{name}");
            let b = member(&mut archive, &path, PDF_LIMIT)?;
            allowed.insert(path);
            Some(b)
        } else {
            external
                .remove(&name.to_ascii_lowercase())
                .map(|f| fs::read(f.path()))
                .transpose()
                .map_err(internal)?
        };
        let path = if let Some(bytes) = bytes {
            if !bytes.starts_with(b"%PDF-") || sha(&bytes) != text(source, "sha256") {
                return Err(bad(format!("{name}: PDF 原件 SHA-256 不匹配")));
            }
            let path = stage.path().join(name);
            fs::write(&path, bytes).map_err(internal)?;
            Some(path)
        } else {
            missing.push(name.to_owned());
            None
        };
        let mut meta = source.clone();
        meta["subject"] = json!(subject);
        files.push((meta, path));
    }
    if !external.is_empty() {
        return Err(bad("存在未声明的原件"));
    }
    if embedded && names.contains("sources/") {
        allowed.insert("sources/".into());
    }
    if let Some(extra) = names.difference(&allowed).min() {
        return Err(bad(format!("ZIP 中出现未声明的路径：{extra}")));
    }
    Ok(Checked {
        manifest,
        questions,
        sources: files,
        stage,
        subject_pack,
        missing,
    })
}

pub(crate) async fn load_doc(app: &App, meta: &Value, path: &FsPath) -> Result<Document, ApiError> {
    let doc = Document::load(app, path, true).await?;
    if meta["pages"]
        .as_u64()
        .is_some_and(|count| count != doc.pages.len() as u64)
    {
        return Err(bad(format!(
            "{}: PDF 页数与 sources.pages 不匹配",
            text(meta, "filename")
        )));
    }
    let cover = doc.pages[0].text(None);
    let subject = if meta["subject"].is_string() {
        text(meta, "subject")
    } else {
        return Err(bad("缺少学科编号"));
    };
    let variant = text(meta, "variant");
    let exam = if variant.is_empty() {
        format!(r"\b{subject}\b")
    } else {
        format!(r"\b{subject}\s*/\s*{variant}\b")
    };
    let season = match text(meta, "season") {
        "m" => r"(?i)Feb(?:ruary)?\s*/\s*Mar(?:ch)?|\bMarch\b",
        "s" => r"(?i)May.{0,3}June|\bJune\b",
        _ => r"(?i)Oct(?:ober)?\s*/\s*Nov(?:ember)?|\bNovember\b",
    };
    let index = ["qp", "ms"].contains(&text(meta, "role"));
    let is_ms = regex::Regex::new(r"(?i)mark\s+scheme")
        .unwrap()
        .is_match(&cover);
    if !regex::Regex::new(&exam).unwrap().is_match(&cover)
        || !regex::Regex::new(&format!(r"\b{}\b", meta["year"]))
            .unwrap()
            .is_match(&cover)
        || !regex::Regex::new(season).unwrap().is_match(&cover)
        || (index && is_ms != (meta["role"] == "ms"))
    {
        return Err(bad(format!(
            "{}: PDF 首页与科目、年份、考季、卷别或角色不符",
            text(meta, "filename")
        )));
    }
    Ok(doc)
}

fn verify_regions(
    q: &Value,
    role: &str,
    source: &Value,
    doc: Option<&Document>,
) -> Result<String, String> {
    let rows = q[format!("{role}_regions")].as_array().unwrap();
    let declared = q[format!("{role}_pages")].as_array().unwrap();
    let mut pages = Vec::new();
    let mut extracted = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        let n = r["page"].as_u64().unwrap();
        let label = format!("{role}_regions[{i}]");
        if n > source["pages"].as_u64().unwrap() || pages.last().is_some_and(|prev| *prev > n) {
            return Err(format!("{label}.page: 页码越界或未升序"));
        }
        if pages.last() != Some(&n) {
            pages.push(n);
        }
        let bounds = Rect::from(&r["bbox"]).map_err(|_| format!("{label}.bbox: 无效矩形"))?;
        let w = r["page_width"].as_f64().unwrap();
        let h = r["page_height"].as_f64().unwrap();
        if bounds.0 < 0. || bounds.1 < 0. || bounds.2 > w || bounds.3 > h {
            return Err(format!("{label}.bbox: 坐标越界"));
        }
        if let Some(doc) = doc {
            let p = &doc.pages[n as usize - 1];
            if (p.width - w).abs() > 0.1
                || (p.height - h).abs() > 0.1
                || !p.bounds().contains(bounds)
            {
                return Err(format!("{label}: 原 PDF 尺寸或坐标不符"));
            }
            extracted.push(p.text(Some(bounds)));
        }
    }
    if declared != &pages.into_iter().map(Value::from).collect::<Vec<_>>() {
        return Err(format!("{role}_pages: 声明页码与区域不一致"));
    }
    Ok(extracted.join("\n"))
}

fn overlap(expected: &str, text: &str) -> bool {
    static TOKENS: OnceLock<regex::Regex> = OnceLock::new();
    let re = TOKENS.get_or_init(|| regex::Regex::new("[a-z0-9]{2,}").unwrap());
    let expected = expected.to_ascii_lowercase();
    let text = text.to_ascii_lowercase();
    let e: HashSet<_> = re.find_iter(&expected).map(|s| s.as_str()).collect();
    let t: HashSet<_> = re.find_iter(&text).map(|s| s.as_str()).collect();
    !e.is_empty() && e.intersection(&t).count() * 10 >= e.len() * 7
}

async fn verify(app: &App, checked: &mut Checked) -> Result<(), ApiError> {
    let subject = text(&checked.manifest, "subject");
    let installed = packs::get(subject);
    let pack = checked
        .subject_pack
        .as_ref()
        .or(installed.as_deref())
        .unwrap();
    let sources: BTreeMap<_, _> = checked
        .sources
        .iter()
        .map(|(s, p)| (text(s, "file_id"), (s, p)))
        .collect();
    let mut docs = BTreeMap::new();
    for (id, (s, path)) in &sources {
        if let Some(path) = path {
            docs.insert(*id, load_doc(app, s, path).await?);
        }
    }
    let mut question_ids = HashSet::new();
    let mut exam_keys = HashSet::new();
    for q in &checked.questions {
        let id = text(q, "id");
        let no = text(q, "question_no");
        let fail = |msg: &str| bad(format!("{id}: {msg}"));
        if !question_ids.insert(id) {
            return Err(fail("id 重复"));
        }
        let qp = text(q, "qp_file_id");
        let ms = text(q, "ms_file_id");
        let (Some((qp_meta, _)), Some((ms_meta, _))) = (sources.get(qp), sources.get(ms)) else {
            return Err(fail("qp_file_id / ms_file_id 未声明"));
        };
        let exam = text(qp_meta, "exam_code");
        if qp_meta["role"] != "qp"
            || ms_meta["role"] != "ms"
            || ms_meta["exam_code"] != exam
            || id != format!("{exam}::q{no}")
            || q["top_no"] != q["question_no"]
            || q["subject"] != subject
            || q["source"] != text(qp_meta, "filename").trim_end_matches(".pdf")
            || ["paper_type", "year", "season", "component", "variant"]
                .iter()
                .any(|k| q[*k] != qp_meta[*k])
        {
            return Err(fail("题号或 QP/MS 卷别不匹配"));
        }
        exam_keys.insert(exam);
        let rule = &pack.manifest["papers"][text(q, "paper_type")];
        if rule.is_null() {
            return Err(fail("paper_type 不属于学科组卷规则"));
        }
        let parts = q["subparts"].as_array().unwrap();
        let mut refs = HashSet::new();
        let part_re = regex::Regex::new(&format!(r"^{no}(?:\([a-z0-9]+\))*$")).map_err(internal)?;
        if parts
            .iter()
            .map(|p| p["marks"].as_u64().unwrap())
            .sum::<u64>()
            != q["marks"].as_u64().unwrap()
            || parts.iter().any(|p| {
                let rf = text(p, "ref");
                !part_re.is_match(rf) || !refs.insert(rf)
            })
        {
            return Err(fail("subparts 题号或总分不正确"));
        }
        let tags = q["syllabus_tags"].as_array().unwrap();
        let mut tag_ids = HashSet::new();
        if tags.iter().filter(|t| t["tag_role"] == "primary").count() != 1
            || (tags
                .iter()
                .map(|t| t["weighted_marks_for_tag"].as_f64().unwrap())
                .sum::<f64>()
                - q["marks"].as_f64().unwrap())
            .abs()
                > 0.000001
            || tags.iter().any(|t| {
                let tag = text(t, "tag_id");
                !tag_ids.insert(tag)
                    || pack.syllabus["points"][tag]["syllabusRef"] != t["syllabus_ref"]
            })
        {
            return Err(fail("syllabus_tags 考纲编号、主考点或权重不正确"));
        }
        let shared = q["layout_hints"]["shared_stimulus_pages"]
            .as_array()
            .unwrap();
        if shared.windows(2).any(|p| p[0].as_u64() >= p[1].as_u64())
            || shared
                .iter()
                .any(|p| p.as_u64() > qp_meta["pages"].as_u64())
        {
            return Err(fail("layout_hints.shared_stimulus_pages 重复或越界"));
        }
        let stem = verify_regions(q, "qp", qp_meta, docs.get(qp)).map_err(|e| fail(&e))?;
        let answer = verify_regions(q, "ms", ms_meta, docs.get(ms)).map_err(|e| fail(&e))?;
        if docs.contains_key(qp) && !overlap(text(q, "stem_text"), &stem) {
            return Err(fail("stem_text/qp_regions 文字与原件重合度低于 70%"));
        }
        if rule["formatType"] == "mcq_omr" {
            let key = q["mcq_answer"]
                .as_str()
                .ok_or_else(|| fail("mcq_answer 缺少选项"))?;
            let official = regex::Regex::new(&format!(r"(?m)(?:^|[^\w/]){no}\s+([A-D])\b"))
                .map_err(internal)?;
            let answer_has_key = regex::Regex::new(&format!(r"\b{key}\b"))
                .unwrap()
                .is_match(text(q, "answer_text"));
            if q["marks"] != 1
                || !answer_has_key
                || (docs.contains_key(ms)
                    && !official.captures_iter(&answer).any(|cap| &cap[1] == key))
            {
                return Err(fail("mcq_answer 或 ms_regions 与官方答案行不符"));
            }
        } else if !q["mcq_answer"].is_null()
            || (docs.contains_key(ms) && !overlap(text(q, "answer_text"), &answer))
        {
            return Err(fail(
                "answer_text/ms_regions 文字与原件重合度低于 70% 或主观题填了 MCQ",
            ));
        }
    }
    if checked
        .sources
        .iter()
        .any(|(s, _)| s["role"] == "qp" && !exam_keys.contains(text(s, "exam_code")))
    {
        return Err(bad("有 QP 来源未提交任何题目"));
    }
    for q in &mut checked.questions {
        for role in ["qp", "ms"] {
            if let Some(doc) = docs.get(text(q, &format!("{role}_file_id"))) {
                for r in q[format!("{role}_regions")].as_array_mut().unwrap() {
                    let rotation = doc.pages[r["page"].as_u64().unwrap() as usize - 1]
                        .rotation
                        .rem_euclid(360);
                    if rotation != 0 {
                        r["page_rotation"] = json!(rotation);
                    }
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn init(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS qpacks(pack_id TEXT PRIMARY KEY, installed_at TEXT NOT NULL, data TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS qpack_questions(question_id TEXT PRIMARY KEY REFERENCES questions(id) ON DELETE CASCADE,
             pack_id TEXT NOT NULL REFERENCES qpacks(pack_id) ON DELETE CASCADE);
         CREATE INDEX IF NOT EXISTS qpack_questions_pack ON qpack_questions(pack_id);
         CREATE TABLE IF NOT EXISTS baskets(subject TEXT PRIMARY KEY, ids TEXT NOT NULL);",
    )
}

pub(crate) struct Published {
    files: Vec<PathBuf>,
    swap: Option<(PathBuf, Option<PathBuf>)>,
    pub(crate) committed: bool,
}
impl Published {
    pub(crate) fn new() -> Self {
        Self {
            files: Vec::new(),
            swap: None,
            committed: false,
        }
    }
}
impl Drop for Published {
    fn drop(&mut self) {
        if !self.committed {
            for path in &self.files {
                let _ = fs::remove_file(path);
            }
            if let Some((path, previous)) = &self.swap {
                let _ = fs::remove_dir_all(path);
                if let Some(previous) = previous {
                    let _ = fs::rename(previous, path);
                }
            }
        }
    }
}

// Check existing content without monopolising the shared SQLite connection. Publication
// rechecks the identity/metadata under the write lock; a concurrent change requires a retry.
pub(crate) type Verified = BTreeMap<String, (u64, std::time::SystemTime)>;
pub(crate) fn verify_existing<'a>(
    app: &App,
    sources: impl Iterator<Item = &'a Value>,
) -> Result<Verified, ApiError> {
    let mut verified = Verified::new();
    for source in sources {
        let hash = text(source, "sha256");
        let id: Option<String> = app
            .db
            .lock()
            .unwrap()
            .query_row("SELECT id FROM imports WHERE hash=?1", [hash], |r| r.get(0))
            .optional()
            .map_err(internal)?;
        if let Some(id) = id {
            uuid::Uuid::parse_str(&id).map_err(internal)?;
            let path = app.data.join("files").join(format!("{id}.pdf"));
            let meta = match fs::symlink_metadata(&path) {
                Ok(m) => m,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(internal(e)),
            };
            if !meta.is_file() || sha(&fs::read(path).map_err(internal)?) != hash {
                return Err(err(StatusCode::CONFLICT, "现有原卷已变化"));
            }
            verified.insert(id, (meta.len(), meta.modified().map_err(internal)?));
        }
    }
    Ok(verified)
}
pub(crate) fn save_source(
    app: &App,
    tx: &Connection,
    source: &Value,
    path: &FsPath,
    published: &mut Published,
    verified: &Verified,
) -> Result<String, ApiError> {
    let hash = text(source, "sha256");
    let found: Option<String> = tx
        .query_row("SELECT id FROM imports WHERE hash=?1", [hash], |r| r.get(0))
        .optional()
        .map_err(internal)?;
    let id = found.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    if uuid::Uuid::parse_str(&id).is_err() {
        return Err(internal("invalid stored PDF id"));
    }
    let dest = app.data.join("files").join(format!("{id}.pdf"));
    if dest.exists() {
        let m = fs::symlink_metadata(&dest).map_err(internal)?;
        if !m.is_file() || verified.get(&id) != Some(&(m.len(), m.modified().map_err(internal)?)) {
            return Err(err(StatusCode::CONFLICT, "现有原卷已变化，未发布新数据"));
        }
    } else {
        fs::hard_link(path, &dest).map_err(internal)?;
        published.files.push(dest);
    }
    let mut payload = source.clone();
    payload["id"] = json!(id);
    payload["subject"] = source["subject"].clone();
    payload["hash"] = json!(hash);
    payload["status"] = json!("published");
    payload["file_url"] = json!(format!("/api/files/{id}"));
    tx.execute(
        "INSERT OR IGNORE INTO imports(id,hash,data) VALUES(?1,?2,?3)",
        params![id, hash, payload.to_string()],
    )
    .map_err(internal)?;
    Ok(id)
}

pub(crate) fn question_for_bank(mut q: Value, pack: &packs::Pack, qp: &str, ms: &str) -> Value {
    let mut tags = q["syllabus_tags"].as_array().cloned().unwrap_or_default();
    tags.sort_by_key(|t| t["tag_role"] != "primary");
    for tag in &mut tags {
        let point = &pack.syllabus["points"][text(tag, "tag_id")];
        let chapter = text(tag, "syllabus_ref")
            .split('.')
            .next()
            .unwrap_or("")
            .to_owned();
        tag["topic"] = pack.syllabus["chaptersEn"][&chapter].clone();
        tag["topic_cn"] = pack.syllabus["chapters"][&chapter].clone();
        tag["knowledge_point_cn"] = point["cn"].clone();
        tag["knowledge_point_en"] = point["en"].clone();
    }
    q["text"] = q["stem_text"].clone();
    q["answer"] = q["answer_text"].clone();
    q["kind"] = json!("real");
    q["status"] = json!(match text(&q["quality"], "status") {
        "verified" => "reviewed",
        "unclassified" => "unclassified",
        _ => "needs_review",
    });
    q["syllabus_refs"] = json!(tags.iter().map(|t| &t["syllabus_ref"]).collect::<Vec<_>>());
    q["legacy_metadata"] = json!({
        "question":{"question_order":text(&q,"question_no").parse::<u64>().unwrap_or(0),
        "qp_pdf_page":q["qp_pages"][0],"ms_pdf_page":q["ms_pages"][0],
        "confidence":q["quality"]["confidence"],"needs_review":u8::from(q["quality"]["status"]=="needs_review"),
        "primary_tag_id":tags.first().map(|t|&t["tag_id"])},
        "paper":{"season":q["season"],"component":q["component"],"variant":q["variant"],"source_type":q["source_type"]},
        "tags":tags
    });
    q["qp_original_file_id"] = q["qp_file_id"].clone();
    q["ms_original_file_id"] = q["ms_file_id"].clone();
    for (role, id) in [("qp", qp), ("ms", ms)] {
        q[format!("{role}_file_id")] = json!(id);
        q[format!("{role}_url")] = json!(format!(
            "/api/files/{id}#page={}",
            q[format!("{role}_pages")][0]
        ));
    }
    q
}

fn conflict_stats(
    db: &Connection,
    checked: &Checked,
) -> Result<(usize, Vec<Value>, bool), ApiError> {
    let id = text(&checked.manifest, "pack_id");
    let installed = db
        .query_row("SELECT data FROM qpacks WHERE pack_id=?1", [id], |r| {
            r.get::<_, String>(0)
        })
        .optional()
        .map_err(internal)?;
    if let Some(record) = &installed {
        let old: Value = serde_json::from_str(record).map_err(internal)?;
        let time = |v: &Value| chrono::DateTime::parse_from_rfc3339(text(v, "created_at")).ok();
        if old["subject"] != checked.manifest["subject"]
            || (old["sha256_questions_jsonl"] != checked.manifest["sha256_questions_jsonl"]
                && time(&old) >= time(&checked.manifest))
        {
            return Err(err(
                StatusCode::CONFLICT,
                "该 pack_id 已安装较新版本或用于不同学科",
            ));
        }
    }
    let incoming_ids = serde_json::to_string(
        &checked
            .questions
            .iter()
            .map(|q| text(q, "id"))
            .collect::<Vec<_>>(),
    )
    .map_err(internal)?;
    let mut stmt = db
        .prepare(
            "SELECT q.id, owner.pack_id
             FROM json_each(?1) j
             JOIN questions q ON q.id = j.value
             LEFT JOIN qpack_questions owner ON owner.question_id = q.id",
        )
        .map_err(internal)?;
    let rows = stmt
        .query_map([incoming_ids], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
        })
        .map_err(internal)?;
    let mut replaced = 0usize;
    let mut foreign = Vec::new();
    for row in rows {
        let (qid, owner) = row.map_err(internal)?;
        replaced += 1;
        if let Some(owner) = owner.filter(|value| value != id) {
            foreign.push(json!({"id": qid, "pack_id": owner}));
        }
    }
    Ok((replaced, foreign, installed.is_some()))
}

async fn load_request(app: &App, form: Multipart) -> Result<Checked, ApiError> {
    let (pack, sources) = read_upload(form, true, &app.data).await?;
    let pack = pack.ok_or_else(|| bad("请选择 .1qpack 文件"))?;
    let clone = app.clone();
    let mut checked = tokio::task::spawn_blocking(move || inspect_zip(&clone, pack, sources))
        .await
        .map_err(internal)??;
    verify(app, &mut checked).await?;
    Ok(checked)
}
pub async fn preview(State(app): State<App>, form: Multipart) -> Result<Json<Value>, ApiError> {
    let checked = load_request(&app, form).await?;
    let db = app.db.lock().unwrap();
    let (replaced, foreign, installed) = conflict_stats(&db, &checked)?;
    Ok(Json(json!({
        "manifest":checked.manifest,"new_questions":checked.questions.len()-replaced,
        "updated_questions":replaced,"conflicts":foreign,"already_installed":installed,
        "missing_sources":checked.missing,"includes_subject_pack":checked.subject_pack.is_some(),
        "can_import":checked.missing.is_empty()&&foreign.is_empty()
    })))
}
pub async fn import(State(app): State<App>, form: Multipart) -> Result<Json<Value>, ApiError> {
    let checked = load_request(&app, form).await?;
    if !checked.missing.is_empty() {
        return Err(bad(format!(
            "请选择 SHA-256 匹配的本地原件：{}",
            checked.missing.join(", ")
        )));
    }
    tokio::task::spawn_blocking(move || install(&app, checked))
        .await
        .map_err(internal)?
}

fn install(app: &App, mut checked: Checked) -> Result<Json<Value>, ApiError> {
    let id = text(&checked.manifest, "pack_id");
    let subject = text(&checked.manifest, "subject");
    let verified = verify_existing(app, checked.sources.iter().map(|(s, _)| s))?;
    let mut db = app.db.lock().unwrap();
    let (replaced, foreign, _) = conflict_stats(&db, &checked)?;
    if !foreign.is_empty() {
        return Err(err(
            StatusCode::CONFLICT,
            "部分题目归属其他数据包，未修改题库",
        ));
    }
    let mut publish = Published::new();
    let tx = db.transaction().map_err(internal)?;
    let old = old_sources(&tx, id)?;
    let incoming = json!(checked
        .questions
        .iter()
        .map(|q| text(q, "id"))
        .collect::<Vec<_>>())
    .to_string();
    remove_owned(&tx, id, &incoming)?;
    tx.execute("INSERT INTO qpacks VALUES(?1,?2,?3) ON CONFLICT(pack_id) DO UPDATE SET installed_at=excluded.installed_at,data=excluded.data",
        params![id,now(),checked.manifest.to_string()]).map_err(internal)?;
    let installed = packs::get(subject);
    let pack = checked
        .subject_pack
        .as_ref()
        .or(installed.as_deref())
        .unwrap();
    let mut sources = BTreeMap::new();
    for (source, path) in &checked.sources {
        sources.insert(
            text(source, "file_id"),
            save_source(
                app,
                &tx,
                source,
                path.as_ref().unwrap(),
                &mut publish,
                &verified,
            )?,
        );
    }
    for q in &checked.questions {
        let mapped = question_for_bank(
            q.clone(),
            pack,
            &sources[text(q, "qp_file_id")],
            &sources[text(q, "ms_file_id")],
        );
        tx.execute("INSERT INTO questions(id,subject,data) VALUES(?1,?2,?3) ON CONFLICT(id) DO UPDATE SET subject=excluded.subject,data=excluded.data",
            params![text(q,"id"),subject,mapped.to_string()]).map_err(internal)?;
        tx.execute(
            "INSERT OR IGNORE INTO qpack_questions VALUES(?1,?2)",
            params![text(q, "id"), id],
        )
        .map_err(internal)?;
    }
    if let Some(pack) = &mut checked.subject_pack {
        packs::seed_subject(&tx, subject, pack, true).map_err(internal)?;
        let dest = app.data.join("packs").join(subject);
        let backup = checked.stage.path().join("previous-subject");
        let previous = if dest.exists() {
            fs::rename(&dest, &backup).map_err(internal)?;
            Some(backup)
        } else {
            None
        };
        publish.swap = Some((dest.clone(), previous));
        fs::rename(&pack.dir, &dest).map_err(internal)?;
        pack.dir = dest;
    }
    let mut gc = prune(app, &tx, &old)?;
    tx.commit().map_err(internal)?;
    gc.committed = true;
    publish.committed = true;
    if let Some(pack) = checked.subject_pack {
        packs::activate(subject.into(), pack);
    }
    Ok(Json(
        json!({"pack_id":id,"subject":subject,"new_questions":checked.questions.len()-replaced,"updated_questions":replaced}),
    ))
}
pub async fn list(State(app): State<App>) -> Result<Json<Value>, ApiError> {
    let db = app.db.lock().unwrap();
    let mut stmt = db.prepare("SELECT q.data,q.installed_at,count(p.question_id) FROM qpacks q LEFT JOIN qpack_questions p ON p.pack_id=q.pack_id GROUP BY q.pack_id ORDER BY q.installed_at DESC").map_err(internal)?;
    let mut rows = stmt.query([]).map_err(internal)?;
    let mut installed = Vec::new();
    while let Some(row) = rows.next().map_err(internal)? {
        let mut manifest: Value =
            serde_json::from_str(&row.get::<_, String>(0).map_err(internal)?).map_err(internal)?;
        manifest["installed_at"] = json!(row.get::<_, String>(1).map_err(internal)?);
        manifest["installed_questions"] = json!(row.get::<_, u64>(2).map_err(internal)?);
        installed.push(manifest);
    }
    let scans = folder_scan::list_from_db(&db)?;
    Ok(Json(json!({"packs":installed,"scans":scans})))
}

fn old_sources(db: &Connection, id: &str) -> Result<Vec<String>, ApiError> {
    let mut stmt=db.prepare("SELECT json_extract(s.value,'$.sha256') FROM qpacks p,json_each(p.data,'$.sources') s WHERE p.pack_id=?1").map_err(internal)?;
    let rows = stmt.query_map([id], |r| r.get(0)).map_err(internal)?;
    rows.collect::<Result<_, _>>().map_err(internal)
}
fn remove_owned(tx: &Connection, id: &str, keep: &str) -> Result<usize, ApiError> {
    tx.execute("DELETE FROM question_focus WHERE question_id IN (SELECT question_id FROM qpack_questions WHERE pack_id=?1)",[id]).map_err(internal)?;
    let n=tx.execute("DELETE FROM questions WHERE id IN (SELECT question_id FROM qpack_questions WHERE pack_id=?1) AND id NOT IN (SELECT value FROM json_each(?2))",params![id,keep]).map_err(internal)?;
    tx.execute("DELETE FROM qpack_questions WHERE pack_id=?1", [id])
        .map_err(internal)?;
    if n > 0 {
        for (table, col, guard) in [
            ("baskets", "ids", "1"),
            (
                "settings",
                "value",
                "key LIKE 'basket:%' AND json_valid(value)",
            ),
        ] {
            tx.execute_batch(&format!("UPDATE {table} SET {col}=(SELECT json_group_array(j.value) FROM json_each({table}.{col}) j WHERE EXISTS (SELECT 1 FROM questions WHERE id=j.value)) WHERE {guard}")).map_err(internal)?;
        }
    }
    Ok(n)
}
struct Pruned {
    stage: TempDir,
    moved: Vec<(PathBuf, PathBuf)>,
    committed: bool,
}
impl Drop for Pruned {
    fn drop(&mut self) {
        if !self.committed {
            for (old, tmp) in self.moved.iter().rev() {
                let _ = fs::rename(tmp, old);
            }
        }
    }
}
fn prune(app: &App, tx: &Connection, hashes: &[String]) -> Result<Pruned, ApiError> {
    let mut gc = Pruned {
        stage: tempfile::tempdir_in(&app.data).map_err(internal)?,
        moved: vec![],
        committed: false,
    };
    let mut st=tx.prepare("DELETE FROM imports WHERE hash IN (SELECT value FROM json_each(?1))
        AND NOT EXISTS (SELECT 1 FROM qpacks p,json_each(p.data,'$.sources') s WHERE json_extract(s.value,'$.sha256')=imports.hash)
        AND NOT EXISTS (SELECT 1 FROM questions q WHERE imports.id IN (json_extract(q.data,'$.qp_file_id'),json_extract(q.data,'$.ms_file_id'))) RETURNING id").map_err(internal)?;
    let ids = st
        .query_map([json!(hashes).to_string()], |r| r.get::<_, String>(0))
        .map_err(internal)?;
    for id in ids {
        let id = id.map_err(internal)?;
        uuid::Uuid::parse_str(&id).map_err(internal)?;
        let old = app.data.join("files").join(format!("{id}.pdf"));
        tx.execute("DELETE FROM rendered_pages WHERE file_id=?1", [&id])
            .map_err(internal)?;
        let cache = app.data.join("renders/cache").join(&id);
        for (src, dst) in [
            (old, gc.stage.path().join(format!("{id}.pdf"))),
            (cache, gc.stage.path().join(&id)),
        ] {
            match fs::rename(&src, &dst) {
                Ok(()) => gc.moved.push((src, dst)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(internal(e)),
            }
        }
    }
    Ok(gc)
}
pub async fn uninstall(
    State(app): State<App>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    tokio::task::spawn_blocking(move || {
        let mut db = app.db.lock().unwrap();
        let tx = db.transaction().map_err(internal)?;
        let old = old_sources(&tx, &id)?;
        let n = remove_owned(&tx, &id, "[]")?;
        if tx
            .execute("DELETE FROM qpacks WHERE pack_id=?1", [&id])
            .map_err(internal)?
            == 0
        {
            return Err(err(StatusCode::NOT_FOUND, "数据包未安装"));
        }
        let mut gc = prune(&app, &tx, &old)?;
        tx.commit().map_err(internal)?;
        gc.committed = true;
        Ok(Json(
            json!({"pack_id":id,"removed_questions":n,"removed_files":gc.moved.iter().filter(|(path,_)|path.extension().is_some_and(|s|s=="pdf")).count()}),
        ))
    })
    .await
    .map_err(internal)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn supplied_filename_pattern_is_authoritative_for_qp_ms() {
        let mut custom = packs::load(
            "9702",
            &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/packs/9702"),
        )
        .unwrap();
        custom.filename_re = Some(
            regex::Regex::new(r"^exam-(9702)-([msw])([0-9]{2})-(qp|ms)-([0-9]{2})\.pdf$").unwrap(),
        );
        let meta = source_with("exam-9702-s24-qp-22.pdf", Some(&custom)).unwrap();
        assert_eq!(meta["exam_code"], "9702_s24_22");
        assert_eq!(meta["paper_type"], "paper2");
        assert!(source_with("9702_s24_qp_22.pdf", Some(&custom)).is_none());
        assert!(source_with("../exam-9702-s24-qp-22.pdf", Some(&custom)).is_none());
        custom.filename_re = None;
        assert!(source_with("9702_s24_qp_22.pdf", Some(&custom)).is_some());
    }
    #[test]
    fn ownership_refresh_removes_only_withdrawn_questions() {
        let db = Connection::open_in_memory().unwrap();
        init_db(&db).unwrap();
        db.execute_batch("INSERT INTO qpacks VALUES('pack','now','{}');
            INSERT INTO questions VALUES('withdrawn','9702','{}'),('retained','9702','{}'),('unowned','9702','{}');
            INSERT INTO qpack_questions VALUES('withdrawn','pack'),('retained','pack');").unwrap();
        assert_eq!(remove_owned(&db, "pack", r#"["retained"]"#).unwrap(), 1);
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM questions WHERE id IN ('retained','unowned')",
                [],
                |r| r.get::<_, usize>(0)
            )
            .unwrap(),
            2
        );
        assert_eq!(
            db.query_row("SELECT count(*) FROM qpack_questions", [], |r| r
                .get::<_, usize>(0))
                .unwrap(),
            0
        );
    }
}
