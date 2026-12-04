//! Native selection, syllabus allocation and whole-question/choice-section rules.
//! PDF parsing and rendering stay in the existing engine adapters.
use super::*;
use bank::{natural, number, text};
use std::collections::{BTreeMap, HashMap, HashSet};
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Bucket {
    key: String,
    label: String,
    topic: String,
    historical_marks: f64,
    historical_questions: usize,
    historical_share: f64,
    requested_share: f64,
    target_marks: usize,
    selected_marks: usize,
    selected_questions: usize,
}
#[derive(Clone)]
struct Candidate {
    row: Value,
    members: Vec<Value>,
    keys: HashSet<String>,
    marks: usize,
    section: String,
    family: Option<String>,
}
#[derive(Clone)]
struct Node {
    allocation: Vec<usize>,
    deficit: usize,
    previous: Option<Arc<Node>>,
    chosen: Option<(usize, usize)>,
}
pub fn row(q: &Value) -> Value {
    let raw = &q["legacy_metadata"]["question"];
    let p = &q["legacy_metadata"]["paper"];
    let ts: Vec<_> = bank::tags(q).collect();
    let mut primary = ts
        .iter()
        .find(|t| t["tag_role"] == "primary")
        .copied()
        .cloned()
        .unwrap_or(json!({}));
    syllabus::overlay(text(q, "subject"), &mut primary);
    let mut v = json!({"paperId":q["source"],"paperType":match text(q,"paper_type"){"paper1"=>"Paper 1","paper2"=>"Paper 2","paper3"=>"Paper 3",_=>"Other"},"year":q["year"],"questionRef":q["question_no"],"questionOrder":raw["question_order"],"qpPdfPage":raw["qp_pdf_page"],"msPdfPage":q["ms_pages"][0].as_u64().map(Value::from).unwrap_or_else(||raw["ms_pdf_page"].clone()),"marksTotal":q["marks"],"tagCount":ts.len(),"primaryTagId":primary["tag_id"],"tagIds":ts.iter().map(|t|text(t,"tag_id")).collect::<Vec<_>>().join(";"),"allTagIds":ts.iter().map(|t|text(t,"tag_id")).collect::<Vec<_>>().join(";"),"syllabusRefs":ts.iter().map(|t|text(t,"syllabus_ref")).collect::<Vec<_>>().join(";"),"weightedMarksSum":ts.iter().map(|t|number(t,"weighted_marks_for_tag")).sum::<f64>(),"confidence":raw["confidence"],"confidenceScore":raw["confidence_score"],"needsReview":raw["needs_review"],"evidence":raw["evidence"]});
    for (to, from) in [
        ("season", "season"),
        ("component", "component"),
        ("variant", "variant"),
        ("sourceType", "source_type"),
        ("qpFile", "qp_file"),
        ("msFile", "ms_file"),
    ] {
        v[to] = p[from].clone();
    }
    for (to, from) in [
        ("topic", "topic"),
        ("topicCn", "topic_cn"),
        ("subtopic", "subtopic"),
        ("subtopicCn", "subtopic_cn"),
        ("knowledgePointCn", "knowledge_point_cn"),
        ("knowledgePointEn", "knowledge_point_en"),
    ] {
        v[to] = primary[from].clone();
    }
    for field in [
        "id",
        "qp_regions",
        "ms_regions",
        "layout_hints",
        "syllabus_tags",
        "subparts",
        "mcq_answer",
        "variant_dedup_key",
    ] {
        v[field] = q[field].clone();
    }
    v["legacySource"] = if q["legacy_metadata"].is_null() {
        Value::Null
    } else {
        json!(true)
    };
    if q["legacy_metadata"].is_null() {
        v["qpPdfPage"] = q["qp_pages"][0].clone();
        v["msPdfPage"] = q["ms_pages"][0].clone();
    }
    if let Some(component) = text(q, "paper_type").strip_prefix("paper") {
        v["paperType"] = json!(format!("Paper {component}"));
    }
    v
}
pub fn variant_family(q: &Value) -> Option<String> {
    q["variant_dedup_key"]
        .as_str()
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}
fn key(q: &Value) -> String {
    format!("{}::{}", text(q, "paperId"), text(q, "questionRef"))
}
fn section(reference: &str) -> String {
    reference.split('.').take(2).collect::<Vec<_>>().join(".")
}
fn answer_section(q: &Value, rule: &Value) -> String {
    if q["year"].as_u64().unwrap_or(0) < rule["sectionFromYear"].as_u64().unwrap_or(0) {
        return String::new();
    }
    rule["sectionByQuestion"][text(q, "questionRef").split('(').next().unwrap_or("")]
        .as_str()
        .unwrap_or("")
        .into()
}
fn complete(c: &Candidate, rule: &Value) -> bool {
    let spec = &rule["memberRules"][&c.section];
    if spec["marks"].as_u64() != Some(c.marks as u64) {
        return false;
    }
    let parts: Vec<_> = c
        .members
        .iter()
        .flat_map(|m| {
            if let Some(parts) = m["subparts"].as_array().filter(|parts| !parts.is_empty()) {
                parts
                    .iter()
                    .map(|p| (text(p, "ref"), p["marks"].as_f64()))
                    .collect::<Vec<_>>()
            } else {
                vec![(text(m, "questionRef"), m["marksTotal"].as_f64())]
            }
        })
        .collect();
    if let Some(expected) = spec["requiredParts"].as_object() {
        return parts.len() == expected.len()
            && expected.iter().all(|(suffix, marks)| {
                parts.iter().any(|(reference, value)| {
                    reference.ends_with(suffix) && *value == marks.as_f64()
                })
            });
    }
    parts.len() >= spec["minMembers"].as_u64().unwrap_or(1) as usize
}
pub fn revise(plan: &mut Value) {
    let pack = packs::get(plan["filters"]["subject"].as_str().unwrap_or(""));
    let rule = pack
        .as_ref()
        .map(|p| &p.rules[plan["paperType"].as_str().unwrap_or("")])
        .unwrap_or(&Value::Null);
    let items = plan["questions"].as_array().unwrap();
    let printed: f64 = items
        .iter()
        .map(|q| number(&q["question"], "marksTotal"))
        .sum();
    let sections = plan["answerSections"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let complete_in = |id: &str| {
        items
            .iter()
            .filter(|item| {
                let row = &item["question"];
                let members = item["members"].as_array().cloned().unwrap_or_default();
                let candidate = Candidate {
                    row: row.clone(),
                    members,
                    marks: number(row, "marksTotal") as usize,
                    section: answer_section(row, rule),
                    keys: HashSet::new(),
                    family: None,
                };
                candidate.section == id && complete(&candidate, rule)
            })
            .count()
    };
    let actual = if sections.is_empty() {
        printed
    } else {
        sections
            .iter()
            .map(|s| {
                complete_in(text(s, "id")).min(s["answerCount"].as_u64().unwrap() as usize) as f64
                    * number(s, "marksPerQuestion")
            })
            .sum()
    };
    let exact = actual == number(plan, "targetMarks")
        && (sections.is_empty()
            || sections.iter().all(|s| {
                complete_in(text(s, "id")) == s["questionCount"].as_u64().unwrap() as usize
            }));
    let (locked_count, locked_marks) = items
        .iter()
        .filter(|item| item["locked"] == true)
        .fold((0, 0.0), |(count, marks), item| {
            (count + 1, marks + number(&item["question"], "marksTotal"))
        });
    let count = items.len();
    let selected: Vec<_> = items
        .iter()
        .map(|q| {
            (
                text(q, "bucketKey").to_owned(),
                number(&q["question"], "marksTotal"),
            )
        })
        .collect();
    plan["actualMarks"] = json!(actual);
    plan["printedMarks"] = json!(printed);
    plan["actualQuestions"] = json!(count);
    plan["lockedQuestions"] = json!(locked_count);
    plan["lockedMarks"] = json!(locked_marks);

    plan["exactTarget"] = json!(exact);
    if let Some(bs) = plan["buckets"].as_array_mut() {
        for b in bs {
            let members: Vec<_> = selected
                .iter()
                .filter(|(key, _)| key == text(b, "key"))
                .collect();
            b["selectedMarks"] = json!(members.iter().map(|(_, m)| m).sum::<f64>());
            b["selectedQuestions"] = json!(members.len());
        }
    }
    let mut warnings: Vec<String> = plan["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|s| !s.starts_with("选题已调整"))
        .map(str::to_owned)
        .collect();
    warnings.push(if exact{"选题已调整，分值与整题／选答规则保持一致。".to_owned()}else{format!("选题已调整：可作答 {actual} 分，卷面 {printed} 分。专题练习可导出；模拟卷需满足目标分值和选答规则。")});
    plan["warnings"] = json!(warnings);
    plan["shortageAdjustments"]=json!(plan["buckets"].as_array().into_iter().flatten().filter(|b|number(b,"selectedMarks")<number(b,"targetMarks")).map(|b|json!({"bucketKey":b["key"],"bucketLabel":b["label"],"targetMarks":b["targetMarks"],"selectedMarks":b["selectedMarks"],"missingMarks":number(b,"targetMarks")-number(b,"selectedMarks"),"redistributedTo":[]})).collect::<Vec<_>>());
}
fn select(candidates: &[Candidate], buckets: &[Bucket], target: usize) -> Vec<(usize, usize)> {
    let mut ranked: Vec<usize> = (0..candidates.len()).collect();
    let weight = |c: &Candidate| {
        buckets
            .iter()
            .filter(|b| c.keys.contains(&b.key))
            .map(|b| b.target_marks)
            .max()
            .unwrap_or(0)
    };
    ranked.sort_by(|&a, &b| {
        weight(&candidates[b])
            .cmp(&weight(&candidates[a]))
            .then_with(|| {
                number(&candidates[b].row, "year").total_cmp(&number(&candidates[a].row, "year"))
            })
            .then_with(|| natural(&key(&candidates[a].row), &key(&candidates[b].row)))
    });
    // Treat each variant family as one multiple-choice group. Alternatives are evaluated
    // against the previous reachable states, never against each other.
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut family_indices = HashMap::new();
    for ci in ranked {
        let position = if let Some(family) = &candidates[ci].family {
            *family_indices.entry(family).or_insert_with(|| {
                groups.push(Vec::new());
                groups.len() - 1
            })
        } else {
            groups.push(Vec::new());
            groups.len() - 1
        };
        groups[position].push(ci);
    }
    let mut reachable: Vec<Vec<Arc<Node>>> = vec![Vec::new(); target + 1];
    reachable[0].push(Arc::new(Node {
        allocation: vec![0; buckets.len()],
        deficit: buckets.iter().map(|b| b.target_marks).sum(),
        previous: None,
        chosen: None,
    }));
    for group in groups {
        let previous_group = (group.len() > 1).then(|| reachable.clone());
        for ci in group {
            let c = &candidates[ci];
            let m = c.marks;
            if m == 0 || m > target {
                continue;
            }
            let matching: Vec<_> = buckets
                .iter()
                .enumerate()
                .filter(|(_, b)| c.keys.contains(&b.key))
                .map(|(i, _)| i)
                .collect();
            let matching = if matching.is_empty() {
                (0..buckets.len()).collect()
            } else {
                matching
            };
            if matching.is_empty() {
                continue;
            }
            for total in (0..=target - m).rev() {
                let previous = previous_group.as_ref().unwrap_or(&reachable)[total].clone();
                if previous.is_empty() {
                    continue;
                }
                let next = total + m;
                let mut options = reachable[next].clone();
                let mut seen: HashSet<Vec<usize>> =
                    options.iter().map(|n| n.allocation.clone()).collect();
                for state in previous {
                    let mut choices = matching.clone();
                    choices.sort_by(|&a, &b| {
                        let a_def = buckets[a].target_marks as i64 - state.allocation[a] as i64;
                        let b_def = buckets[b].target_marks as i64 - state.allocation[b] as i64;
                        b_def
                            .cmp(&a_def)
                            .then_with(|| natural(&buckets[a].key, &buckets[b].key))
                    });
                    let bi = choices[0];
                    let mut allocation = state.allocation.clone();
                    allocation[bi] += m;
                    if !seen.insert(allocation.clone()) {
                        continue;
                    }
                    let deficit = state.deficit
                        - m.min(
                            buckets[bi]
                                .target_marks
                                .saturating_sub(state.allocation[bi]),
                        );
                    options.push(Arc::new(Node {
                        allocation,
                        deficit,
                        previous: Some(state),
                        chosen: Some((ci, bi)),
                    }));
                }
                options.sort_by_key(|s| s.deficit);
                options.truncate(8);
                reachable[next] = options;
            }
        }
        if reachable[target].first().is_some_and(|s| s.deficit == 0) {
            break;
        }
    }
    let total = reachable.iter().rposition(|v| !v.is_empty()).unwrap_or(0);
    let mut chosen = Vec::new();
    let mut node = reachable[total].first().cloned();
    while let Some(n) = node {
        if let Some(choice) = n.chosen {
            chosen.push(choice);
        }
        node = n.previous.clone();
    }
    chosen.reverse();
    chosen
}
fn flag(input: &Value, key: &str) -> bool {
    input[key] == true || input[key] == "true"
}
pub fn manual(qs: &[Value], subject: &str, title: &str) -> Result<Value, ApiError> {
    let paper = qs.first().map(|q| text(q, "paper_type")).unwrap_or("");
    if packs::get(subject).is_none_or(|p| p.rules[paper].is_null()) {
        return Err(bad("所选题目尚未具有可靠的卷别映射"));
    }
    let mut families = HashSet::new();
    if qs
        .iter()
        .filter_map(variant_family)
        .any(|key| !families.insert(key))
    {
        return Err(bad(
            "试卷篮包含同一变体组。请在智能组卷中调整题目或变体防撞开关。",
        ));
    }
    let members: Vec<_> = qs.iter().map(row).collect();
    let marks = members
        .iter()
        .map(|q| number(q, "marksTotal").round() as i64)
        .sum::<i64>();
    if marks <= 0 {
        return Err(bad("请先核对所选题目的分值"));
    }
    let items:Vec<_>=members.into_iter().map(|q|json!({"key":key(&q),"bucketKey":"selected","bucketLabel":"自选试题","members":[q.clone()],"question":q,"replacementCandidates":[]})).collect();
    Ok(
        json!({"title":if title.trim().is_empty(){"Selected practice"}else{title},"mode":"assignment","paperType":paper,"basis":"subchapter","targetMarks":marks,"actualMarks":marks,"printedMarks":marks,"actualQuestions":items.len(),"exactTarget":true,"filters":{"subject":subject},"questions":items,"buckets":[],"answerSections":[],"warnings":[],"shortageAdjustments":[],"excludedSummary":{"totalBeforeTeacherDefaults":qs.len(),"totalAfterTeacherDefaults":qs.len(),"excludedTotal":0,"lowConfidence":0,"needsReview":0,"paperSyllabusMismatch":0},"selectionEngine":"rust"}),
    )
}
pub async fn generate(app: &App, input: &Value) -> Result<Value, ApiError> {
    if !input.is_object() {
        return Err(bad("组卷参数必须是对象"));
    }
    for key in ["yearFrom", "yearTo"] {
        if !input[key].is_null() && input[key].as_i64().is_none() {
            return Err(bad("年份必须是整数"));
        }
    }
    let default_subject = packs::default_code();
    let subject = input["subject"].as_str().unwrap_or(&default_subject);
    let pack = packs::get(subject).ok_or_else(|| bad("学科包未安装"))?;
    let paper = input["paperType"].as_str().unwrap_or("paper1");
    let rule = &pack.rules[paper];
    if rule.is_null() {
        return Err(bad("当前学科不支持这个卷别"));
    }
    let mode = input["mode"].as_str().unwrap_or("assignment");
    if !["assignment", "paper"].contains(&mode) {
        return Err(bad("组卷方式无效"));
    }
    let selected_tags = input["syllabusTagIds"]
        .as_array()
        .map(|v| {
            v.iter()
                .map(|t| {
                    t.as_str()
                        .ok_or_else(|| bad("考纲选择必须使用有效的考点编号"))
                })
                .collect::<Result<Vec<_>, ApiError>>()
        })
        .transpose()?
        .unwrap_or_default();
    if selected_tags.len() > 1500
        || selected_tags
            .iter()
            .any(|id| pack.syllabus["points"][*id].is_null())
        || selected_tags.iter().collect::<HashSet<_>>().len() != selected_tags.len()
        || (!input["syllabusTagIds"].is_null() && !input["syllabusTagIds"].is_array())
    {
        return Err(bad("考纲选择包含重复或不存在的考点"));
    }
    let prevent_variants = input["preventVariants"] != false;
    if !input["preventVariants"].is_null() && !input["preventVariants"].is_boolean() {
        return Err(bad("变体防撞开关无效"));
    }
    let weight_mode = input["weightMode"].as_str().unwrap_or("frequency");
    if !["frequency", "equal", "manual"].contains(&weight_mode) {
        return Err(bad("未知的考点权重模式"));
    }
    let manual_weights = input["syllabusWeights"].as_object();
    if weight_mode == "manual" && !selected_tags.is_empty() {
        let valid = manual_weights.is_some_and(|ws| {
            ws.len() == selected_tags.len()
                && selected_tags.iter().all(|id| {
                    ws.get(*id)
                        .and_then(Value::as_f64)
                        .is_some_and(|w| w.is_finite() && w > 0.0 && w <= 100.0)
                })
        });
        if !valid {
            return Err(bad("每个所选考点都需要 0–100 之间的正权重"));
        }
    }
    let locked_ids = input["lockedQuestionIds"]
        .as_array()
        .map(|v| {
            v.iter()
                .map(|q| {
                    q.as_str()
                        .filter(|s| !s.is_empty() && s.len() <= 250)
                        .ok_or_else(|| bad("必考题标识无效"))
                })
                .collect::<Result<Vec<_>, ApiError>>()
        })
        .transpose()?
        .unwrap_or_default();
    if locked_ids.len() > 200
        || locked_ids.iter().collect::<HashSet<_>>().len() != locked_ids.len()
        || (!input["lockedQuestionIds"].is_null() && !input["lockedQuestionIds"].is_array())
    {
        return Err(bad("锁定题最多 200 道，且不可重复"));
    }
    let selected_tags_set: HashSet<_> = selected_tags.iter().copied().collect();
    let basis = if selected_tags.is_empty() {
        input["basis"].as_str().unwrap_or("subchapter")
    } else {
        "knowledgePoint"
    };
    if !["subchapter", "knowledgePoint"].contains(&basis) {
        return Err(bad("比例依据无效"));
    }
    let fixed = mode == "paper" && rule["formatType"] != "mcq_omr";
    let target = if fixed || input["targetMarks"].is_null() {
        rule["targetMarks"].as_u64().unwrap_or(30)
    } else {
        input["targetMarks"]
            .as_u64()
            .ok_or_else(|| bad("目标分值必须是整数"))?
    } as usize;
    if !(1..=300).contains(&target) {
        return Err(bad("每次组卷的目标分值需在 1–300 之间"));
    }
    let answer_sections = if mode == "paper" {
        rule["answerSections"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    } else {
        vec![]
    };
    let mut filters = bank::Filters::from([
        ("subject".into(), subject.into()),
        ("paperType".into(), paper.into()),
        (
            "yearFrom".into(),
            input["yearFrom"]
                .as_i64()
                .unwrap_or(2020)
                .max(if answer_sections.is_empty() {
                    1990
                } else {
                    2023
                })
                .to_string(),
        ),
        (
            "yearTo".into(),
            input["yearTo"].as_i64().unwrap_or(2026).to_string(),
        ),
        (
            "excludeReview".into(),
            (rule["teacherDefaults"] != false && !flag(input, "includeReview")).to_string(),
        ),
        (
            "excludeLowConfidence".into(),
            (!flag(input, "includeLowConfidence")).to_string(),
        ),
        (
            "strictPaperSyllabus".into(),
            (rule["teacherDefaults"] != false).to_string(),
        ),
    ]);
    if !flag(input, "includeSpecimen") && rule["teacherDefaults"] != false {
        filters.insert("sourceType".into(), "past_paper".into());
    }
    for k in ["keyword", "knowledgePointText"] {
        if let Some(s) = input[k].as_str().filter(|s| !s.trim().is_empty()) {
            filters.insert(k.into(), s.trim().into());
        }
    }
    let matches = indexed::selected(app, &filters)?;
    let locked: Vec<_> = locked_ids
        .iter()
        .map(|id| get_question(app, id))
        .collect::<Result<_, _>>()?;
    let base_paper = rule["basePaper"].as_str().unwrap_or(paper);
    if locked.iter().any(|q| {
        q["subject"] != subject
            || q["paper_type"] != base_paper
            || q["kind"] == "demo"
            || !q["marks"]
                .as_f64()
                .is_some_and(|m| m.is_finite() && m > 0.0 && m.fract() == 0.0)
    }) {
        return Err(bad("必考题必须属于当前学科与卷别，并有核实分值"));
    }
    let group_whole = mode == "paper" && rule["wholeQuestion"] != false;
    let group_key = |q: &Value| {
        if group_whole {
            bank::top(q)
        } else {
            text(q, "id").to_owned()
        }
    };
    // Multiple basket subparts in one mock-paper group become one locked question group.
    let mut locked_seen = HashSet::new();
    let lock_order: Vec<_> = locked
        .iter()
        .map(group_key)
        .filter(|id| locked_seen.insert(id.clone()))
        .collect();
    if matches.is_empty() && locked.is_empty() {
        return Err(bad("这个范围内没有满足考纲和复核条件的题目，请调整筛选"));
    }
    let simple_bucket = |key: &str, label: &str| Bucket {
        key: key.into(),
        label: label.into(),
        topic: String::new(),
        historical_marks: 0.,
        historical_questions: 0,
        historical_share: 0.,
        requested_share: 0.,
        target_marks: 0,
        selected_marks: 0,
        selected_questions: 0,
    };
    let mut coverage: BTreeMap<String, (Bucket, HashSet<String>)> = BTreeMap::new();
    for q in &matches {
        for tag in bank::tags(q) {
            let k = if basis == "knowledgePoint" {
                text(tag, "tag_id").to_owned()
            } else {
                section(text(tag, "syllabus_ref"))
            };
            let mut t = tag.clone();
            syllabus::overlay(subject, &mut t);
            let label = if basis == "knowledgePoint" {
                text(&t, "knowledge_point_cn")
            } else {
                text(tag, "subtopic")
            };
            let entry = coverage.entry(k.clone()).or_insert_with(|| {
                (
                    Bucket {
                        key: k,
                        label: label.into(),
                        topic: text(tag, "subtopic").into(),
                        historical_marks: 0.0,
                        historical_questions: 0,
                        historical_share: 0.0,
                        requested_share: 0.0,
                        target_marks: 0,
                        selected_marks: 0,
                        selected_questions: 0,
                    },
                    HashSet::new(),
                )
            });
            entry.0.historical_marks += number(tag, "weighted_marks_for_tag");
            entry.1.insert(text(q, "id").into());
        }
    }
    for id in &selected_tags {
        let pt = &pack.syllabus["points"][*id];
        let label = pt["cn"]
            .as_str()
            .or_else(|| pt["en"].as_str())
            .unwrap_or(id);
        coverage
            .entry((*id).into())
            .or_insert_with(|| (simple_bucket(id, label), HashSet::new()));
    }
    let grand: f64 = coverage.values().map(|(b, _)| b.historical_marks).sum();
    let mut available: Vec<Bucket> = coverage
        .into_values()
        .map(|(mut b, ids)| {
            b.historical_questions = ids.len();
            b.historical_share = if grand > 0.0 {
                (b.historical_marks / grand * 10000.0).round() / 100.0
            } else {
                0.0
            };
            b
        })
        .collect();
    available.sort_by(|a, b| {
        b.historical_marks
            .total_cmp(&a.historical_marks)
            .then(b.historical_questions.cmp(&a.historical_questions))
            .then_with(|| natural(&a.key, &b.key))
    });
    let sections: Vec<String> = regex::Regex::new(r"[\s,;]+")
        .unwrap()
        .split(input["sections"].as_str().unwrap_or(""))
        .filter(|s| !s.is_empty())
        .map(section)
        .collect();
    let mut ratios = HashMap::new();
    for part in input["ratioText"]
        .as_str()
        .unwrap_or("")
        .split(['\n', ',', ';'])
        .filter(|s| !s.trim().is_empty())
    {
        let (k, v) = part
            .split_once([':', '='])
            .ok_or_else(|| bad("比例格式如 1.1:30, 2.1:70"))?;
        let share: f64 = v
            .trim()
            .trim_end_matches('%')
            .parse()
            .map_err(|_| bad("章节比例必须是正数"))?;
        if !share.is_finite() || share <= 0.0 {
            return Err(bad("章节比例必须是正数"));
        }
        let k = k.trim();
        if !available
            .iter()
            .any(|b| b.key == k || section(&b.topic.split_whitespace().next().unwrap_or("")) == k)
        {
            return Err(bad(format!(
                "当前范围没有比例键 {k} 的题目，请核对考纲编号"
            )));
        }
        ratios.insert(k.to_owned(), share);
    }
    let explicit_weights = !selected_tags.is_empty() || !sections.is_empty() || !ratios.is_empty();
    let mut buckets: Vec<_> = available
        .into_iter()
        .filter(|b| {
            if !selected_tags.is_empty() {
                return selected_tags_set.contains(b.key.as_str());
            }
            sections.is_empty()
                || sections.iter().any(|s| {
                    section(b.topic.split_whitespace().next().unwrap_or("")) == *s
                        || section(b.topic.split_whitespace().next().unwrap_or(""))
                            .starts_with(&format!("{s}."))
                })
        })
        .filter(|b| {
            !sections.is_empty()
                || ratios.is_empty()
                || ratios.contains_key(&b.key)
                || ratios.contains_key(&section(b.topic.split_whitespace().next().unwrap_or("")))
        })
        .map(|mut b| {
            b.requested_share = match weight_mode {
                "equal" => 1.,
                "manual" if !selected_tags.is_empty() => {
                    manual_weights.unwrap()[&b.key].as_f64().unwrap()
                }
                _ => ratios
                    .get(&b.key)
                    .or_else(|| {
                        ratios.get(&section(b.topic.split_whitespace().next().unwrap_or("")))
                    })
                    .copied()
                    .unwrap_or(0.0),
            };
            b
        })
        .collect();
    if !explicit_weights && buckets.is_empty() {
        let mut bucket = simple_bucket("unclassified", "未标考纲");
        bucket.requested_share = 1.;
        buckets.push(bucket);
    }
    if buckets.is_empty() {
        return Err(bad("所选章节没有可用题目，请检查考纲编号和筛选范围"));
    }
    let printed_target = if answer_sections.is_empty() {
        target
    } else {
        answer_sections
            .iter()
            .map(|s| {
                s["questionCount"].as_u64().unwrap() as usize
                    * s["marksPerQuestion"].as_u64().unwrap() as usize
            })
            .sum()
    };
    let ratio_total: f64 = buckets.iter().map(|b| b.requested_share).sum();
    let history_total: f64 = buckets.iter().map(|b| b.historical_marks).sum();
    let mut remainders = Vec::new();
    let mut share_remainders = Vec::new();
    let count = buckets.len();
    for (i, b) in buckets.iter_mut().enumerate() {
        let share = if ratio_total > 0.0 {
            b.requested_share / ratio_total
        } else if history_total > 0.0 {
            b.historical_marks / history_total
        } else {
            1. / count as f64
        };
        let exact = share * printed_target as f64;
        let basis_points = share * 10000.0;
        b.requested_share = basis_points.floor() / 100.0;
        share_remainders.push((i, basis_points.fract(), b.key.clone()));
        b.target_marks = exact.floor() as usize;
        remainders.push((i, exact - exact.floor(), b.key.clone()));
    }
    remainders.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| natural(&a.2, &b.2)));
    let remaining = printed_target - buckets.iter().map(|b| b.target_marks).sum::<usize>();
    for (i, _, _) in remainders.into_iter().take(remaining) {
        buckets[i].target_marks += 1;
    }
    share_remainders.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| natural(&a.2, &b.2)));
    let remaining = 10_000usize.saturating_sub(
        buckets
            .iter()
            .map(|b| (b.requested_share * 100.).round() as usize)
            .sum(),
    );
    for (i, _, _) in share_remainders.into_iter().take(remaining) {
        buckets[i].requested_share = ((buckets[i].requested_share * 100.).round() + 1.) / 100.;
    }
    let other_bucket =
        if !locked.is_empty() || (!explicit_weights && buckets[0].key != "unclassified") {
            buckets.push(simple_bucket("outside", "未标考纲／锁定范围外"));
            Some(buckets.len() - 1)
        } else {
            None
        };
    let match_ids: HashSet<_> = matches.iter().map(|q| text(q, "id").to_owned()).collect();
    let mut eligible_filters = filters.clone();
    eligible_filters.remove("keyword");
    eligible_filters.remove("knowledgePointText");
    let eligible_ids = indexed::ids(app, &eligible_filters)?;
    let all = if !group_whole {
        let mut all = matches.clone();
        all.extend(
            locked
                .iter()
                .filter(|q| !match_ids.contains(text(q, "id")))
                .cloned(),
        );
        all
    } else {
        let groups: std::collections::BTreeSet<_> = matches
            .iter()
            .chain(locked.iter())
            .map(|q| {
                (
                    text(q, "source"),
                    text(q, "question_no").split('(').next().unwrap_or(""),
                )
            })
            .collect();
        indexed::whole_groups(app, subject, &json!(groups))?
    };
    let mut grouped: BTreeMap<String, Vec<&Value>> = BTreeMap::new();
    for q in &all {
        if q["subject"] == subject && q["paper_type"] == base_paper {
            grouped.entry(group_key(q)).or_default().push(q);
        }
    }
    let mut candidates = Vec::new();
    let mut omitted = 0;
    let mut stimulus_cache = HashMap::new();
    let mut locked_indices = HashMap::new();
    for (group_id, group) in grouped.iter_mut() {
        let is_locked = locked_seen.contains(group_id);
        if !is_locked
            && (!group.iter().any(|q| match_ids.contains(text(q, "id")))
                || !group.iter().all(|q| eligible_ids.contains(text(q, "id"))))
        {
            continue;
        }
        if group.iter().any(|q| {
            let has_mapping = ["qp_file_id", "ms_file_id"].iter().all(|key| {
                q[*key]
                    .as_str()
                    .and_then(|v| uuid::Uuid::parse_str(v).ok())
                    .is_some()
            }) && ["qp_pages", "ms_pages"]
                .iter()
                .all(|key| q[*key].as_array().is_some_and(|v| !v.is_empty()));
            !has_mapping
                || (q["legacy_metadata"].is_null()
                    && !matches!(
                        q["status"].as_str(),
                        Some("reviewed" | "agent_verified" | "unclassified")
                    ))
        }) {
            if is_locked {
                return Err(bad("必考题缺少可导出的原卷与评分标准映射"));
            }
            continue;
        }
        group.sort_by(|a, b| {
            number(&a["legacy_metadata"]["question"], "question_order")
                .total_cmp(&number(&b["legacy_metadata"]["question"], "question_order"))
        });
        let members: Vec<_> = group.iter().map(|q| row(q)).collect();
        let marks: usize = members
            .iter()
            .map(|m| number(m, "marksTotal").round() as usize)
            .sum();
        if marks == 0 || marks > 300 {
            if is_locked {
                return Err(bad("必考题的整题分值超出组卷范围"));
            }
            continue;
        }
        let mut row = members[0].clone();
        row["marksTotal"] = json!(marks);
        let mut keys = HashSet::new();
        for q in group.iter() {
            for t in bank::tags(q) {
                keys.insert(if basis == "knowledgePoint" {
                    text(t, "tag_id").to_owned()
                } else {
                    section(text(t, "syllabus_ref"))
                });
            }
        }
        if !buckets.iter().any(|b| keys.contains(&b.key)) {
            if !explicit_weights && buckets[0].key == "unclassified" {
                keys.insert("unclassified".into());
            } else if is_locked || (!explicit_weights && keys.is_empty()) {
                keys.insert(buckets[other_bucket.unwrap()].key.clone());
            } else {
                continue;
            }
        }
        let family = prevent_variants
            .then(|| group.iter().find_map(|q| variant_family(q)))
            .flatten();
        let c = Candidate {
            section: answer_section(&row, rule),
            row,
            members,
            keys,
            marks,
            family,
        };
        if !answer_sections.is_empty()
            && (!complete(&c, rule) || !answer_sections.iter().any(|s| s["id"] == c.section))
        {
            if is_locked {
                return Err(bad("必考题不满足模拟试卷的完整选答题组规则"));
            }
            continue;
        }
        if c.section == "A" && answer_sections.iter().any(|s| s["id"] == "A") {
            let id = text(group[0], "qp_file_id");
            let verified_regions = group[0]["qp_regions"]
                .as_array()
                .is_some_and(|v| !v.is_empty());
            let valid = if verified_regions {
                true
            } else if let Some(&valid) = stimulus_cache.get(id) {
                valid
            } else {
                let valid = pdf_engine::stimulus_available(app, id).await?;
                stimulus_cache.insert(id.to_owned(), valid);
                valid
            };
            if !valid {
                if is_locked {
                    return Err(bad("必考题的原题背景材料无法核对"));
                }
                omitted += 1;
                continue;
            }
        }
        if is_locked {
            locked_indices.insert(group_id.as_str(), candidates.len());
        }
        candidates.push(c);
    }
    let mut chosen = Vec::new();
    let mut remaining_buckets = buckets.clone();
    let mut used_families = HashSet::new();
    let mut locked_set = HashSet::new();
    for id in lock_order {
        let &ci = locked_indices
            .get(id.as_str())
            .ok_or_else(|| bad("有必考题无法组成完整题组"))?;
        let c = &candidates[ci];
        if c.family
            .as_ref()
            .is_some_and(|family| !used_families.insert(family.clone()))
        {
            return Err(bad("必考题属于同一变体组。请移除其中一题或关闭变体防撞。"));
        }
        let bi = remaining_buckets
            .iter()
            .enumerate()
            .filter(|(_, b)| c.keys.contains(&b.key))
            .max_by_key(|(_, b)| b.target_marks)
            .map(|(bi, _)| bi)
            .ok_or_else(|| bad("无法分配必考题"))?;
        remaining_buckets[bi].target_marks =
            remaining_buckets[bi].target_marks.saturating_sub(c.marks);
        locked_set.insert(ci);
        chosen.push((ci, bi));
    }
    let mut fill = |section: Option<&str>, section_target: usize| -> Result<(), ApiError> {
        let locked_marks: usize = chosen
            .iter()
            .filter(|(i, _)| section.is_none_or(|s| s == candidates[*i].section))
            .map(|(i, _)| candidates[*i].marks)
            .sum();
        let deficit = section_target
            .checked_sub(locked_marks)
            .ok_or_else(|| bad("必考题分值超过当前目标或分区限额"))?;
        if deficit == 0 {
            return Ok(());
        }
        let pool: Vec<_> = candidates
            .iter()
            .enumerate()
            .filter(|(i, c)| {
                !locked_set.contains(i)
                    && section.is_none_or(|s| s == c.section)
                    && c.family.as_ref().is_none_or(|f| !used_families.contains(f))
            })
            .map(|(i, c)| (i, c.clone()))
            .collect();
        for (ci, bi) in select(
            &pool.iter().map(|(_, c)| c.clone()).collect::<Vec<_>>(),
            &remaining_buckets,
            deficit,
        ) {
            let (i, c) = &pool[ci];
            if let Some(family) = &c.family {
                used_families.insert(family.clone());
            }
            remaining_buckets[bi].target_marks =
                remaining_buckets[bi].target_marks.saturating_sub(c.marks);
            chosen.push((*i, bi));
        }
        Ok(())
    };
    if answer_sections.is_empty() {
        fill(None, target)?;
    } else {
        for s in &answer_sections {
            fill(
                s["id"].as_str(),
                s["questionCount"].as_u64().unwrap() as usize
                    * s["marksPerQuestion"].as_u64().unwrap() as usize,
            )?;
        }
        chosen.sort_by(|(a, _), (b, _)| candidates[*a].section.cmp(&candidates[*b].section));
    }
    if chosen.is_empty() {
        return Err(bad("没有完整且分值合适的题目，请扩大年份或调整章节"));
    }
    let selected_indices: HashSet<_> = chosen.iter().map(|(ci, _)| *ci).collect();
    let mut questions = Vec::new();
    for &(ci, bi) in &chosen {
        let c = &candidates[ci];
        let b = &mut buckets[bi];
        b.selected_marks += c.marks;
        b.selected_questions += 1;
        let replacements: Vec<_> = candidates
            .iter()
            .enumerate()
            .filter(|(i, r)| {
                !selected_indices.contains(i)
                    && r.marks == c.marks
                    && r.keys.contains(&b.key)
                    && r.family.as_ref().is_none_or(|family| {
                        c.family.as_ref() == Some(family) || !used_families.contains(family)
                    })
                    && (answer_sections.is_empty() || r.section == c.section)
            })
            .take(4)
            .map(|(_, r)| {
                let mut row = r.row.clone();
                row["__groupMembers"] = json!(r.members);
                row
            })
            .collect();
        questions.push(json!({"key":key(&c.row),"bucketKey":b.key,"bucketLabel":b.label,"question":c.row,"members":c.members,"locked":locked_set.contains(&ci),"section":c.section,"replacementCandidates":replacements}));
    }
    let printed: usize = chosen.iter().map(|(ci, _)| candidates[*ci].marks).sum();
    let actual: usize = if answer_sections.is_empty() {
        printed
    } else {
        answer_sections
            .iter()
            .map(|s| {
                let complete = chosen
                    .iter()
                    .filter(|(ci, _)| s["id"] == candidates[*ci].section)
                    .count();
                complete.min(s["answerCount"].as_u64().unwrap() as usize)
                    * s["marksPerQuestion"].as_u64().unwrap() as usize
            })
            .sum()
    };
    let exact = actual == target
        && (answer_sections.is_empty()
            || answer_sections.iter().all(|s| {
                chosen
                    .iter()
                    .filter(|(ci, _)| s["id"] == candidates[*ci].section)
                    .count()
                    == s["questionCount"].as_u64().unwrap() as usize
            }));
    let shortages:Vec<_>=buckets.iter().filter(|b|b.selected_marks<b.target_marks).map(|b|json!({"bucketKey":b.key,"bucketLabel":b.label,"targetMarks":b.target_marks,"selectedMarks":b.selected_marks,"missingMarks":b.target_marks-b.selected_marks,"redistributedTo":[]})).collect();
    let mut warnings = Vec::new();
    if !exact {
        warnings.push(format!(
            "当前可作答 {actual} 分、卷面 {printed} 分，目标 {target} 分；未补入筛选范围外的题目。"
        ));
    }
    if !shortages.is_empty() {
        warnings.push("整题分值可能无法完全贴合各章节比例，请核对分配明细。".into());
    }
    if !answer_sections.is_empty() {
        warnings.push("使用 2023 年及以后的完整题组，按现行 A/B/C 选答规则计算可作答分值。".into());
    }
    if omitted > 0 {
        warnings.push(format!(
            "排除了 {omitted} 组背景材料已删减或文字层无法可靠核查的来源。"
        ));
    }
    let title = input["title"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(120).collect::<String>())
        .unwrap_or_else(|| {
            format!(
                "{} · {} · {}",
                pack.manifest["name"].as_str().unwrap_or(subject),
                rule["label"].as_str().unwrap_or(paper),
                if mode == "paper" {
                    "Mock paper"
                } else {
                    "Practice"
                }
            )
        });
    let mut base_filters = filters.clone();
    for k in [
        "excludeReview",
        "excludeLowConfidence",
        "strictPaperSyllabus",
    ] {
        base_filters.remove(k);
    }
    let base = indexed::Filter::new(&base_filters)?;
    let max = pack.syllabus["chapters"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(k, _)| k.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    let sql = format!("SELECT count(*),count(*) FILTER (WHERE b.confidence='low'),count(*) FILTER (WHERE b.needs_review=1),
        count(*) FILTER (WHERE NOT EXISTS (SELECT 1 FROM question_tags t WHERE t.question_id=b.id AND t.raw IS NOT NULL)
        OR EXISTS (SELECT 1 FROM question_tags t WHERE t.question_id=b.id AND t.raw IS NOT NULL AND coalesce(cast(t.syllabus_ref as integer),0) NOT BETWEEN 1 AND {max}))
        FROM bank_index b WHERE {}",base.sql);
    let (before, low, review, mismatch): (usize, usize, usize, usize) = app
        .db
        .lock()
        .unwrap()
        .query_row(&sql, rusqlite::params_from_iter(&base.args), |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .map_err(internal)?;
    let excluded = json!({"totalBeforeTeacherDefaults":before,"totalAfterTeacherDefaults":matches.len(),"excludedTotal":before.saturating_sub(matches.len()),"lowConfidence":low,"needsReview":review,"paperSyllabusMismatch":mismatch});
    let mut json_filters = json!({"subject":subject});
    for (k, v) in &filters {
        json_filters[k] = if [
            "yearFrom", "yearTo", "year", "limit", "offset", "marksMin", "marksMax",
        ]
        .contains(&k.as_str())
        {
            json!(v.parse::<i64>().map_err(internal)?)
        } else if ["true", "false"].contains(&v.as_str()) {
            json!(v == "true")
        } else {
            json!(v)
        };
    }
    Ok(
        json!({"title":title,"mode":mode,"paperType":paper,"basis":basis,"preventVariants":prevent_variants,"lockedQuestions":locked_set.len(),"lockedMarks":locked_set.iter().map(|i|candidates[*i].marks).sum::<usize>(),"sourcePagePlan":chosen.iter().any(|(i,_)| candidates[*i].members.iter().any(|m| m["legacySource"].is_null() && m["qp_regions"].is_null())),"targetMarks":target,"actualMarks":actual,"printedMarks":printed,"actualQuestions":questions.len(),"exactTarget":exact,"answerSections":answer_sections,"filters":json_filters,"buckets":buckets,"questions":questions,"warnings":warnings,"shortageAdjustments":shortages,"excludedSummary":excluded,"selectionEngine":"rust"}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editing_preserves_answer_marks_but_requires_the_full_choice_structure() {
        let question = |n: i64| {
            let a = json!({"paperId":"p","paperType":"Paper 2","year":2025,"questionRef":format!("{n}(a)"),"marksTotal":8});
            let b = json!({"questionRef":format!("{n}(b)"),"marksTotal":12});
            let mut row = a.clone();
            row["marksTotal"] = json!(20);
            json!({"question":row,"members":[a,b],"bucketKey":"x"})
        };
        let mut plan = json!({"filters":{"subject":"9708"},"paperType":"paper2essay","targetMarks":40,"answerSections":[{"id":"B","questionCount":2,"answerCount":1,"marksPerQuestion":20},{"id":"C","questionCount":2,"answerCount":1,"marksPerQuestion":20}],"questions":[question(2),question(3),question(4),question(5)],"buckets":[],"warnings":["原始材料核对说明"]});
        revise(&mut plan);
        assert_eq!(plan["actualMarks"], 40.0);
        assert_eq!(plan["printedMarks"], 80.0);
        assert_eq!(plan["exactTarget"], true);
        plan["questions"].as_array_mut().unwrap().remove(0);
        revise(&mut plan);
        assert_eq!(plan["actualMarks"], 40.0);
        assert_eq!(plan["printedMarks"], 60.0);
        assert_eq!(plan["exactTarget"], false);
        assert_eq!(plan["warnings"][0], "原始材料核对说明");
    }

    #[tokio::test]
    async fn locks_basket_rows_and_fills_fifty_marks_without_family_collisions() {
        let dir = tempfile::tempdir().unwrap();
        let db = Connection::open_in_memory().unwrap();
        init_db(&db).unwrap();
        let app = App {
            db: Arc::new(Mutex::new(db)),
            data: dir.path().into(),
            root: dir.path().into(),
        };
        let pack = packs::get("9702").unwrap();
        let points: Vec<_> = pack.syllabus["points"]
            .as_object()
            .unwrap()
            .iter()
            .take(3)
            .collect();
        let file = uuid::Uuid::new_v4().to_string();
        let mut ids = vec![];
        for (i, (tag, pos, marks, family, year)) in [
            (0, 1, 10, "a", 2019), // explicit locks may be outside the automatic year range
            (1, 2, 10, "b", 2025),
            (1, 3, 10, "b", 2025), // alternate variant of the second locked question
            (2, 4, 20, "c", 2026),
            (0, 5, 10, "d", 2026),
            (1, 6, 10, "e", 2025),
        ]
        .into_iter()
        .enumerate()
        {
            let id = format!("question-{i}");
            let (tag_id, info) = points[tag];
            let q = json!({
                "id":id,"subject":"9702","paper_type":"paper2","question_no":pos.to_string(),
                "source":format!("paper-{i}"),"year":year,"marks":marks,"kind":"real","status":"reviewed",
                "qp_file_id":file,"ms_file_id":file,"qp_pages":[1],"ms_pages":[1],
                "variant_dedup_key":family,
                "legacy_metadata":{"paper":{"source_type":"past_paper"},
                  "question":{"confidence":"high","needs_review":0,"qp_pdf_page":1,"ms_pdf_page":1},
                  "tags":[{"tag_id":tag_id,"tag_role":"primary","syllabus_ref":info["syllabusRef"],"weighted_marks_for_tag":marks}]}
            });
            app.db
                .lock()
                .unwrap()
                .execute(
                    "INSERT INTO questions(id,subject,data) VALUES(?1,'9702',?2)",
                    params![&id, q.to_string()],
                )
                .unwrap();
            ids.push(id);
        }
        let picked = points
            .iter()
            .map(|(id, _)| id.to_string())
            .collect::<Vec<_>>();
        let mut input = json!({"subject":"9702","paperType":"paper2","targetMarks":50,"yearFrom":2023,
          "yearTo":2026,"syllabusTagIds":picked,"weightMode":"manual","syllabusWeights":{picked[0].clone():40,picked[1].clone():20,picked[2].clone():40},
          "lockedQuestionIds":[ids[0],ids[1]]});
        let result = generate(&app, &input).await.unwrap();
        assert_eq!(result["actualMarks"], 50);
        assert_eq!(result["exactTarget"], true);
        assert_eq!(result["lockedMarks"], 20);
        assert_eq!(result["questions"][0]["question"]["id"], ids[0]);
        assert_eq!(result["questions"][1]["question"]["id"], ids[1]);
        let ids_out = result["questions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|q| q["question"]["id"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert!(!ids_out.contains(&ids[2].as_str()));
        assert_eq!(
            result["buckets"]
                .as_array()
                .unwrap()
                .iter()
                .map(|b| number(b, "requestedShare"))
                .sum::<f64>(),
            100.
        );
        input["lockedQuestionIds"] = json!([ids[1], ids[2]]);
        assert!(generate(&app, &input).await.unwrap_err().1 .0["error"]
            .as_str()
            .unwrap()
            .contains("同一变体组"));
        input["preventVariants"] = json!(false);
        assert_eq!(generate(&app, &input).await.unwrap()["lockedQuestions"], 2);
    }

    #[test]
    fn family_solver_can_pick_a_later_alternative_with_different_marks() {
        let b = Bucket {
            key: "x".into(),
            label: "x".into(),
            topic: "x".into(),
            historical_marks: 1.,
            historical_questions: 3,
            historical_share: 100.,
            requested_share: 100.,
            target_marks: 10,
            selected_marks: 0,
            selected_questions: 0,
        };
        let c = |id: &str, family: &str, marks: usize| Candidate {
            row: json!({"paperId":id,"questionRef":"1"}),
            members: vec![],
            keys: HashSet::from(["x".into()]),
            marks,
            section: String::new(),
            family: Some(family.into()),
        };
        let candidates = vec![
            c("a", "family-1", 4),
            c("b", "family-1", 6),
            c("c", "family-2", 4),
        ];
        let result = select(&candidates, &[b.clone()], 10);
        assert_eq!(
            result.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
            vec![1, 2]
        );
        let result = select(&candidates[..2], &[b], 10);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0, 1);
    }

    #[test]
    fn subset_sum_never_reuses_a_question() {
        let bucket = Bucket {
            key: "1.1".into(),
            label: "a".into(),
            topic: "a".into(),
            historical_marks: 10.0,
            historical_questions: 3,
            historical_share: 100.0,
            requested_share: 100.0,
            target_marks: 10,
            selected_marks: 0,
            selected_questions: 0,
        };
        let c = |m: usize| Candidate {
            row: json!({"paperId":m.to_string(),"questionRef":"1","year":2025}),
            members: vec![],
            keys: HashSet::from(["1.1".into()]),
            marks: m,
            section: "".into(),
            family: None,
        };
        let cs = vec![c(6), c(4), c(3)];
        let result = select(&cs, &[bucket], 10);
        assert_eq!(result.iter().map(|(i, _)| cs[*i].marks).sum::<usize>(), 10);
        assert_eq!(
            result.iter().map(|(i, _)| i).collect::<HashSet<_>>().len(),
            result.len()
        );
    }
}
