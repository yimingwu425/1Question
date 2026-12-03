//! Printable compact syllabus distribution and source index.
use super::plan::{marks_label, source_label};
use super::*;
use bank::{number as num, text as s};
use pdf_document::{gray_text, rule, text, wrap, write_text_pdf};
pub(super) fn summary(
    app: &App,
    plan: &Value,
    path: &std::path::Path,
) -> Result<Vec<u8>, ApiError> {
    use std::collections::{BTreeMap, BTreeSet};
    let questions = plan["questions"].as_array().unwrap();
    let total = num(plan, "printedMarks").max(0.);
    let mut distribution = BTreeMap::<String, f64>::new();
    let mut row_data = Vec::new();
    for (i, item) in questions.iter().enumerate() {
        let mut mapped = BTreeSet::new();
        let members = item["members"].as_array().unwrap();
        for member in members {
            let mut weights = BTreeMap::<String, f64>::new();
            for tag in member["syllabus_tags"].as_array().into_iter().flatten() {
                let reference = s(tag, "syllabus_ref");
                if !reference.is_empty() {
                    mapped.insert(reference);
                    *weights.entry(reference.into()).or_default() +=
                        num(tag, "weighted_marks_for_tag").max(0.);
                }
            }
            let marks = num(member, "marksTotal");
            let weight_total = weights.values().sum::<f64>();
            if weight_total > 0. {
                for (k, v) in weights {
                    *distribution.entry(k).or_default() += v * marks / weight_total;
                }
            } else {
                *distribution.entry("Unclassified".into()).or_default() += marks;
            }
        }
        let marks = num(&item["question"], "marksTotal");
        row_data.push((
            i + 1,
            members.iter().map(source_label).collect::<Vec<_>>(),
            mapped.into_iter().collect::<Vec<_>>().join(", "),
            marks,
        ));
    }
    let mut display = distribution.into_iter().collect::<Vec<_>>();
    display.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    if display.len() > 6 {
        let other = display.drain(5..).map(|(_, v)| v).sum::<f64>();
        display.push(("Other points".into(), other));
    }
    let mut u = vec![text(44., 43., 20., "Syllabus distribution")];
    let title = wrap(s(plan, "title"), 507., 11.0);
    for (i, l) in title.iter().take(2).enumerate() {
        u.push(gray_text(44., 62. + i as f32 * 14., 11., 0.36, l));
    }
    u.push(text(
        44.,
        93.,
        10.,
        format!(
            "{} questions / {} printed marks / {} answer marks",
            questions.len(),
            marks_label(total),
            marks_label(num(plan, "actualMarks"))
        ),
    ));
    u.push(rule(44., 101., 551., 101., 0.65, 0.58));
    for (i, (tag, n)) in display.iter().enumerate() {
        let y = 116. + i as f32 * 14.;
        let ratio = if total > 0. {
            (n / total).clamp(0., 1.)
        } else {
            0.
        };
        u.push(text(44., y, 8., tag));
        u.push(rule(164., y - 3., 423., y - 3., 4., 0.88));
        if ratio > 0. {
            u.push(rule(
                164.,
                y - 3.,
                164. + 259. * ratio as f32,
                y - 3.,
                4.,
                0.35,
            ));
        }
        u.push(text(
            440.,
            y,
            8.,
            format!("{} marks  /  {:.1}%", marks_label(*n), ratio * 100.),
        ));
    }
    let rows_top = (128. + display.len() as f32 * 14.).max(157.);
    let cols = questions.len().div_ceil(45).clamp(1, 5);
    let rows_per_col = questions.len().div_ceil(cols);
    let col_width = 507. / cols as f32;
    let row_h = (595. / rows_per_col.max(1) as f32).min(22.);
    let size = if cols <= 2 { 8.5 } else { 6.4 };
    u.push(gray_text(
        44.,
        rows_top - 11.,
        9.,
        0.43,
        "QUESTION   /   ORIGINAL SOURCE   /   SYLLABUS REF   /   MARKS",
    ));
    for (i, (n, sources, refs, mks)) in row_data.into_iter().enumerate() {
        let row = i % rows_per_col;
        let col = i / rows_per_col;
        let x = 44. + col_width * col as f32;
        let y = rows_top + row_h * row as f32;
        let src = if sources.len() > 1 {
            format!("{} +{}", sources[0], sources.len() - 1)
        } else {
            sources[0].clone()
        };
        let pts = if refs.is_empty() {
            "Unclassified"
        } else {
            &refs
        };
        u.push(text(x, y, size, format!("Q{n} / {src}")));
        let line = format!("{pts} / [{}]", marks_label(mks));
        let line = wrap(&line, col_width - 8., size);
        u.push(gray_text(
            x,
            y + (size + 1.),
            size,
            0.41,
            line.first().cloned().unwrap_or_default(),
        ));
    }
    u.push(gray_text(
        44.,
        828.,
        7.,
        0.53,
        "Distributions are weighted by mapped marks; source references follow printed order.",
    ));
    write_text_pdf(app, path, "Syllabus distribution", &[u])?;
    std::fs::read(path).map_err(internal)
}
