//! Question-bank rules operate on the preserved source metadata, never on PDF text fragments.
use super::*;
#[cfg(test)]
use std::collections::HashSet;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::LazyLock;

pub type Filters = HashMap<String, String>;
pub type MultiFilters = HashMap<String, Vec<String>>;
pub const MAX_FACET_VALUES: usize = 50;
pub const MULTI_VALUE_KEYS: &[&str] = &[
    "topic",
    "subtopic",
    "tagId",
    "tag",
    "paperType",
    "season",
    "component",
    "variant",
    "sourceType",
    "paperId",
    "paper",
];

pub trait FilterSource {
    fn first(&self, k: &str) -> Option<&str>;
    fn values(&self, k: &str) -> Vec<&str>;
    fn entries(&self) -> Vec<(&str, Vec<&str>)>;
}
impl FilterSource for Filters {
    fn first(&self, k: &str) -> Option<&str> {
        self.get(k).map(String::as_str).filter(|s| !s.is_empty())
    }
    fn values(&self, k: &str) -> Vec<&str> {
        self.first(k).into_iter().collect()
    }
    fn entries(&self) -> Vec<(&str, Vec<&str>)> {
        self.iter()
            .map(|(k, v)| {
                (
                    k.as_str(),
                    if v.is_empty() {
                        vec![]
                    } else {
                        vec![v.as_str()]
                    },
                )
            })
            .collect()
    }
}
impl FilterSource for MultiFilters {
    fn first(&self, k: &str) -> Option<&str> {
        self.get(k)
            .and_then(|vs| vs.iter().map(String::as_str).find(|s| !s.is_empty()))
    }
    fn values(&self, k: &str) -> Vec<&str> {
        self.get(k)
            .map(|vs| {
                vs.iter()
                    .map(String::as_str)
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    }
    fn entries(&self) -> Vec<(&str, Vec<&str>)> {
        self.iter()
            .map(|(k, vs)| {
                (
                    k.as_str(),
                    vs.iter()
                        .map(String::as_str)
                        .filter(|s| !s.is_empty())
                        .collect(),
                )
            })
            .collect()
    }
}
pub fn from_pairs(pairs: Vec<(String, String)>) -> MultiFilters {
    let mut out = MultiFilters::new();
    for (k, v) in pairs {
        if v.is_empty() {
            continue;
        }
        if MULTI_VALUE_KEYS.contains(&k.as_str()) {
            let entry = out.entry(k).or_default();
            if !entry.contains(&v) {
                entry.push(v);
            }
        } else {
            out.insert(k, vec![v]);
        }
    }
    out
}

pub fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}
pub fn tags(q: &Value) -> impl Iterator<Item = &Value> {
    q["legacy_metadata"]["tags"]
        .as_array()
        .into_iter()
        .flatten()
}
pub fn number(v: &Value, key: &str) -> f64 {
    v[key].as_f64().unwrap_or(0.0)
}
pub fn top(q: &Value) -> String {
    format!(
        "{}::{}",
        text(q, "source"),
        text(q, "question_no").split('(').next().unwrap_or("")
    )
}
pub fn value<F: FilterSource>(f: &F, k: &str) -> String {
    f.first(k).unwrap_or_default().to_owned()
}
pub fn values<'a, F: FilterSource>(f: &'a F, k: &str) -> Vec<&'a str> {
    f.values(k)
}
pub fn flag<F: FilterSource>(f: &F, k: &str) -> bool {
    f.first(k).is_some_and(|s| ["true", "1", "on"].contains(&s))
}
fn num<F: FilterSource>(f: &F, k: &str) -> Option<f64> {
    f.first(k).and_then(|s| s.parse().ok())
}
pub fn normalize(mut q: Value) -> Value {
    if q["legacy_metadata"].is_null() {
        static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
        let re =
            RE.get_or_init(|| regex::Regex::new(r"^([0-9]{4})_([msw])(\d{2})_(\d{1,2})$").unwrap());
        let source = text(&q, "source").to_owned();
        if let Some(c) = re.captures(&source) {
            if q["year"].is_null() {
                q["year"] = json!(2000 + c[3].parse::<i64>().unwrap());
            }
            let component = &c[4];
            q["paper_type"] = json!(format!("paper{}", &component[..1]));
            q["source_metadata"] = json!({"season":&c[2],"component":component,"variant":component.chars().last().map(|c|c.to_string()),"source_type":"past_paper"});
        }
    }
    static CORRECTIONS: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    let corrections = CORRECTIONS.get_or_init(|| {
        serde_json::from_str(include_str!("../assets/page-corrections.json"))
            .expect("reviewed page corrections")
    });
    let correction = &corrections[text(&q, "id")];
    if correction.is_object()
        && q["source"] == correction["source"]
        && q["question_no"] == correction["questionNo"]
        && q["ms_file_id"] == correction["fileId"]
    {
        q["original_ms_pages"] = correction["originalPages"].clone();
        q["ms_pages"] = correction["pages"].clone();
        q["ms_url"] = json!(format!(
            "/api/files/{}#page={}",
            text(&q, "ms_file_id"),
            correction["pages"][0].as_u64().unwrap()
        ));
        q["source_page_correction"] = correction.clone();
    }
    q
}

