//! Authoritative question/source hydration and caption formatting.
use super::*;
use bank::{number as num, text as s};
use std::collections::{HashMap, HashSet};
/// Rehydrate every source reference from authoritative local records, not plan paths.
pub(super) fn hydrate(app: &App, plan: &Value) -> Result<Value, ApiError> {
    let subject = s(&plan["filters"], "subject");
    if packs::get(subject).is_none() {
        return Err(bad("组卷学科无效"));
    }
    let mut plan = plan.clone();
    let groups: std::collections::BTreeSet<_> = plan["questions"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|q| q["members"].as_array().into_iter().flatten())
        .map(|m| {
            (
                s(m, "paperId"),
                s(m, "questionRef").split('(').next().unwrap_or(""),
            )
        })
        .collect();
    let all = indexed::whole_groups(app, subject, &json!(groups))?
        .into_iter()
        .filter(|q| q["subject"] == subject)
        .map(|q| (format!("{}::{}", s(&q, "source"), s(&q, "question_no")), q))
        .collect::<HashMap<_, _>>();
    let complete = plan["mode"] == "paper" && plan["sourcePagePlan"] != true;
    let paper = s(&plan, "paperType").to_owned();
    let items = plan["questions"]
        .as_array_mut()
        .filter(|a| !a.is_empty() && a.len() <= 200)
        .ok_or_else(|| bad("组卷需要 1–200 道题"))?;
    let mut seen = HashSet::new();
    for item in items {
        let selected = item["members"]
            .as_array()
            .filter(|a| !a.is_empty())
            .ok_or_else(|| bad("组卷缺少原题成员"))?;
        let first = &selected[0];
        let source = s(first, "paperId");
        let top = s(first, "questionRef").split('(').next().unwrap();
        if selected.iter().any(|m| {
            s(m, "paperId") != source || s(m, "questionRef").split('(').next() != Some(top)
        }) {
            return Err(bad("题组成员不属于同一道原题"));
        }
        let mut keys = if complete {
            all.iter()
                .filter(|(_, q)| {
                    s(q, "source") == source && s(q, "question_no").split('(').next() == Some(top)
                })
                .map(|(k, _)| k.clone())
                .collect::<Vec<_>>()
        } else {
            selected
                .iter()
                .map(|m| format!("{}::{}", s(m, "paperId"), s(m, "questionRef")))
                .collect()
        };
        keys.sort_by(|a, b| bank::natural(a, b));
        let mut members = vec![];
        for k in keys {
            if !seen.insert(k.clone()) {
                return Err(bad("重复选题"));
            }
            let q = all.get(&k).ok_or_else(|| bad("所选原题已不存在"))?;
            let pack = packs::get(subject);
            let base = pack
                .as_ref()
                .and_then(|p| p.rules[&paper]["basePaper"].as_str())
                .unwrap_or(&paper);
            if q["paper_type"] != base {
                return Err(bad("所选题目不属于当前卷别"));
            }
            let mut row = composer::row(q);
            for key in [
                "qp_pages",
                "ms_pages",
                "qp_regions",
                "ms_regions",
                "layout_hints",
                "subparts",
            ] {
                row[key] = q[key].clone();
            }
            row["syllabus_tags"] = json!(bank::tags(q).collect::<Vec<_>>());
            row["qpPdfPage"] = q["qp_pages"][0]
                .as_u64()
                .map_or_else(|| row["qpPdfPage"].clone(), |n| json!(n));
            row["msPdfPage"] = q["ms_pages"][0]
                .as_u64()
                .map_or_else(|| row["msPdfPage"].clone(), |n| json!(n));
            for (key, filekey) in [("qpFile", "qp_file_id"), ("msFile", "ms_file_id")] {
                let id = q[filekey].as_str().ok_or_else(|| bad("题目缺少原卷映射"))?;
                uuid::Uuid::parse_str(id).map_err(|_| bad("原卷标识无效"))?;
                let path = app.data.join("files").join(format!("{id}.pdf"));
                if !path.is_file() {
                    return Err(bad("原卷文件缺失"));
                }
                row[key] = json!(path);
            }
            members.push(row)
        }
        if members.is_empty() {
            return Err(bad("未找到完整原题"));
        }
        let marks = members.iter().map(|q| num(q, "marksTotal")).sum::<f64>();
        let mut q = members[0].clone();
        q["marksTotal"] = json!(marks);
        item["members"] = json!(members);
        item["question"] = q;
    }
    composer::revise(&mut plan);
    if complete && plan["exactTarget"] != true {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "题目分值或选答分区不完整，请调整选题",
        ));
    }
    Ok(plan)
}

pub(super) fn source_label(member: &Value) -> String {
    let source = s(member, "paperId");
    let parts: Vec<_> = source.split('_').collect();
    let q = s(member, "questionRef");
    if parts.len() >= 3 && parts[1].len() == 3 && parts[1].is_ascii() {
        let season = match &parts[1][..1] {
            "m" => "F/M",
            "s" => "M/J",
            "w" => "O/N",
            _ => "?",
        };
        format!(
            "{}/{}/{}/{} Q{q}",
            parts[0],
            parts.last().unwrap(),
            season,
            &parts[1][1..]
        )
    } else {
        format!("{source} Q{q}")
    }
}

pub(super) fn marks_label(m: f64) -> String {
    if m.fract().abs() < 1e-6 {
        format!("{m:.0}")
    } else {
        format!("{m:.1}")
    }
}
