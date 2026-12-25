//! SQL filter compiler: every column/operator is fixed here; user values are bound.
use super::*;
use bank::{flag, value, values, FilterSource};
#[cfg(test)]
use bank::Filters;
use rusqlite::params_from_iter;
pub fn init(db: &Connection) -> rusqlite::Result<()> {
    db.create_collation("BANK_NAT", bank::natural)?;
    if !db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='bank_index')",
        [],
        |r| r.get::<_, bool>(0),
    )? {
        let tx = db.unchecked_transaction()?;
        tx.execute_batch(include_str!("bank_index.sql"))?;
        tx.commit()?;
    }
    let old: bool = db.query_row(
        "SELECT instr(sql,'ELSE ''other'' END')>0 FROM sqlite_master WHERE name='questions'",
        [],
        |r| r.get(0),
    )?;
    if old {
        let schema = include_str!("bank_index.sql");
        let tx = db.unchecked_transaction()?;
        tx.execute_batch("DROP TRIGGER bank_insert;DROP TRIGGER bank_update;DROP TRIGGER bank_delete;ALTER TABLE questions DROP COLUMN paper_type;")?;
        tx.execute_batch(
            schema
                .lines()
                .find(|s| s.starts_with("ALTER TABLE questions ADD COLUMN paper_type "))
                .unwrap(),
        )?;
        let i = schema.find("CREATE TRIGGER bank_insert").unwrap();
        tx.execute_batch(&schema[i..])?;
        tx.commit()?;
    }
    db.execute_batch(
        "CREATE VIRTUAL TABLE IF NOT EXISTS bank_fts_vocab USING fts5vocab(questions_fts,instance)",
    )?;
    if !db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='question_terms_fts')",
        [],
        |r| r.get::<_, bool>(0),
    )? {
        let tx = db.unchecked_transaction()?;
        tx.execute_batch(include_str!("bank_lexical.sql"))?;
        tx.commit()?;
    }
    Ok(())
}
pub struct Filter {
    pub sql: String,
    pub args: Vec<String>,
}
impl Filter {
    fn bind(&mut self, s: &str) -> String {
        self.args.push(s.into());
        format!("?{}", self.args.len())
    }
    fn bind_list(&mut self, vals: &[&str]) -> String {
        vals.iter()
            .map(|s| self.bind(s))
            .collect::<Vec<_>>()
            .join(", ")
    }
    fn lexical(&mut self, query: &str) -> String {
        let literal = self.literal_question(query);
        let mut routes = vec![literal];
        if semantic::exact_syllabus_ref(query) {
            let p = self.bind(query);
            routes.push(format!("b.id IN (SELECT t.question_id FROM question_tags t WHERE t.syllabus_ref={p} OR t.syllabus_ref GLOB {p}||'.*')"));
        } else {
            let units = semantic::lexical_query(query);
            if !units.is_empty() {
                let clauses = units
                    .into_iter()
                    .map(|aliases| self.lexical_unit(&aliases))
                    .collect::<Vec<_>>();
                routes.push(format!("({})", clauses.join(" AND ")));
            }
        }
        format!("({})", routes.join(" OR "))
    }

