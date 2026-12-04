//! Mark-scheme policy: exact answer crops first, verified legacy rows as fallback.
use super::crop::{self, QuestionSource, Slice};
use super::plan::marks_label;
use super::*;
use bank::{number as num, text as s};
use pdf_document::{rule, text, wrap, Document, Rect, Text};
fn mcq_region(doc: &Document, m: &Value) -> Result<Vec<(usize, Rect)>, ApiError> {
    let ref_no = s(m, "questionRef");
    let combined =
        regex::Regex::new(&format!(r"^{}\s+[ABCD](?:\s+1)?$", regex::escape(ref_no))).unwrap();
    for (pi, p) in doc.pages.iter().enumerate() {
        for line in &p.lines {
            let r = line.rect;
            if r.1 <= 50. || r.1 >= p.height - 55. {
                continue;
            }
            let line_text = line.text.trim();
            let answer = if combined.is_match(line_text) {
                Some(r)
            } else if line_text == ref_no {
                let matches = p
                    .lines
                    .iter()
                    .filter(|l| {
                        ["A", "B", "C", "D"].contains(&l.text.trim())
                            && (l.rect.1 - r.1).abs() < 3.
                            && l.rect.0 > r.2
                            && l.rect.0 < r.2 + 180.
                    })
                    .collect::<Vec<_>>();
                if matches.len() == 1 {
                    let a = matches[0].rect;
                    Some(Rect(r.0, r.1.min(a.1), a.2, r.3.max(a.3)))
                } else {
                    None
                }
            } else {
                None
            };
            if let Some(a) = answer {
                return Ok(vec![(
                    pi,
                    Rect(
                        (a.0 - 3.).max(0.),
                        (a.1 - 3.).max(0.),
                        (a.2 + 4.).min(p.width),
                        (a.3 + 3.).min(p.height),
                    ),
                )]);
            }
        }
    }
    Err(bad(format!(
        "{} Q{ref_no}: 不能可靠定位原选择题答案",
        s(m, "paperId")
    )))
}

fn include_level_tables(doc: &Document, slices: &mut Vec<Slice>) {
    let selected_text = slices
        .iter()
        .map(|(p, r)| doc.pages[*p].text(Some(*r)))
        .collect::<Vec<_>>()
        .join("\n");
    let re = regex::Regex::new(r"Table [A-Z]").unwrap();
    let tables = re
        .find_iter(&selected_text)
        .map(|m| m.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    for table in tables {
        for (pi, page) in doc.pages.iter().enumerate() {
            if page.lines.iter().any(|l| {
                l.text.starts_with(&format!("{table}:")) && l.rect.0 < 80. && l.rect.1 < 80.
            }) && !slices.iter().any(|(p, _)| *p == pi)
            {
                slices.push((pi, Rect(65., 115., page.width - 60., crop::bounds(page).1)));
            }
        }
    }
}

pub(super) async fn select(
    app: &App,
    doc: &mut Document,
    members: &[Value],
    plan: &Value,
    mcq: bool,
) -> Result<QuestionSource, ApiError> {
    if let Some(crops) = crop::declared_regions(doc, members, "ms", plan["sourcePagePlan"] == true)?
    {
        return Ok(crops);
    }
    if mcq {
        let m = &members[0];
        let slices = match mcq_region(doc, m) {
            Ok(r) => r,
            Err(_) => {
                for pi in 0..doc.pages.len() {
                    doc.prepare_page(app, pi, "ms", None).await?;
                }
                mcq_region(doc, m)?
            }
        };
        return Ok(QuestionSource {
            exact: false,
            whole: false,
            slices,
        });
    }
    let mut crops =
        crop::legacy_regions(app, doc, members, "ms", plan["mode"] == "paper", false).await?;
    include_level_tables(doc, &mut crops.slices);
    Ok(crops)
}

pub(super) fn opening(plan: &Value, page: &mut Vec<Text>) -> Result<f64, ApiError> {
    let title_lines = wrap(s(plan, "title"), 507., 18.);
    if title_lines.len() > 4 {
        return Err(bad("试卷标题过长，请缩短"));
    }
    for (i, line) in title_lines.iter().enumerate() {
        page.push(text(44., 55. + i as f32 * 23., 18., line));
    }
    let next = 55. + title_lines.len() as f32 * 23. + 3.;
    let subject = s(&plan["filters"], "subject");
    page.push(text(
        44.,
        next,
        10.,
        format!(
            "{subject} / {} questions  |  {} marks",
            plan["questions"].as_array().map_or(0, Vec::len),
            marks_label(num(plan, "printedMarks"))
        ),
    ));
    page.push(rule(44., next + 14., 551., next + 14., 0.65, 0.55));
    Ok((next + 36.) as f64)
}