pub fn validate<F: FilterSource>(f: &F) -> Result<(), ApiError> {
    let allowed = [
        "query",
        "q",
        "subject",
        "paperType",
        "sourceType",
        "component",
        "variant",
        "paperId",
        "paper",
        "year",
        "yearFrom",
        "yearTo",
        "season",
        "topic",
        "subtopic",
        "syllabusRef",
        "tagId",
        "tag",
        "knowledgePointText",
        "primaryOnly",
        "includeSecondary",
        "confidence",
        "needsReview",
        "includePending",
        "excludeReview",
        "excludeLowConfidence",
        "strictPaperSyllabus",
        "marksMin",
        "marksMax",
        "keyword",
        "sortKey",
        "sortDirection",
        "limit",
        "offset",
        "role",
        "sort",
    ];
    for (k, vs) in f.entries() {
        if !vs.is_empty() && !allowed.contains(&k) {
            return Err(bad(format!("不支持筛选参数 {k}，未扩大搜索范围")));
        }
        if MULTI_VALUE_KEYS.contains(&k) && vs.len() > MAX_FACET_VALUES {
            return Err(bad(format!("{k} 最多选择 {MAX_FACET_VALUES} 项")));
        }
    }
    for (k, options) in [
        ("confidence", vec!["high", "medium", "low"]),
        ("sourceType", vec!["past_paper", "specimen"]),
        ("role", vec!["primary", "secondary", "all"]),
        ("sort", vec!["year_desc", "year_asc", "marks_desc"]),
        ("sortDirection", vec!["asc", "desc"]),
        (
            "sortKey",
            vec![
                "section",
                "paper",
                "question",
                "marks",
                "chapter",
                "confidence",
                "review",
            ],
        ),
    ] {
        if f.values(k).iter().any(|s| !options.contains(s)) {
            return Err(bad(format!("{k} 无效")));
        }
    }
    for k in [
        "year", "yearFrom", "yearTo", "marksMin", "marksMax", "limit", "offset",
    ] {
        if f.first(k).is_some_and(|s| {
            s.parse::<f64>()
                .ok()
                .is_none_or(|n| !n.is_finite() || n < 0.0)
        }) {
            return Err(bad(format!("{k} 必须是非负数")));
        }
    }
    for k in ["year", "yearFrom", "yearTo"] {
        if num(f, k).is_some_and(|n| n.fract() != 0.0 || !(1990.0..=2100.0).contains(&n)) {
            return Err(bad("年份范围无效"));
        }
    }
    for (a, b) in [("yearFrom", "yearTo"), ("marksMin", "marksMax")] {
        if num(f, a).zip(num(f, b)).is_some_and(|(a, b)| a > b) {
            return Err(bad("筛选范围的起点不能大于终点"));
        }
    }
    let subject = value(f, "subject");
    if !subject.is_empty() && packs::get(&subject).is_none() {
        return Err(bad("学科包未安装"));
    }
    for paper in f.values("paperType") {
        if !packs::all()
            .iter()
            .any(|(id, p)| (subject.is_empty() || id == &subject) && !p.rules[paper].is_null())
        {
            return Err(bad("当前学科不支持这个卷别"));
        }
    }
    for k in [
        "primaryOnly",
        "includeSecondary",
        "needsReview",
        "includePending",
        "excludeReview",
        "excludeLowConfidence",
        "strictPaperSyllabus",
    ] {
        if f.first(k)
            .is_some_and(|s| !["true", "false", "1", "0", "on", "off"].contains(&s))
        {
            return Err(bad(format!("{k} 必须是布尔值")));
        }
    }
    Ok(())
}