    fn literal_question(&mut self, s: &str) -> String {
        let (metadata, body) = if s.chars().count() >= 3 {
            let phrase = quoted(s);
            (
                format!(
                    "questions_fts MATCH {}",
                    self.bind(&format!("{{title topics_text keyword_text}}:{phrase}"))
                ),
                format!(
                    "questions_fts MATCH {}",
                    self.bind(&format!("text:{phrase}"))
                ),
            )
        } else {
            let p = self.bind(s);
            (
                format!("(instr(lower(title),lower({p})) OR instr(lower(topics_text),lower({p})) OR instr(lower(keyword_text),lower({p})))"),
                format!("instr(lower(text),lower({p}))"),
            )
        };
        format!(
            "(b.rowid IN (SELECT rowid FROM questions_fts WHERE {metadata}) OR
            ((b.legacy=0 OR b.status IN ('reviewed','agent_verified','unclassified','needs_review'))
              AND b.rowid IN (SELECT rowid FROM questions_fts WHERE {body})))"
        )
    }

    fn lexical_unit(&mut self, aliases: &[String]) -> String {
        let english = aliases
            .iter()
            .filter_map(|term| semantic::english_match(term))
            .collect::<Vec<_>>();
        let mut routes = Vec::new();
        if !english.is_empty() {
            let words = self.bind(&english.join(" OR "));
            routes.extend([
                format!("b.rowid IN (SELECT rowid FROM question_terms_fts WHERE question_terms_fts MATCH {words})"),
                syllabus_questions(&format!("syllabus_terms_fts MATCH {words}")),
            ]);
        }
        for text in aliases
            .iter()
            .filter(|term| semantic::english_match(term).is_none())
        {
            routes.push(self.literal_question(text));
            let p = self.bind(text);
            routes.push(syllabus_questions(&format!(
                "instr(lower(s.body),lower({p}))"
            )));
        }
        format!("({})", routes.join(" OR "))
    }

    pub fn new<F: FilterSource>(f: &F) -> Result<Self, ApiError> {
        bank::validate(f)?;
        let mut v = Self {
            sql: String::new(),
            args: vec![],
        };
        let mut terms = vec!["1".into()];
        for (k, col) in [
            ("sourceType", "source_type"),
            ("component", "component"),
            ("variant", "variant"),
            ("paperId", "source"),
            ("paper", "source"),
            ("season", "season"),
        ] {
            let vals = values(f, k);
            if vals.len() == 1 {
                let p = v.bind(vals[0]);
                terms.push(format!("b.{col} = {p}"));
            } else if vals.len() > 1 {
                let placeholders = v.bind_list(&vals);
                terms.push(format!("b.{col} IN ({placeholders})"));
            }
        }
        for (k, col, op) in [
            ("subject", "subject", "="),
            ("confidence", "confidence", "="),
            ("year", "year", "="),
            ("yearFrom", "year", ">="),
            ("yearTo", "year", "<="),
            ("marksMin", "marks", ">="),
            ("marksMax", "marks", "<="),
        ] {
            if let Some(s) = f.first(k) {
                let p = v.bind(s);
                if col == "marks" {
                    terms.push(format!("coalesce(b.marks,0) {op} cast({p} as real)"))
                } else {
                    terms.push(format!("b.{col} {op} {p}"))
                }
            }
        }
        let pts = values(f, "paperType");
        if !pts.is_empty() {
            let mut alternatives = vec![];
            let subject = value(f, "subject");
            for pt in pts {
                for (id, p) in packs::all().iter() {
                    let rule = &p.rules[pt];
                    if rule.is_null() || (!subject.is_empty() && id != &subject) {
                        continue;
                    }
                    let mut term = format!(
                        "(b.subject={} AND b.paper_type={}",
                        v.bind(id),
                        v.bind(rule["basePaper"].as_str().unwrap_or(pt))
                    );
                    if let Some(essay) = rule["essayClass"].as_bool() {
                        let threshold = rule["essayThreshold"].as_u64().unwrap_or(8);
                        term.push_str(&format!(" AND {} EXISTS(SELECT 1 FROM bank_index m WHERE m.subject=b.subject AND m.source=b.source AND m.top_no=b.top_no AND m.marks>={threshold})",if essay{""}else{"NOT"}));
                    }
                    term.push(')');
                    alternatives.push(term);
                }
            }
            terms.push(format!("({})", alternatives.join(" OR ")));
        }
        if flag(f, "needsReview") {
            terms.push("b.needs_review=1".into())
        }
        if flag(f, "excludeReview") {
            terms.push("coalesce(b.needs_review,0)=0 AND coalesce(b.status,'') NOT IN ('needs_review','needs_attention')".into())
        }
        if flag(f, "excludeLowConfidence") {
            terms.push("b.confidence IS NOT 'low'".into())
        }
        if flag(f, "strictPaperSyllabus") {
            let limits = packs::all()
                .iter()
                .map(|(id, p)| {
                    format!(
                        " WHEN '{}' THEN {}",
                        id,
                        p.syllabus["chapters"]
                            .as_object()
                            .into_iter()
                            .flatten()
                            .filter_map(|(k, _)| k.parse::<u32>().ok())
                            .max()
                            .unwrap_or(0)
                    )
                })
                .collect::<String>();
            terms.push(format!("(b.status='unclassified' OR (EXISTS(SELECT 1 FROM question_tags t WHERE t.question_id=b.id AND t.raw IS NOT NULL) AND NOT EXISTS(SELECT 1 FROM question_tags t WHERE t.question_id=b.id AND coalesce(cast(t.syllabus_ref as integer),0) NOT BETWEEN 1 AND CASE b.subject {limits} ELSE 0 END)))"));
        }
        let mut role = String::new();
        if flag(f, "primaryOnly")
            || f.first("includeSecondary")
                .is_some_and(|s| s == "0" || s == "false")
        {
            role.push_str(" AND t.tag_role='primary'")
        }
        if let Some(r) = f
            .first("role")
            .filter(|s| *s == "primary" || *s == "secondary")
        {
            role.push_str(if r == "primary" {
                " AND t.tag_role='primary'"
            } else {
                " AND t.tag_role='secondary'"
            })
        }
        for (k, col) in [
            ("topic", "topic"),
            ("subtopic", "subtopic"),
            ("tagId", "tag_id"),
            ("tag", "tag_id"),
        ] {
            let vals = values(f, k);
            if !vals.is_empty() {
                let pred = if vals.len() == 1 {
                    let p = v.bind(vals[0]);
                    format!("t.{col}={p}")
                } else {
                    let placeholders = v.bind_list(&vals);
                    format!("t.{col} IN ({placeholders})")
                };
                let role = if k == "topic" {
                    format!(" AND (t.raw IS NULL OR (1 {role}))")
                } else {
                    role.clone()
                };
                terms.push(format!(
                    "b.id IN (SELECT t.question_id FROM question_tags t WHERE {pred}{role})"
                ));
            }
        }
        for (k, col) in [
            ("syllabusRef", "syllabus_ref"),
            ("knowledgePointText", "kp_en"),
        ] {
            if let Some(s) = f.first(k) {
                let p = v.bind(s);
                let pred = match k {
                    "syllabusRef" => format!(
                        "(t.{col}={p} OR substr(t.{col},1,length({p})+1)={p}||'.')"
                    ),
                    _ => format!(
                        "(instr(lower(t.kp_cn),lower({p})) OR instr(lower(t.kp_en),lower({p})) OR instr(lower(t.keywords),lower({p})))"
                    ),
                };
                terms.push(format!(
                    "b.id IN (SELECT t.question_id FROM question_tags t WHERE {pred}{role})"
                ));
            }
        }
        if let Some(s) = f.first("keyword") {
            if s.len() > 4000 {
                return Err(bad("关键词过长"));
            }
            {
                let cond = if s.contains('%') || s.contains('_') {
                    format!("keyword_text LIKE {}", v.bind(&format!("%{s}%")))
                } else if s.chars().count() >= 3 {
                    let phrase = format!("keyword_text:{}", quoted(s));
                    format!("questions_fts MATCH {}", v.bind(&phrase))
                } else {
                    format!("instr(lower(keyword_text),lower({}))", v.bind(s))
                };
                terms.push(format!(
                    "b.rowid IN (SELECT rowid FROM questions_fts WHERE {cond})"
                ));
            }
        }
        if let Some(s) = f
            .first("query")
            .or_else(|| f.first("q"))
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if s.len() > 4000 {
                return Err(bad("关键词过长"));
            }
            terms.push(v.lexical(s));
        }
        v.sql = terms.join(" AND ");
        Ok(v)
    }
}
fn quoted(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
}
fn syllabus_questions(condition: &str) -> String {
    format!(
        "b.id IN (SELECT t.question_id FROM syllabus_terms_fts s
        JOIN question_tags t ON t.tag_id=s.tag_id
        JOIN bank_index candidate ON candidate.id=t.question_id AND candidate.subject=s.subject
        WHERE {condition})"
    )
}
fn ordering<F: FilterSource>(f: &F) -> String {
    let desc = if value(f, "sortDirection") == "desc" {
        "DESC"
    } else {
        "ASC"
    };
    let mut parts = vec![];
    if let Some(col) = match value(f, "sortKey").as_str() {
        "marks" => Some("coalesce(b.marks,0)"),
        "paper" => Some("b.source COLLATE BANK_NAT"),
        "question" => Some("b.question_no COLLATE BANK_NAT"),
        "confidence" => Some("coalesce(b.cscore,0)"),
        "review" => Some("coalesce(b.needs_review,0)"),
        "chapter" | "section" => Some("b.section COLLATE BANK_NAT"),
        _ => None,
    } {
        parts.push(format!("{col} {desc}"))
    }
    if value(f, "sort") == "marks_desc" {
        parts.push("coalesce(b.marks,0) DESC".into())
    }
    parts.push(format!("b.year {},b.legacy_season DESC,b.source COLLATE BANK_NAT,coalesce(b.qorder,0),b.id COLLATE BANK_NAT",if value(f,"sort")=="year_asc"{"ASC"}else{"DESC"}));
    parts.join(",")
}
fn rows<F: FilterSource>(
    db: &Connection,
    f: &F,
    filter: &Filter,
    paging: &str,
) -> Result<Vec<Value>, ApiError> {
    let sql=format!("SELECT (SELECT data FROM questions WHERE id=b.id) FROM bank_index b WHERE {} ORDER BY {} {paging}",filter.sql,ordering(f));
    let mut st = db.prepare(&sql).map_err(internal)?;
    let rs = st
        .query_map(params_from_iter(&filter.args), |r| r.get::<_, String>(0))
        .map_err(internal)?;
    rs.map(|r| {
        serde_json::from_str(&r.map_err(internal)?)
            .map(bank::normalize)
            .map_err(internal)
    })
    .collect()
}
pub fn selected<F: FilterSource>(app: &App, f: &F) -> Result<Vec<Value>, ApiError> {
    let filter = Filter::new(f)?;
    rows(&app.db.lock().unwrap(), f, &filter, "")
}
pub fn page<F: FilterSource>(app: &App, f: &F, offset: usize, limit: usize) -> Result<Value, ApiError> {
    let filter = Filter::new(f)?;
    let db = app.db.lock().unwrap();
    let (total, marks): (i64, f64) = db
        .query_row(
            &format!(
                "SELECT count(*),coalesce(sum(b.marks),0) FROM bank_index b WHERE {}",
                filter.sql
            ),
            params_from_iter(&filter.args),
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(internal)?;
    let qs = rows(
        &db,
        f,
        &filter,
        &format!("LIMIT {limit} OFFSET {}", offset.min(i64::MAX as usize)),
    )?;
    Ok(
        json!({"questions":qs,"total":total,"marks":marks,"offset":offset,"limit":limit,"engine":"rust"}),
    )
}
pub fn ids<F: FilterSource>(app: &App, f: &F) -> Result<std::collections::HashSet<String>, ApiError> {
    let p = Filter::new(f)?;
    let db = app.db.lock().unwrap();
    let mut st = db
        .prepare(&format!("SELECT b.id FROM bank_index b WHERE {}", p.sql))
        .map_err(internal)?;
    let rs = st
        .query_map(params_from_iter(&p.args), |r| r.get::<_, String>(0))
        .map_err(internal)?;
    rs.collect::<rusqlite::Result<_>>().map_err(internal)
}
pub fn whole_groups(app: &App, subject: &str, groups: &Value) -> Result<Vec<Value>, ApiError> {
    let db = app.db.lock().unwrap();
    let mut st=db.prepare("SELECT q.data FROM bank_index b JOIN questions q ON q.id=b.id WHERE b.subject=?1 AND (b.source,b.top_no) IN (SELECT json_extract(value,'$[0]'),json_extract(value,'$[1]') FROM json_each(?2)) ORDER BY b.id").map_err(internal)?;
    let rs = st
        .query_map(params![subject, groups.to_string()], |r| {
            r.get::<_, String>(0)
        })
        .map_err(internal)?;
    rs.map(|r| {
        serde_json::from_str(&r.map_err(internal)?)
            .map(bank::normalize)
            .map_err(internal)
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migrates_populated_three_column_database_and_updates_all_projections() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE questions(id TEXT PRIMARY KEY,subject TEXT NOT NULL,data TEXT NOT NULL);
            CREATE TABLE syllabus_points(subject TEXT NOT NULL,tag_id TEXT NOT NULL,data TEXT NOT NULL,PRIMARY KEY(subject,tag_id));",
        )
        .unwrap();
        let mut q = json!({"id":"q","subject":"9702","source":"9702_s23_22","question_no":"4","title":"elasticity","text":"弹性势能","topics":["mechanics"]});
        db.execute(
            "INSERT INTO questions VALUES('q','9702',?1)",
            [q.to_string()],
        )
        .unwrap();
        init(&db).unwrap();
        init(&db).unwrap();
        assert_eq!(
            db.query_row("SELECT year,component,paper_type FROM questions", [], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .unwrap(),
            (2023, "22".into(), "paper2".into())
        );
        let n = |key: &str, val: &str| {
            let f = Filter::new(&Filters::from([(key.into(), val.into())])).unwrap();
            db.query_row(
                &format!("SELECT count(*) FROM bank_index b WHERE {}", f.sql),
                params_from_iter(&f.args),
                |r| r.get::<_, usize>(0),
            )
            .unwrap()
        };
        assert_eq!(n("keyword", "弹性"), 1);
        assert_eq!(n("keyword", "势能"), 1);
        assert_eq!(n("topic", "mechanics"), 1);
        assert_eq!(n("role", "secondary"), 1);
        q["text"] = json!("动量");
        q["topics"] = json!(["forces"]);
        db.execute(
            "INSERT OR REPLACE INTO questions VALUES('q','9702',?1)",
            [q.to_string()],
        )
        .unwrap();
        assert_eq!(n("keyword", "势能"), 0);
        assert_eq!(n("keyword", "动量"), 1);
        assert_eq!(n("topic", "mechanics"), 0);
        assert_eq!(n("topic", "forces"), 1);
        db.execute("DELETE FROM questions WHERE id='q'", [])
            .unwrap();
        for t in ["bank_index", "question_tags", "questions_fts"] {
            assert_eq!(
                db.query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r
                    .get::<_, u64>(0))
                    .unwrap(),
                0
            );
        }
    }
    #[tokio::test]
    async fn bilingual_lexical_search_handles_stems_aliases_catalog_updates_and_review_scope() {
        let db = Connection::open_in_memory().unwrap();
        init_db(&db).unwrap();
        let q = |id: &str, subject: &str, status: &str, title: &str, tag: &str, reference: &str| {
            let body = json!({
                "id": id, "subject": subject, "status": status, "title": title,
                "legacy_metadata":{"tags":[{"tag_id":tag,"syllabus_ref":reference,"tag_role":"primary"}]}
            });
            db.execute(
                "INSERT INTO questions(id,subject,data) VALUES(?1,?2,?3)",
                params![id, subject, body.to_string()],
            )
            .unwrap();
        };
        q(
            "electric",
            "9702",
            "reviewed",
            "Internal resistance changes",
            "linked",
            "12.3.1",
        );
        q(
            "stem",
            "9702",
            "reviewed",
            "Capacitors discharging",
            "otherwise",
            "15.1",
        );
        q(
            "termnotalias",
            "9702",
            "reviewed",
            "Terminal voltage measurement",
            "otherwise",
            "15.1",
        );
        q(
            "pending",
            "9702",
            "needs_review",
            "Internal resistance changes",
            "otherwise",
            "15.1",
        );
        q(
            "other-subject",
            "9708",
            "reviewed",
            "Other material",
            "linked",
            "12.8",
        );
        q(
            "unclassified",
            "9702",
            "unclassified",
            "Original local folder",
            "otherwise",
            "15.1",
        );
        db.execute("INSERT INTO syllabus_points(subject,tag_id,data) VALUES('9702','linked',?1)", [
            json!({"knowledge_point_en":"Kirchhoff network laws","knowledge_point_cn":"基尔霍夫电路定律"}).to_string()
        ]).unwrap();
        let app = App {
            root: PathBuf::new(),
            data: PathBuf::new(),
            db: Arc::new(Mutex::new(db)),
        };
        async fn ids(app: &App, query: &str, include_pending: bool) -> Vec<String> {
            let f = vec![
                ("query".into(), query.into()),
                ("includePending".into(), include_pending.to_string()),
            ];
            let Json(result) = bank::questions(State(app.clone()), Query(f)).await.unwrap();
            result["questions"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v["id"].as_str().unwrap().to_owned())
                .collect()
        }
        assert_eq!(ids(&app, "capacitor discharge", false).await, vec!["stem"]);
        assert_eq!(ids(&app, "内阻", false).await, vec!["electric"]);
        assert_eq!(ids(&app, "内阻", true).await, vec!["electric", "pending"]);
        assert_eq!(ids(&app, "基尔霍夫", false).await, vec!["electric"]);
        assert_eq!(ids(&app, "Kirchhoff law", false).await, vec!["electric"]);
        assert_eq!(ids(&app, "12.3", false).await, vec!["electric"]);
        assert_eq!(ids(&app, "folder", false).await, vec!["unclassified"]);
        app.db.lock().unwrap().execute("UPDATE syllabus_points SET data=?1 WHERE subject='9702' AND tag_id='linked'", [
            json!({"knowledge_point_en":"Electrical transient","knowledge_point_cn":"电学暂态"}).to_string()
        ]).unwrap();
        assert_eq!(ids(&app, "transients", false).await, vec!["electric"]);
        assert!(ids(&app, "基尔霍夫", false).await.is_empty());
    }

    #[tokio::test]
    async fn multi_value_facets_compile_to_in_predicates_and_union_paper_types() {
        let db = Connection::open_in_memory().unwrap();
        init_db(&db).unwrap();
        let insert = |body: Value| {
            db.execute(
                "INSERT INTO questions(id,subject,data) VALUES(?1,?2,?3)",
                params![
                    body["id"].as_str().unwrap(),
                    body["subject"].as_str().unwrap(),
                    body.to_string()
                ],
            )
            .unwrap();
        };
        insert(json!({
            "id": "p1",
            "subject": "9702",
            "source": "9702_s24_12",
            "question_no": "1",
            "paper_type": "paper1",
            "year": 2024,
            "marks": 1,
            "legacy_metadata": {
                "question": {"confidence": "high", "needs_review": 0},
                "paper": {"season": "s", "component": "12", "variant": "2", "source_type": "past_paper"},
                "tags": [{"tag_id": "t1", "tag_role": "primary", "topic": "Work, energy and power", "subtopic": "Sub A"}]
            }
        }));
        insert(json!({
            "id": "p2",
            "subject": "9702",
            "source": "9702_w24_22",
            "question_no": "2",
            "paper_type": "paper2",
            "year": 2024,
            "marks": 4,
            "legacy_metadata": {
                "question": {"confidence": "high", "needs_review": 0},
                "paper": {"season": "w", "component": "22", "variant": "2", "source_type": "specimen"},
                "tags": [{"tag_id": "t2", "tag_role": "primary", "topic": "Forces, density and pressure", "subtopic": "Sub B"}]
            }
        }));
        insert(json!({
            "id": "p3",
            "subject": "9702",
            "source": "9702_m24_22",
            "question_no": "3",
            "paper_type": "paper2",
            "year": 2024,
            "marks": 5,
            "legacy_metadata": {
                "question": {"confidence": "high", "needs_review": 0},
                "paper": {"season": "m", "component": "22", "variant": "2", "source_type": "past_paper"},
                "tags": [{"tag_id": "t1", "tag_role": "primary", "topic": "Work, energy and power", "subtopic": "Sub C"}]
            }
        }));
        insert(json!({
            "id": "e_dr",
            "subject": "9708",
            "source": "9708_s24_22",
            "question_no": "1(a)",
            "paper_type": "paper2",
            "year": 2024,
            "marks": 4,
            "legacy_metadata": {
                "question": {"confidence": "high", "needs_review": 0},
                "paper": {"season": "s", "component": "22", "variant": "2", "source_type": "past_paper"},
                "tags": [{"tag_id": "e1", "tag_role": "primary", "topic": "Macro", "subtopic": "Growth"}]
            }
        }));
        insert(json!({
            "id": "e_essay",
            "subject": "9708",
            "source": "9708_s24_22",
            "question_no": "2(a)",
            "paper_type": "paper2",
            "year": 2024,
            "marks": 12,
            "legacy_metadata": {
                "question": {"confidence": "high", "needs_review": 0},
                "paper": {"season": "s", "component": "22", "variant": "2", "source_type": "past_paper"},
                "tags": [{"tag_id": "e2", "tag_role": "primary", "topic": "Micro", "subtopic": "Elasticity"}]
            }
        }));

        let app = App {
            root: PathBuf::new(),
            data: PathBuf::new(),
            db: Arc::new(Mutex::new(db)),
        };

        async fn query_ids(app: &App, pairs: &[(&str, &str)]) -> Vec<String> {
            let pairs: Vec<(String, String)> = pairs
                .iter()
                .map(|(k, v)| ((*k).into(), (*v).into()))
                .collect();
            let Json(result) = bank::questions(State(app.clone()), Query(pairs))
                .await
                .unwrap();
            let mut ids: Vec<String> = result["questions"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v["id"].as_str().unwrap().to_owned())
                .collect();
            ids.sort();
            ids
        }

        // Multi-value topic (including commas) + multi-value season
        let multi = bank::from_pairs(vec![
            ("subject".into(), "9702".into()),
            ("topic".into(), "Work, energy and power".into()),
            ("topic".into(), "Forces, density and pressure".into()),
            ("season".into(), "s".into()),
            ("season".into(), "w".into()),
        ]);
        let compiled = Filter::new(&multi).unwrap();
        assert!(compiled.sql.contains("b.season IN ("));
        assert!(compiled.sql.contains("t.topic IN ("));
        assert_eq!(
            query_ids(
                &app,
                &[
                    ("subject", "9702"),
                    ("topic", "Work, energy and power"),
                    ("topic", "Forces, density and pressure"),
                    ("season", "s"),
                    ("season", "w"),
                ]
            )
            .await,
            vec!["p1", "p2"]
        );

        // Multi-value paperType union for 9708 paper2dr + paper2essay
        assert_eq!(
            query_ids(
                &app,
                &[
                    ("subject", "9708"),
                    ("paperType", "paper2dr"),
                    ("paperType", "paper2essay"),
                ]
            )
            .await,
            vec!["e_dr", "e_essay"]
        );

        // Multi-value subtopic and sourceType
        assert_eq!(
            query_ids(
                &app,
                &[
                    ("subject", "9702"),
                    ("subtopic", "Sub A"),
                    ("subtopic", "Sub B"),
                    ("sourceType", "past_paper"),
                    ("sourceType", "specimen"),
                ]
            )
            .await,
            vec!["p1", "p2"]
        );
    }
}
