//! Source region discovery for reviewed packs and legacy question records.
use super::*;
use bank::{number as num, text as s};
use pdf_document::{step, Document, Page, Rect};
use std::collections::HashSet;
pub(super) type Slice = (usize, Rect);
pub(super) struct QuestionSource {
    pub exact: bool,
    pub whole: bool,
    pub slices: Vec<Slice>,
}

fn anchors(p: &Page, kind: &str) -> Vec<(u32, Rect, String)> {
    p.anchor_cache[usize::from(kind == "ms")]
        .get_or_init(|| {
            static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
            let re =
                RE.get_or_init(|| regex::Regex::new(r"^(\d+)((?:\([a-z0-9]+\))*)\.?$").unwrap());
            let (top, bottom) = bounds(p);
            let mut a = p
                .lines
                .iter()
                .filter_map(|l| {
                    let c = re.captures(l.text.trim())?;
                    let n = c[1].parse().ok()?;
                    let suffix = c[2].to_owned();
                    (l.rect.0 >= 30.
                        && l.rect.0 <= if kind == "ms" { 110. } else { 85. }
                        && l.rect.1 > top
                        && l.rect.1 < bottom
                        && (kind != "qp" || suffix.is_empty()))
                    .then_some((n, l.rect, suffix))
                })
                .collect::<Vec<_>>();
            a.sort_by(|a, b| a.1 .1.total_cmp(&b.1 .1).then(a.1 .0.total_cmp(&b.1 .0)));
            a
        })
        .clone()
}
pub(super) fn bounds(p: &Page) -> (f64, f64) {
    let mut bottom = p.height - 55.;
    for l in &p.lines {
        if [
            "©",
            "Permission to reproduce",
            "BLANK PAGE",
            "Copyright Acknowledgements",
        ]
        .iter()
        .any(|s| l.text.starts_with(s))
            && l.rect.1 > 100.
        {
            bottom = bottom.min(l.rect.1 - 8.);
        }
    }
    (50., bottom)
}
fn regions(
    doc: &Document,
    m: &Value,
    kind: &str,
    mcq: bool,
) -> Result<Vec<(usize, Rect)>, ApiError> {
    let reference = s(m, "questionRef");
    let n = reference
        .split('(')
        .next()
        .unwrap_or("")
        .parse::<u32>()
        .map_err(|_| bad("原题号不是有效数字"))?;
    let hint = m[if kind == "qp" {
        "qpPdfPage"
    } else {
        "msPdfPage"
    }]
    .as_u64()
    .filter(|n| *n > 0)
    .ok_or_else(|| bad("缺少可靠原页码"))? as usize
        - 1;
    if hint >= doc.pages.len() {
        return Err(bad(format!(
            "{} {reference}: {kind} 原页码越界",
            s(m, "paperId")
        )));
    }
    let hits = doc
        .pages
        .iter()
        .enumerate()
        .skip(1)
        .flat_map(|(p, page)| {
            anchors(page, kind)
                .into_iter()
                .filter(move |a| a.0 == n)
                .map(move |(_, r, suffix)| (p, r, suffix))
        })
        .collect::<Vec<_>>();
    let mut chosen = if kind == "ms" {
        let exact = hits
            .iter()
            .filter(|(_, _, sf)| format!("{n}{sf}") == reference)
            .cloned()
            .collect::<Vec<_>>();
        let structured = hits
            .iter()
            .filter(|(_, _, sf)| !sf.is_empty())
            .cloned()
            .collect::<Vec<_>>();
        if !exact.is_empty() {
            exact
        } else if !structured.is_empty() {
            structured
        } else {
            hits.into_iter().filter(|(p, _, _)| *p >= hint).collect()
        }
    } else {
        hits
    };
    if kind == "qp" {
        chosen.sort_by_key(|(p, _, _)| (*p != hint, p.abs_diff(hint), *p));
    }
    let (start, first, _) = chosen.first().cloned().ok_or_else(|| {
        bad(format!(
            "{} Q{n}: 无法可靠定位 {kind} 题目边界",
            s(m, "paperId")
        ))
    })?;
    let mut out = vec![];
    for pi in start..doc.pages.len() {
        let page = &doc.pages[pi];
        let (mut top, mut bottom) = bounds(page);
        if pi == start {
            top = first.1 - 4.;
        }
        let following = anchors(page, kind)
            .into_iter()
            .filter(|(nn, r, _)| *nn != n && r.1 > top)
            .map(|(_, r, _)| r.1 - 5.)
            .reduce(f64::min);
        if let Some(y) = following {
            bottom = bottom.min(y)
        }
        for l in &page.lines {
            if l.rect.1 > top + 12.
                && ((["OR", "EITHER"].contains(&l.text.as_str()) && l.rect.0 < 85.)
                    || (l.text.starts_with("Section ") && l.rect.0 < 350.))
            {
                bottom = bottom.min(l.rect.1 - 5.);
            }
        }
        if bottom > top + 10. {
            let lines = page
                .lines
                .iter()
                .filter(|l| l.rect.1 >= top && l.rect.3 <= bottom)
                .collect::<Vec<_>>();
            if !lines.is_empty() {
                if {
                    let t = lines
                        .iter()
                        .map(|l| l.text.to_lowercase())
                        .collect::<Vec<_>>()
                        .join(" ");
                    t.contains("content removed") || t.contains("uhpryhg")
                } {
                    return Err(bad("原卷共用材料已被删除，不能生成完整试题"));
                }
                if mcq {
                    bottom =
                        bottom.min(lines.iter().map(|l| l.rect.3).reduce(f64::max).unwrap() + 8.);
                }
                let left = if first.0 > 65. { 65. } else { 28. };
                let right = (page.width - 60.)
                    .max(lines.iter().map(|l| l.rect.2).reduce(f64::max).unwrap() + 2.)
                    .min(page.width - 20.);
                out.push((pi, Rect(left, top, right, bottom)));
            }
        }
        if following.is_some() || (bottom < bounds(page).1 - 20. && pi != start) {
            break;
        }
        if let Some(next) = doc.pages.get(pi + 1) {
            if anchors(next, kind).first().is_some_and(|a| a.0 != n) {
                break;
            }
        }
    }
    if out.is_empty() {
        return Err(bad("原题区域为空"));
    }
    Ok(out)
}
pub(super) fn selected_regions(
    doc: &Document,
    members: &[Value],
    kind: &str,
    complete: bool,
    mcq: bool,
) -> Result<Vec<(usize, Rect)>, ApiError> {
    let slices = regions(doc, &members[0], kind, mcq)?;
    let refs = members
        .iter()
        .map(|m| s(m, "questionRef").to_owned())
        .collect::<HashSet<_>>();
    let n = s(&members[0], "questionRef")
        .split('(')
        .next()
        .unwrap()
        .to_owned();
    if complete || refs.contains(&n) {
        return Ok(slices);
    }
    let ms = regex::Regex::new(&format!(r"^{}((?:\([a-z0-9]+\))+)$", regex::escape(&n))).unwrap();
    let qp = regex::Regex::new(&format!(
        r"^(?:{}\s+)?\(([a-z]+)\)(?:\s*\(([ivx]+)\))?(?:\s|$)",
        regex::escape(&n)
    ))
    .unwrap();
    let mut current = n.clone();
    let mut alpha = String::new();
    let mut found = HashSet::new();
    let mut result: Vec<(usize, Rect)> = vec![];
    for (pi, rect) in slices {
        let page = &doc.pages[pi];
        let mut labels = vec![];
        for l in &page.lines {
            if !rect.contains(l.rect) || l.rect.0 >= 130. {
                continue;
            }
            let reference = if kind == "ms" {
                ms.captures(l.text.trim())
                    .map(|c| format!("{}{}", n, &c[1]))
            } else {
                qp.captures(l.text.trim()).map(|c| {
                    let token = &c[1];
                    if let Some(roman) = c.get(2) {
                        alpha = format!("({token})");
                        return format!("{n}{alpha}({})", roman.as_str());
                    }
                    if token.len() == 1 && !["i", "v", "x"].contains(&token) {
                        alpha = format!("({token})");
                        format!("{n}{alpha}")
                    } else {
                        format!("{n}{alpha}({token})")
                    }
                })
            };
            if let Some(r) = reference {
                labels.push((l.rect.1 - 2., r));
            }
        }
        labels.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        labels.dedup();
        let mut start = rect.1;
        let mut cuts = labels
            .into_iter()
            .map(|(y, r)| (y, Some(r)))
            .collect::<Vec<_>>();
        cuts.push((rect.3, None));
        for (y, reference) in cuts {
            if y > start
                && refs
                    .iter()
                    .any(|r| r.starts_with(&current) || current.starts_with(r))
            {
                let segment = Rect(rect.0, start, rect.2, y);
                let body = page
                    .lines
                    .iter()
                    .filter(|l| segment.contains(l.rect))
                    .filter(|l| {
                        kind != "ms" || !["Question", "Answer", "Marks"].contains(&l.text.as_str())
                    })
                    .map(|l| l.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                if !body.trim().is_empty() {
                    if let Some((old_pi, r)) = result
                        .last_mut()
                        .filter(|(p, r)| *p == pi && (r.3 - segment.1).abs() < 0.1)
                    {
                        let _ = old_pi;
                        r.3 = segment.3;
                    } else {
                        result.push((pi, segment));
                    }
                }
            }
            if let Some(r) = reference {
                current = r.clone();
                found.insert(r);
                start = rect.1.max(y);
            }
        }
    }
    if !refs.is_subset(&found) {
        return Err(bad(format!(
            "{}: 无法可靠定位所选 {kind} 小问 {:?}",
            s(&members[0], "paperId"),
            refs.difference(&found).collect::<Vec<_>>()
        )));
    }
    Ok(result)
}
pub(super) async fn prepare(
    app: &App,
    doc: &mut Document,
    members: &[Value],
    kind: &str,
) -> Result<(), ApiError> {
    let reference = s(&members[0], "questionRef");
    let number = reference
        .split('(')
        .next()
        .unwrap()
        .parse::<u32>()
        .map_err(|_| bad("原题号无效"))?;
    let field = if kind == "qp" {
        "qpPdfPage"
    } else {
        "msPdfPage"
    };
    let hint = members
        .iter()
        .filter_map(|m| m[field].as_u64())
        .min()
        .filter(|n| *n > 0)
        .ok_or_else(|| bad("缺少原页码"))? as usize
        - 1;
    if hint >= doc.pages.len() {
        return Err(bad("原页码越界"));
    }
    let mut located = None;
    for distance in 0..doc.pages.len() {
        let candidates = if distance == 0 {
            vec![hint]
        } else {
            [
                hint.checked_add(distance).filter(|p| *p < doc.pages.len()),
                hint.checked_sub(distance).filter(|p| *p >= 1),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
        };
        for page in candidates {
            doc.prepare_page(app, page, kind, None).await?;
            if anchors(&doc.pages[page], kind)
                .iter()
                .any(|a| a.0 == number)
            {
                located = Some(page);
                break;
            }
        }
        if located.is_some() {
            break;
        }
    }
    let start = located.ok_or_else(|| {
        bad(format!(
            "{} Q{}: 无法可靠定位 {} 题号",
            s(&members[0], "paperId"),
            number,
            kind
        ))
    })?;
    let here = anchors(&doc.pages[start], kind);
    if let Some((_, first, _)) = here.iter().find(|a| a.0 == number) {
        if here.iter().any(|a| a.0 != number && a.1 .1 > first.1) {
            return Ok(());
        }
    }
    // Retain the whole continuation until the next real question, not just the hinted part.
    for page in start + 1..doc.pages.len() {
        doc.prepare_page(app, page, kind, None).await?;
        if anchors(&doc.pages[page], kind)
            .iter()
            .any(|a| a.0 != number)
        {
            break;
        }
    }
    Ok(())
}

fn exact_regions(
    doc: &Document,
    members: &[Value],
    kind: &str,
) -> Result<Vec<(usize, Rect)>, ApiError> {
    let key = if kind == "qp" {
        "qp_regions"
    } else {
        "ms_regions"
    };
    let mut result: Vec<(usize, Rect)> = Vec::new();
    for member in members {
        for region in member[key].as_array().into_iter().flatten() {
            let page = region["page"]
                .as_u64()
                .and_then(|v| v.checked_sub(1))
                .and_then(|v| usize::try_from(v).ok())
                .filter(|p| *p < doc.pages.len())
                .ok_or_else(|| bad("原卷裁切页码无效"))?;
            let bounds = &doc.pages[page];
            let raw = Rect::from(&region["bbox"])?;
            let rotation = bounds.rotation.rem_euclid(360);
            let (w, h) = if rotation % 180 != 0 {
                (bounds.height, bounds.width)
            } else {
                (bounds.width, bounds.height)
            };
            if !Rect(0., 0., w, h).contains(raw)
                || (num(region, "page_width") - w).abs() > 0.2
                || (num(region, "page_height") - h).abs() > 0.2
            {
                return Err(bad("裁切尺寸与原卷不符，请重新导入原件"));
            }
            // Persisted boxes are in the unrotated coordinate system; stamp in
            // the viewer's coordinates so sideways source sheets read normally.
            let Rect(x0, y0, x1, y1) = raw;
            let rect = match rotation {
                0 => raw,
                90 => Rect(h - y1, x0, h - y0, x1),
                180 => Rect(w - x1, h - y1, w - x0, h - y0),
                270 => Rect(y0, w - x1, y1, w - x0),
                _ => return Err(bad("原卷旋转角度无效")),
            };
            if let Some((_, existing)) = result.iter_mut().find(|(p, found)| {
                *p == page
                    && found.1 < rect.3
                    && found.3 > rect.1
                    && found.0 < rect.2
                    && found.2 > rect.0
            }) {
                *existing = Rect(
                    existing.0.min(rect.0),
                    existing.1.min(rect.1),
                    existing.2.max(rect.2),
                    existing.3.max(rect.3),
                );
            } else {
                result.push((page, rect));
            }
        }
        if kind == "qp" {
            for shared in member["layout_hints"]["shared_stimulus_pages"]
                .as_array()
                .into_iter()
                .flatten()
            {
                let pi = shared
                    .as_u64()
                    .and_then(|v| v.checked_sub(1))
                    .and_then(|v| usize::try_from(v).ok())
                    .filter(|p| *p < doc.pages.len())
                    .ok_or_else(|| bad("共用材料页码无效"))?;
                if !result.iter().any(|(p, _)| *p == pi) {
                    let page = &doc.pages[pi];
                    if !anchors(page, "qp").is_empty() {
                        return Err(bad(format!(
                            "共用材料原卷第 {} 页包含其他题目，请在题包中明确裁切区",
                            pi + 1
                        )));
                    }
                    result.push((pi, Rect(24., 36., page.width - 24., bounds(page).1)));
                }
            }
        }
    }
    result.sort_by(|a, b| a.0.cmp(&b.0).then(a.1 .1.total_cmp(&b.1 .1)));
    Ok(result)
}

fn full_regions(
    doc: &Document,
    members: &[Value],
    kind: &str,
) -> Result<Vec<(usize, Rect)>, ApiError> {
    let key = if kind == "qp" { "qp_pages" } else { "ms_pages" };
    let pages = members
        .iter()
        .flat_map(|m| m[key].as_array().into_iter().flatten())
        .map(|v| {
            v.as_u64()
                .and_then(|n| n.checked_sub(1))
                .and_then(|n| usize::try_from(n).ok())
                .filter(|n| *n < doc.pages.len())
                .ok_or_else(|| bad("原卷页码无效"))
        })
        .collect::<Result<std::collections::BTreeSet<_>, _>>()?;
    if pages.is_empty() {
        return Err(bad("原卷映射缺少页码"));
    }
    Ok(pages
        .into_iter()
        .map(|i| (i, doc.pages[i].bounds()))
        .collect())
}

pub(super) async fn labels_for_slice(
    app: &App,
    doc: &Document,
    pi: usize,
    r: Rect,
    kind: &str,
    original: u32,
) -> Result<Vec<(Rect, String)>, ApiError> {
    let p = &doc.pages[pi];
    let mut labels = anchors(p, kind)
        .into_iter()
        .filter(|(n, box_, _)| *n == original && r.contains(*box_))
        .map(|(_, r, suffix)| (r, suffix))
        .collect::<Vec<_>>();
    let prefix =
        regex::Regex::new(&format!(r"^{}((?:\([a-z0-9]+\))*)(?:\.?\s+)", original)).unwrap();
    let joined = p
        .lines
        .iter()
        .filter_map(|line| {
            let c = prefix.captures(&line.text)?;
            (r.contains(line.rect) && line.rect.0 < if kind == "qp" { 85. } else { 125. }).then(
                || {
                    (
                        line.rect,
                        if kind == "qp" {
                            String::new()
                        } else {
                            c[1].to_owned()
                        },
                    )
                },
            )
        })
        .filter(|(line, suffix)| {
            !labels
                .iter()
                .any(|(r, sf)| sf == suffix && (r.1 - line.1).abs() < 3.)
        })
        .collect::<Vec<_>>();
    if joined.is_empty() {
        return Ok(labels);
    }
    let mut queries = joined.iter().map(|(_, sf)| sf.clone()).collect::<Vec<_>>();
    queries.sort();
    queries.dedup();
    let mut steps = vec![step("doc_open", json!({"path":doc.path}))];
    let offset = steps.len();
    for suffix in &queries {
        steps.push(step(
            "text_find",
            json!({"doc":1,"query":format!("{original}{suffix}"),"start_page":pi+1,"limit":1000}),
        ));
    }
    let report = pdf_engine::report(app, json!(steps)).await?;
    for (i, suffix) in queries.iter().enumerate() {
        let wanted = format!("{original}{suffix}");
        let data = &report["steps"][offset + i]["result"][0];
        for hit in data["matches"].as_array().into_iter().flatten() {
            if hit["page"] != pi + 1 || hit["text"] != wanted {
                continue;
            }
            for value in hit["rects"].as_array().into_iter().flatten() {
                let a = Rect::from(value)?;
                if r.contains(a)
                    && joined.iter().any(|(line, sf)| {
                        sf == suffix && (a.0 - line.0).abs() < 3. && (a.1 - line.1).abs() < 4.
                    })
                {
                    labels.push((a, suffix.clone()));
                }
            }
        }
    }
    labels.sort_by(|a, b| a.0 .1.total_cmp(&b.0 .1).then(a.0 .0.total_cmp(&b.0 .0)));
    labels.dedup_by(|a, b| (a.0 .1 - b.0 .1).abs() < 1. && (a.0 .0 - b.0 .0).abs() < 1.);
    Ok(labels)
}

pub(super) async fn clip_source(
    app: &App,
    path: &std::path::Path,
    bounds: Rect,
    rotation: i64,
    page: usize,
    rect: Rect,
    old_labels: &[(Rect, String)],
    out: &std::path::Path,
) -> Result<(), ApiError> {
    let mut steps = vec![step("doc_open", json!({"path":path}))];
    let whole = bounds;
    for r in [
        Rect(0., 0., bounds.2, rect.1),
        Rect(0., rect.3, bounds.2, bounds.3),
        Rect(0., rect.1, rect.0, rect.3),
        Rect(rect.2, rect.1, bounds.2, rect.3),
    ] {
        if r.width() > 0. && r.height() > 0. && whole.contains(r) {
            steps.push(step(
                "redact_mark",
                json!({"doc":1,"page":page+1,"rect":r.value(),"fill":"white"}),
            ));
        }
    }
    for (label, _) in old_labels {
        steps.push(step(
            "redact_mark",
            json!({"doc":1,"page":page+1,"rect":label.value(),"fill":"white"}),
        ));
    }
    steps.extend([
        step("redact_apply", json!({"doc":1,"pages":[page+1]})),
        step(
            "page_set_box",
            json!({"doc":1,"pages":[page+1],"box":"crop","rect":rect.value()}),
        ),
        step("page_extract", json!({"doc":1,"pages":[page+1],"out":out})),
    ]);
    pdf_engine::report(app, json!(steps)).await?;
    pdf_document::strip_interactive(out)?;
    pdf_document::tighten_slice_media(out, rotation)?;
    Ok(())
}

/// Read-only picture positioning reuses the tested source geometry, never the
/// legacy full-page text fragment. Ambiguous labels return to the complete page.
pub async fn preview_focus(
    app: &App,
    q: &Value,
    path: &std::path::Path,
) -> Result<Value, ApiError> {
    if q["legacy_metadata"].is_null() {
        return Err(bad("此题需从原页核对"));
    }
    let member = composer::row(q);
    let number = s(&member, "questionRef")
        .split('(')
        .next()
        .unwrap_or("")
        .parse::<u32>()
        .map_err(|_| bad("题号无效"))?;
    let mut doc = Document::load(app, path, false).await?;
    prepare(app, &mut doc, &[member.clone()], "qp").await?;
    let slices = regions(&doc, &member, "qp", q["paper_type"] == "paper1")?;
    let (page, rect) = slices[0];
    let p = &doc.pages[page];
    if anchors(p, "qp").iter().filter(|a| a.0 == number).count() != 1 {
        return Err(bad("原页题号存在歧义"));
    }
    Ok(
        json!({"located":true,"page":page+1,"questionNo":q["question_no"],"y":rect.1,"endY":rect.3,"pageWidth":p.width,"pageHeight":p.height,"renderDpi":192,"method":"source_geometry_position","needsReview":true,"continuationPages":slices.iter().map(|(p,_)|p+1).collect::<Vec<_>>()}),
    )
}

pub(super) fn declared_regions(
    doc: &Document,
    members: &[Value],
    key: &str,
    use_whole: bool,
) -> Result<Option<QuestionSource>, ApiError> {
    let exact = members.iter().all(|m| {
        m[format!("{key}_regions")]
            .as_array()
            .is_some_and(|r| !r.is_empty())
    });
    if exact {
        return Ok(Some(QuestionSource {
            exact,
            whole: false,
            slices: exact_regions(doc, members, key)?,
        }));
    }
    if use_whole {
        return Ok(Some(QuestionSource {
            exact,
            whole: true,
            slices: full_regions(doc, members, key)?,
        }));
    }
    Ok(None)
}

pub(super) async fn legacy_regions(
    app: &App,
    doc: &mut Document,
    members: &[Value],
    key: &str,
    complete: bool,
    mcq: bool,
) -> Result<QuestionSource, ApiError> {
    prepare(app, doc, members, key).await?;
    Ok(QuestionSource {
        exact: false,
        whole: false,
        slices: selected_regions(doc, members, key, complete, mcq)?,
    })
}