/// Zero-allocation natural comparator for SQLite `COLLATE BANK_NAT` and facet sorting.
/// Eliminates ~250,000 Regex + Vec + String::to_lowercase() heap allocations per 5k-row sort.
pub fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    if a == b {
        return std::cmp::Ordering::Equal;
    }
    let mut ai = 0usize;
    let mut bi = 0usize;
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    while ai < ab.len() && bi < bb.len() {
        let ad = ab[ai].is_ascii_digit();
        let bd = bb[bi].is_ascii_digit();
        if ad && bd {
            let a_start = ai;
            while ai < ab.len() && ab[ai].is_ascii_digit() {
                ai += 1;
            }
            let b_start = bi;
            while bi < bb.len() && bb[bi].is_ascii_digit() {
                bi += 1;
            }
            let mut at = &ab[a_start..ai];
            while let Some((&b'0', rest)) = at.split_first() {
                at = rest;
            }
            let mut bt = &bb[b_start..bi];
            while let Some((&b'0', rest)) = bt.split_first() {
                bt = rest;
            }
            let cmp = at.len().cmp(&bt.len()).then_with(|| at.cmp(bt));
            if !cmp.is_eq() {
                return cmp;
            }
        } else {
            let a_start = ai;
            while ai < ab.len() && !ab[ai].is_ascii_digit() {
                ai += 1;
            }
            let b_start = bi;
            while bi < bb.len() && !bb[bi].is_ascii_digit() {
                bi += 1;
            }
            let aslice = &a[a_start..ai];
            let bslice = &b[b_start..bi];
            if aslice.is_ascii() && bslice.is_ascii() {
                for (&x, &y) in aslice.as_bytes().iter().zip(bslice.as_bytes()) {
                    let cmp = x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase());
                    if !cmp.is_eq() {
                        return cmp;
                    }
                }
                let cmp = aslice.len().cmp(&bslice.len());
                if !cmp.is_eq() {
                    return cmp;
                }
            } else {
                let mut ac = aslice.chars().flat_map(char::to_lowercase);
                let mut bc = bslice.chars().flat_map(char::to_lowercase);
                loop {
                    match (ac.next(), bc.next()) {
                        (Some(x), Some(y)) => {
                            let cmp = x.cmp(&y);
                            if !cmp.is_eq() {
                                return cmp;
                            }
                        }
                        (Some(_), None) => return std::cmp::Ordering::Greater,
                        (None, Some(_)) => return std::cmp::Ordering::Less,
                        (None, None) => break,
                    }
                }
            }
        }
    }
    (ab.len() - ai).cmp(&(bb.len() - bi))
}

#[cfg(test)]
pub fn selected<F: FilterSource>(qs: Vec<Value>, f: &F) -> Result<Vec<Value>, ApiError> {
    validate(f)?;
    let essays: HashSet<String> = qs
        .iter()
        .filter(|q| number(q, "marks") >= 8.0)
        .map(top)
        .collect();
    let primary = flag(f, "primaryOnly")
        || f.first("includeSecondary")
            .is_some_and(|s| s == "false" || s == "0");
    let keyword = value(f, "keyword");
    let pattern = format!(
        "(?is){}",
        keyword
            .chars()
            .map(|c| match c {
                '%' => ".*".into(),
                '_' => ".".into(),
                c => regex::escape(&c.to_string()),
            })
            .collect::<String>()
    );
    let matcher = regex::Regex::new(&pattern).map_err(internal)?;
    let mut rows: Vec<Value> = qs
        .into_iter()
        .filter(|q| {
            let raw = &q["legacy_metadata"]["question"];
            let p = if q["legacy_metadata"]["paper"].is_object() {
                &q["legacy_metadata"]["paper"]
            } else {
                &q["source_metadata"]
            };
            let eq = |key: &str, v: &str| {
                let vs = f.values(key);
                vs.is_empty() || vs.contains(&v)
            };
            if !eq("subject", text(q, "subject"))
                || !eq("sourceType", text(p, "source_type"))
                || !eq("component", text(p, "component"))
                || !eq("variant", text(p, "variant"))
                || !eq("paperId", text(q, "source"))
                || !eq("paper", text(q, "source"))
                || !eq("season", text(p, "season"))
                || !eq("confidence", text(raw, "confidence"))
            {
                return false;
            }
            let pts = f.values("paperType");
            if !pts.is_empty() {
                let matched = pts.iter().any(|pt| {
                    let base = if pt.starts_with("paper2") {
                        "paper2"
                    } else {
                        pt
                    };
                    if text(q, "paper_type") != base {
                        return false;
                    }
                    if ["paper2dr", "paper2essay"].contains(pt) && text(q, "subject") != "9708" {
                        return false;
                    }
                    if text(q, "subject") == "9708"
                        && ((*pt == "paper2dr" && essays.contains(&top(q)))
                            || (*pt == "paper2essay" && !essays.contains(&top(q))))
                    {
                        return false;
                    }
                    true
                });
                if !matched {
                    return false;
                }
            }
            for (key, n, op) in [
                ("year", number(q, "year"), 0),
                ("yearFrom", number(q, "year"), 1),
                ("yearTo", number(q, "year"), 2),
                ("marksMin", number(q, "marks"), 1),
                ("marksMax", number(q, "marks"), 2),
            ] {
                if num(f, key).is_some_and(|v| match op {
                    0 => n != v,
                    1 => n < v,
                    _ => n > v,
                }) {
                    return false;
                }
            }
            if flag(f, "needsReview") && raw["needs_review"] != 1 {
                return false;
            }
            if flag(f, "excludeReview") && raw["needs_review"] != 0 {
                return false;
            }
            if flag(f, "excludeLowConfidence") && raw["confidence"] == "low" {
                return false;
            }
            if flag(f, "strictPaperSyllabus") {
                let max = if text(q, "subject") == "9702" { 11 } else { 6 };
                let chapters: Vec<i64> = tags(q)
                    .map(|t| {
                        text(t, "syllabus_ref")
                            .split('.')
                            .next()
                            .unwrap_or("")
                            .parse()
                            .unwrap_or(0)
                    })
                    .collect();
                if chapters.is_empty() || chapters.iter().any(|c| !(1..=max).contains(c)) {
                    return false;
                }
            }
            let eligible = || {
                tags(q).filter(|t| {
                    (!primary || t["tag_role"] == "primary")
                        && match value(f, "role").as_str() {
                            "primary" => t["tag_role"] == "primary",
                            "secondary" => t["tag_role"] == "secondary",
                            _ => true,
                        }
                })
            };
            for (fk, tk) in [
                ("topic", "topic"),
                ("subtopic", "subtopic"),
                ("tagId", "tag_id"),
                ("tag", "tag_id"),
            ] {
                let vs = f.values(fk);
                if !vs.is_empty()
                    && !vs.iter().any(|s| {
                        eligible().any(|t| text(t, tk) == *s)
                            || (fk == "topic"
                                && q["legacy_metadata"].is_null()
                                && q["topics"]
                                    .as_array()
                                    .is_some_and(|ts| ts.iter().any(|t| t == *s)))
                    })
                {
                    return false;
                }
            }
            if f.first("syllabusRef").is_some_and(|s| {
                !eligible().any(|t| {
                    text(t, "syllabus_ref") == s
                        || text(t, "syllabus_ref").starts_with(&format!("{s}."))
                })
            }) {
                return false;
            }
            if f.first("knowledgePointText").is_some_and(|s| {
                !eligible().any(|t| {
                    ["knowledge_point_cn", "knowledge_point_en", "keywords"]
                        .iter()
                        .any(|k| text(t, k).to_lowercase().contains(&s.to_lowercase()))
                })
            }) {
                return false;
            }
            if !keyword.is_empty()
                && !([
                    text(q, "source"),
                    text(p, "qp_file"),
                    text(p, "ms_file"),
                    text(q, "question_no"),
                    text(raw, "evidence"),
                ]
                .iter()
                .any(|s| matcher.is_match(s))
                    || tags(q).any(|t| {
                        [
                            "tag_id",
                            "topic",
                            "topic_cn",
                            "subtopic",
                            "subtopic_cn",
                            "knowledge_point_cn",
                            "knowledge_point_en",
                            "keywords",
                        ]
                        .iter()
                        .any(|k| matcher.is_match(text(t, k)))
                    })
                    || (q["legacy_metadata"].is_null()
                        && matcher.is_match(
                            &json!({"text":q["text"],"answer":q["answer"],"title":q["title"],"topics":q["topics"]}).to_string(),
                        )))
            {
                return false;
            }
            let query = f
                .first("query")
                .or_else(|| f.first("q"))
                .map(|s| s.to_lowercase())
                .unwrap_or_default();
            query.is_empty() || q.to_string().to_lowercase().contains(&query)
        })
        .collect();
    rows.sort_by(|a, b| {
        let custom = match value(f, "sortKey").as_str() {
            "marks" => number(a, "marks").total_cmp(&number(b, "marks")),
            "paper" => natural(text(a, "source"), text(b, "source")),
            "question" => natural(text(a, "question_no"), text(b, "question_no")),
            "confidence" => number(&a["legacy_metadata"]["question"], "confidence_score")
                .total_cmp(&number(
                    &b["legacy_metadata"]["question"],
                    "confidence_score",
                )),
            "review" => number(&a["legacy_metadata"]["question"], "needs_review")
                .total_cmp(&number(&b["legacy_metadata"]["question"], "needs_review")),
            "section" | "chapter" => natural(
                a["syllabus_refs"][0].as_str().unwrap_or(""),
                b["syllabus_refs"][0].as_str().unwrap_or(""),
            ),
            _ => std::cmp::Ordering::Equal,
        };
        let custom = if value(f, "sortDirection") == "desc" {
            custom.reverse()
        } else {
            custom
        };
        if !custom.is_eq() {
            return custom;
        }
        if value(f, "sort") == "marks_desc" {
            let c = number(b, "marks").total_cmp(&number(a, "marks"));
            if !c.is_eq() {
                return c;
            }
        }
        let year = number(b, "year").total_cmp(&number(a, "year"));
        let year = if value(f, "sort") == "year_asc" {
            year.reverse()
        } else {
            year
        };
        year.then_with(|| {
            text(&b["legacy_metadata"]["paper"], "season")
                .cmp(text(&a["legacy_metadata"]["paper"], "season"))
        })
        .then_with(|| natural(text(a, "source"), text(b, "source")))
        .then_with(|| {
            number(&a["legacy_metadata"]["question"], "question_order")
                .total_cmp(&number(&b["legacy_metadata"]["question"], "question_order"))
        })
        .then_with(|| natural(text(a, "id"), text(b, "id")))
    });
    Ok(rows)
}

pub async fn questions(
    State(app): State<App>,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Result<Json<Value>, ApiError> {
    let mut f = from_pairs(pairs);
    validate(&f)?;
    if !flag(&f, "includePending") && !flag(&f, "needsReview") {
        f.insert("excludeReview".into(), vec!["true".into()]);
        f.insert("excludeLowConfidence".into(), vec!["true".into()]);
    }
    let offset = num(&f, "offset").unwrap_or(0.) as usize;
    let limit = (num(&f, "limit").unwrap_or(100.) as usize).clamp(1, 500);
    Ok(Json(indexed::page(&app, &f, offset, limit)?))
}

pub(crate) fn db_cache_token(db: &Connection) -> Option<(String, u64, i64)> {
    let instance: Option<String> = db
        .query_row(
            "SELECT value FROM settings WHERE key='__instance_id'",
            [],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten();
    let instance = instance?;
    let data_ver: i64 = db.query_row("PRAGMA data_version", [], |r| r.get(0)).ok()?;
    Some((instance, db.total_changes() as u64, data_ver))
}

static OPTIONS_CACHE: LazyLock<Mutex<HashMap<(String, u64, i64, String), Value>>> =
    LazyLock::new(Default::default);

pub async fn options(
    State(app): State<App>,
    Query(f): Query<Filters>,
) -> Result<Json<Value>, ApiError> {
    let mut only = Filters::new();
    if let Some(s) = f.get("subject") {
        only.insert("subject".into(), s.clone());
    }
    validate(&only)?;
    let subject = only.get("subject").cloned().unwrap_or_default();
    let db = app.db.lock().unwrap();
    let token = db_cache_token(&db);
    if let Some((ref inst, chg, ver)) = token {
        if let Some(cached) =
            OPTIONS_CACHE
                .lock()
                .unwrap()
                .get(&(inst.clone(), chg, ver, subject.clone()))
        {
            return Ok(Json(cached.clone()));
        }
    }
    let mut fields: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    let mut points = BTreeMap::new();
    let mut topics = BTreeMap::new();
    let mut subs = BTreeMap::new();
    for (key, field) in [
        ("paperIds", "source"),
        ("years", "year"),
        ("seasons", "season"),
        ("components", "component"),
        ("variants", "variant"),
    ] {
        let sql = if subject.is_empty() {
            format!("SELECT DISTINCT cast({field} as text) FROM bank_index WHERE {field} IS NOT NULL AND {field}!=''")
        } else {
            format!("SELECT DISTINCT cast({field} as text) FROM bank_index WHERE subject=?1 AND {field} IS NOT NULL AND {field}!=''")
        };
        let mut st = db.prepare(&sql).map_err(internal)?;
        let mut collect_row = |v: rusqlite::Result<String>| -> Result<(), ApiError> {
            fields.entry(key).or_default().insert(v.map_err(internal)?);
            Ok(())
        };
        if subject.is_empty() {
            for v in st
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(internal)?
            {
                collect_row(v)?;
            }
        } else {
            for v in st
                .query_map([subject.as_str()], |r| r.get::<_, String>(0))
                .map_err(internal)?
            {
                collect_row(v)?;
            }
        }
    }
    {
        let sql = if subject.is_empty() {
            "SELECT b.subject,t.raw FROM question_tags t JOIN bank_index b ON b.id=t.question_id WHERE t.raw IS NOT NULL GROUP BY b.subject,t.tag_id,t.topic,t.subtopic ORDER BY b.subject,t.tag_id"
        } else {
            "SELECT b.subject,t.raw FROM question_tags t JOIN bank_index b ON b.id=t.question_id WHERE b.subject=?1 AND t.raw IS NOT NULL GROUP BY b.subject,t.tag_id,t.topic,t.subtopic ORDER BY b.subject,t.tag_id"
        };
        let mut st = db.prepare(sql).map_err(internal)?;
        let rows: Vec<(String, String)> = if subject.is_empty() {
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(internal)?
                .collect::<rusqlite::Result<_>>()
                .map_err(internal)?
        } else {
            st.query_map([subject.as_str()], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(internal)?
                .collect::<rusqlite::Result<_>>()
                .map_err(internal)?
        };
        for (subj, raw) in rows {
            let t: Value = serde_json::from_str(&raw).map_err(internal)?;
            let mut translated = t.clone();
            syllabus::overlay(&subj, &mut translated);
            let id = format!("{}:{}", &subj, text(&t, "tag_id"));
            points.entry(id).or_insert_with(|| {
                json!({"tagId":t["tag_id"],"subject":subj,"syllabusRef":t["syllabus_ref"],"en":translated["knowledge_point_en"],"cn":translated["knowledge_point_cn"]})
            });
            for (map, key, cn) in [
                (&mut topics, "topic", "topic_cn"),
                (&mut subs, "subtopic", "subtopic_cn"),
            ] {
                map.entry(text(&t, key).to_owned())
                    .or_insert_with(|| json!({"value":t[key],"en":t[key],"cn":t[cn]}));
            }
        }
    }
    {
        let sql = if subject.is_empty() {
            "SELECT subject,data FROM syllabus_points ORDER BY subject,tag_id"
        } else {
            "SELECT subject,data FROM syllabus_points WHERE subject=?1 ORDER BY subject,tag_id"
        };
        let mut st = db.prepare(sql).map_err(internal)?;
        let rows: Vec<(String, String)> = if subject.is_empty() {
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(internal)?
                .collect::<rusqlite::Result<_>>()
                .map_err(internal)?
        } else {
            st.query_map([subject.as_str()], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(internal)?
                .collect::<rusqlite::Result<_>>()
                .map_err(internal)?
        };
        for (s, raw) in rows {
            let mut t: Value = serde_json::from_str(&raw).map_err(internal)?;
            syllabus::overlay(&s, &mut t);
            points.insert(
                format!("{}:{}", s, text(&t, "tag_id")),
                json!({"tagId":t["tag_id"],"subject":s,"syllabusRef":t["syllabus_ref"],"en":t["knowledge_point_en"],"cn":t["knowledge_point_cn"]}),
            );
            topics.insert(
                text(&t, "topic").into(),
                json!({"value":t["topic"],"en":t["topic"],"cn":t["topic_cn"]}),
            );
        }
    }
    let mut result = serde_json::to_value(fields).map_err(internal)?;
    let mut topics: Vec<_> = topics.into_values().collect();
    topics.sort_by(|a, b| natural(text(a, "value"), text(b, "value")));
    let mut subs: Vec<_> = subs.into_values().collect();
    subs.sort_by(|a, b| natural(text(a, "value"), text(b, "value")));
    result["topics"] = json!(topics);
    result["subtopics"] = json!(subs);
    result["tags"] = json!(points.into_values().collect::<Vec<_>>());
    if let Some((inst, chg, ver)) = token {
        let mut cache = OPTIONS_CACHE.lock().unwrap();
        if cache.len() >= 32 {
            cache.clear();
        }
        cache.insert((inst, chg, ver, subject), result.clone());
    }
    Ok(Json(result))
}

pub async fn summary(State(app): State<App>) -> Result<Json<Value>, ApiError> {
    let db = app.db.lock().unwrap();
    let total_questions: u64 = db
        .query_row("SELECT count(*) FROM questions", [], |r| r.get(0))
        .map_err(internal)?;
    let mut stmt = db
        .prepare(
            "SELECT b.subject, coalesce(b.source, ''), b.year, coalesce(b.season, ''), coalesce(b.variant, ''), coalesce(b.paper_type, ''), count(*)
             FROM bank_index b
             WHERE b.status = 'unclassified'
               AND NOT EXISTS (SELECT 1 FROM qpack_questions pq WHERE pq.question_id = b.id)
             GROUP BY b.subject, b.source, b.year, b.season, b.variant, b.paper_type
             ORDER BY coalesce(b.year, 0) DESC, b.subject ASC, b.source ASC",
        )
        .map_err(internal)?;
    let rows = stmt
        .query_map([], |r| {
            Ok(json!({
                "subject": r.get::<_, String>(0)?,
                "source": r.get::<_, String>(1)?,
                "year": r.get::<_, Option<i64>>(2)?,
                "season": r.get::<_, String>(3)?,
                "variant": r.get::<_, String>(4)?,
                "paper_type": r.get::<_, String>(5)?,
                "question_count": r.get::<_, u64>(6)?,
            }))
        })
        .map_err(internal)?;
    let scanned_papers = rows.collect::<Result<Vec<_>, _>>().map_err(internal)?;
    Ok(Json(json!({
        "total_questions": total_questions,
        "scanned_papers": scanned_papers,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn groups_and_secondary_are_not_silently_broadened() {
        let q = |id: &str, r: &str, m: i64| json!({"id":id,"subject":"9708","source":"p","question_no":r,"marks":m,"paper_type":"paper2","year":2025,"legacy_metadata":{"question":{"confidence":"high","needs_review":0},"paper":{"season":"s"},"tags":[{"tag_id":"a","tag_role":"primary","syllabus_ref":"1.1","topic":"X"},{"tag_id":"b","tag_role":"secondary","syllabus_ref":"2.1","topic":"Y"}]}});
        let qs = vec![
            q("1", "1(a)", 2),
            q("2", "1(b)", 6),
            q("3", "2(a)", 8),
            q("4", "2(b)", 12),
        ];
        let mut f = Filters::from([("paperType".into(), "paper2dr".into())]);
        assert_eq!(selected(qs.clone(), &f).unwrap().len(), 2);
        f.insert("paperType".into(), "paper2essay".into());
        assert_eq!(selected(qs.clone(), &f).unwrap().len(), 2);
        f.insert("primaryOnly".into(), "true".into());
        f.insert("tagId".into(), "b".into());
        assert_eq!(selected(qs, &f).unwrap().len(), 0);
        f.insert("yearFrom".into(), "2026".into());
        f.insert("yearTo".into(), "2020".into());
        assert!(validate(&f).is_err());
    }

    #[test]
    fn zero_alloc_natural_sort_orders_numeric_and_bilingual_keys() {
        let mut items = vec![
            "10",
            "2",
            "1(b)",
            "1(a)",
            "1",
            "9702_s24_12",
            "9702_s24_2",
            "02",
        ];
        items.sort_by(|a, b| natural(a, b));
        assert_eq!(
            items,
            vec![
                "1",
                "1(a)",
                "1(b)",
                "2",
                "02",
                "10",
                "9702_s24_2",
                "9702_s24_12"
            ]
        );
        assert_eq!(natural("Topic A", "topic a"), std::cmp::Ordering::Equal);
    }

    #[test]
    fn validates_multi_value_facets_paper_types_enums_and_caps() {
        let valid = from_pairs(vec![
            ("subject".into(), "9708".into()),
            ("paperType".into(), "paper2dr".into()),
            ("paperType".into(), "paper2essay".into()),
            ("sourceType".into(), "past_paper".into()),
            ("sourceType".into(), "specimen".into()),
            ("topic".into(), "Work, energy and power".into()),
            ("topic".into(), "Forces, density and pressure".into()),
            ("season".into(), "s".into()),
            ("season".into(), "w".into()),
        ]);
        assert!(validate(&valid).is_ok());
        assert_eq!(
            values(&valid, "topic"),
            vec!["Work, energy and power", "Forces, density and pressure"]
        );
        let too_many = from_pairs(
            (0..=MAX_FACET_VALUES)
                .map(|i| ("topic".into(), format!("T{i}")))
                .collect(),
        );
        assert!(validate(&too_many).is_err());
    }
}
