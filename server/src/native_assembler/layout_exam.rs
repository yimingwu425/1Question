//! Student-paper policy: brief, source cleanup and format-aware answer space.
use super::crop::{self, QuestionSource, Slice};
use super::plan::marks_label;
use super::*;
use bank::{number as num, text as s};
use pdf_document::{gray_text, rule, text, wrap, Document, Page, Rect, Text};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AnswerMedium {
    Choice,
    Booklet,
    WriteOn,
}
impl AnswerMedium {
    pub(super) fn for_plan(plan: &Value) -> Self {
        let subject = s(&plan["filters"], "subject");
        let paper = s(plan, "paperType");
        let pack = packs::get(subject);
        let format = pack
            .as_ref()
            .map(|p| s(&p.rules[paper], "formatType"))
            .unwrap_or("");
        match format {
            "mcq_omr" => Self::Choice,
            "essay_booklet" => Self::Booklet,
            _ => Self::WriteOn,
        }
    }

    fn instructions(self) -> &'static str {
        match self {
            Self::Choice => "Choose A, B, C or D. Each correct answer is worth one mark.",
            Self::Booklet => "Write your answers in a separate answer booklet.",
            Self::WriteOn => "Marks are shown in brackets. Use the space provided.",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Style {
    Compact,
    Exam,
    Wide,
}
pub(super) struct Layout {
    pub style: Style,
    pub cover: bool,
    subtitle: String,
    minutes: u64,
}
impl Layout {
    pub(super) fn read(plan: &Value) -> Result<Self, ApiError> {
        let v = &plan["layout"];
        if !v.is_null() && !v.is_object() {
            return Err(bad("排版设置必须是对象"));
        }
        let style = match v["style"].as_str() {
            None if v["style"].is_null() => Style::Exam,
            Some("compact") => Style::Compact,
            Some("exam") => Style::Exam,
            Some("wide") => Style::Wide,
            _ => return Err(bad("未知排版模式")),
        };
        let cover = match v["cover"].as_bool() {
            Some(val) => val,
            None if v["cover"].is_null() => true,
            None => return Err(bad("封面设置必须是布尔值")),
        };
        let subtitle = crate::library_features::layout_subtitle(&v["subtitle"])?;
        let minutes = if v["minutes"].is_null() {
            (num(plan, "actualMarks") * 1.25).round().max(1.) as u64
        } else {
            v["minutes"]
                .as_u64()
                .filter(|n| (1..=600).contains(n))
                .ok_or_else(|| bad("考试时间须为 1–600 分钟的整数"))?
        };
        Ok(Self {
            style,
            cover,
            subtitle: subtitle.into(),
            minutes,
        })
    }
}

fn writing_guide(s: &str) -> bool {
    let s = s.trim();
    s.chars().count() >= 5 && s.chars().all(|c| matches!(c, '.' | '_' | '·' | '…' | ' '))
}

fn trim_qp(page: &Page, mut r: Rect, trim_body: bool) -> Option<Rect> {
    let lines = page
        .lines
        .iter()
        .filter(|l| r.contains(l.rect))
        .collect::<Vec<_>>();
    let non_content = |s: &str| {
        [
            "BLANK PAGE",
            "©",
            "Permission to reproduce",
            "Copyright Acknowledgements",
        ]
        .iter()
        .any(|prefix| s.trim().starts_with(prefix))
    };
    if !lines.is_empty()
        && lines.iter().any(|l| l.text.trim() == "BLANK PAGE")
        && lines
            .iter()
            .all(|l| non_content(&l.text) || l.text.trim().chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    let footer = lines
        .iter()
        .find(|l| non_content(&l.text) && l.rect.1 > r.1 + 20.);
    if let Some(l) = footer {
        r.3 = r.3.min(l.rect.1 - 2.);
    }
    if trim_body {
        if let Some(bottom) = lines
            .iter()
            .filter(|l| !writing_guide(&l.text) && !non_content(&l.text) && l.rect.3 <= r.3)
            .map(|l| l.rect.3)
            .reduce(f64::max)
        {
            r.3 = r.3.min(bottom + 9.);
        }
    }
    (r.height() > 2.).then_some(r)
}

/// Only remove explicit writing-guide runs on curator-confirmed diagram-free crops.
fn compact_parts(page: &Page, r: Rect) -> Vec<Rect> {
    let mut guides = page
        .lines
        .iter()
        .filter(|l| r.contains(l.rect) && writing_guide(&l.text))
        .map(|l| (l.rect.1, l.rect.3))
        .collect::<Vec<_>>();
    guides.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut runs: Vec<(f64, f64, usize)> = vec![];
    for (top, bottom) in guides {
        if let Some(last) = runs.last_mut().filter(|(_, old, _)| top - *old <= 19.) {
            last.1 = last.1.max(bottom);
            last.2 += 1;
        } else {
            runs.push((top, bottom, 1));
        }
    }
    let mut result = vec![];
    let mut start = r.1;
    for (top, bottom, n) in runs {
        if n >= 2
            && top - start >= 12.
            && r.3 - bottom >= 12.
            && page.lines.iter().all(|l| {
                !r.contains(l.rect)
                    || l.rect.3 <= top
                    || l.rect.1 >= bottom
                    || writing_guide(&l.text)
            })
        {
            result.push(Rect(r.0, start, r.2, top));
            start = bottom;
        }
    }
    result.push(Rect(r.0, start, r.2, r.3));
    result
}

fn answer_lines(member: &Value, marks: f64) -> Vec<(String, usize)> {
    let requested = member["layout_hints"]["answer_lines_recommended"].as_u64();
    let total = requested
        .unwrap_or_else(|| (marks * 2.).round().max(1.) as u64)
        .min(80) as usize;
    if total == 0 {
        return vec![];
    }
    let parts = member["subparts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| num(p, "marks") > 0.)
        .map(|p| (s(p, "ref"), num(p, "marks")))
        .collect::<Vec<_>>();
    if parts.len() <= 1 {
        return vec![(String::new(), total)];
    }
    let sum = parts.iter().map(|(_, marks)| *marks).sum::<f64>();
    let total = total.max(parts.len());
    let distributable = total - parts.len();
    let mut cumulative = 0.;
    let mut assigned = 0;
    let prefix = s(member, "questionRef").split('(').next().unwrap_or("");
    parts
        .into_iter()
        .map(|(rf, marks)| {
            cumulative += marks;
            let next = (distributable as f64 * cumulative / sum).round() as usize;
            let count = next - assigned + 1;
            assigned = next;
            (rf.strip_prefix(prefix).unwrap_or(rf).into(), count)
        })
        .collect()
}

/// Align answer areas with unambiguous original labels, not PDF character offsets.
/// In ambiguous/diagram cases the original crop stays intact and labeled answer
/// areas follow the complete question.
fn at_subparts(p: &Page, r: Rect, writing: &[(String, usize)]) -> Option<Vec<Rect>> {
    let label = regex::Regex::new(r"^(?:[0-9]+\.?\s*)?((?:\([a-z0-9]+\)\s*)+)").unwrap();
    let mut matches = p
        .lines
        .iter()
        .filter(|l| r.contains(l.rect) && l.rect.0 < r.0 + 135.)
        .filter_map(|l| {
            label
                .captures(l.text.trim())
                .map(|c| (c[1].split_whitespace().collect::<String>(), l.rect.1))
        })
        .filter(|(candidate, _)| writing.iter().any(|(id, _)| id == candidate))
        .collect::<Vec<_>>();
    matches.sort_by(|a, b| a.1.total_cmp(&b.1));
    matches.dedup_by(|a, b| a.0 == b.0 && (a.1 - b.1).abs() < 2.);
    if writing.len() < 2
        || matches.len() != writing.len()
        || matches
            .iter()
            .zip(writing)
            .any(|((found, _), (want, _))| found != want)
    {
        return None;
    }
    let mut slices = vec![];
    let mut from = r.1;
    for (_, top) in matches.into_iter().skip(1) {
        let to = top - 2.;
        if to - from < 8.
            || p.lines
                .iter()
                .any(|l| r.contains(l.rect) && l.rect.1 < to && l.rect.3 > to)
        {
            return None;
        }
        slices.push(Rect(r.0, from, r.2, to));
        from = to;
    }
    if r.3 - from < 8. {
        return None;
    }
    slices.push(Rect(r.0, from, r.2, r.3));
    Some(slices)
}

pub(super) fn writing_height(writing: &[(String, usize)]) -> f64 {
    writing
        .iter()
        .map(|(label, n)| *n as f64 * 16. + if label.is_empty() { 0. } else { 12. })
        .sum()
}

pub(super) fn opening(
    plan: &Value,
    options: &Layout,
    medium: AnswerMedium,
    page: &mut Vec<Text>,
) -> Result<f64, ApiError> {
    let title = s(plan, "title");
    let size = if options.cover { 23. } else { 18. };
    let title_lines = wrap(title, 507., size);
    if title_lines.len() > 4 {
        return Err(bad("试卷标题过长，请缩短"));
    }
    let (y, spacing) = if options.cover {
        (120., 29.)
    } else {
        (55., 23.)
    };
    for (i, line) in title_lines.iter().enumerate() {
        page.push(text(44., y + i as f32 * spacing, size, line));
    }
    let mut next = y + title_lines.len() as f32 * spacing + 3.;
    for line in wrap(&options.subtitle, 507., 12.) {
        page.push(gray_text(44., next, 12., 0.32, line));
        next += 15.;
    }
    let subject = s(&plan["filters"], "subject");
    page.push(text(
        44.,
        next,
        10.,
        format!(
            "{subject} / {} questions  |  {} min  |  {} marks",
            plan["questions"].as_array().map_or(0, Vec::len),
            options.minutes,
            marks_label(num(plan, "actualMarks"))
        ),
    ));
    next += 14.;
    page.push(rule(44., next, 551., next, 0.65, 0.55));
    next += 22.;
    if options.cover {
        page.push(text(
            44.,
            next,
            11.,
            "Candidate name: ______________________________",
        ));
        next += 32.;
        page.push(text(
            44.,
            next,
            11.,
            "Centre number: __________    Candidate number: __________",
        ));
        next += 34.;
    }
    let sections = plan["answerSections"]
        .as_array()
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
    if sections.is_empty() {
        page.push(text(44., next, 10., "Answer all questions."));
        next += 17.;
    } else {
        let mut first = 1;
        for sec in sections {
            let end = first + sec["questionCount"].as_u64().unwrap_or(1).max(1) - 1;
            page.push(text(
                44.,
                next,
                10.,
                format!(
                    "Section {}: answer {} of Questions {}-{}.",
                    s(sec, "id"),
                    sec["answerCount"],
                    first,
                    end
                ),
            ));
            next += 17.;
            first = end + 1;
        }
    }
    page.push(text(44., next, 10., medium.instructions()));
    Ok((next + 18.) as f64)
}

pub(super) async fn select(
    app: &App,
    doc: &mut Document,
    members: &[Value],
    plan: &Value,
    style: Style,
    medium: AnswerMedium,
) -> Result<QuestionSource, ApiError> {
    let mut crops =
        match crop::declared_regions(doc, members, "qp", plan["sourcePagePlan"] == true)? {
            Some(c) => c,
            None => {
                crop::legacy_regions(
                    app,
                    doc,
                    members,
                    "qp",
                    plan["mode"] == "paper",
                    medium == AnswerMedium::Choice,
                )
                .await?
            }
        };
    if !crops.whole {
        let trim_body = style == Style::Compact
            && members
                .iter()
                .all(|m| m["layout_hints"]["has_diagram"] == false);
        let shared = members
            .iter()
            .flat_map(|m| {
                m["layout_hints"]["shared_stimulus_pages"]
                    .as_array()
                    .into_iter()
                    .flatten()
            })
            .filter_map(Value::as_u64)
            .collect::<HashSet<_>>();
        crops.slices = crops
            .slices
            .into_iter()
            .flat_map(|(p, r)| {
                let trim = trim_body && !shared.contains(&(p as u64 + 1));
                let Some(r) = trim_qp(&doc.pages[p], r, trim) else {
                    return vec![];
                };
                if trim {
                    compact_parts(&doc.pages[p], r)
                        .into_iter()
                        .map(|r| (p, r))
                        .collect()
                } else {
                    vec![(p, r)]
                }
            })
            .collect();
    }
    Ok(crops)
}

pub(super) type Writing = Vec<(String, usize)>;
pub(super) fn answer_space(
    doc: &Document,
    crops: &QuestionSource,
    members: &[Value],
    style: Style,
    medium: AnswerMedium,
) -> (Vec<Slice>, Vec<Writing>) {
    let mut slices = crops.slices.clone();
    let has_guides = slices
        .iter()
        .map(|(pi, region)| {
            doc.pages[*pi]
                .lines
                .iter()
                .filter(|line| {
                    region.contains(line.rect)
                        && (writing_guide(&line.text) || line.text.contains(".........."))
                })
                .count()
        })
        .sum::<usize>()
        >= 2;
    let writing =
        if style == Style::Exam && medium == AnswerMedium::WriteOn && !crops.whole && !has_guides {
            members
                .iter()
                .flat_map(|m| answer_lines(m, num(m, "marksTotal")))
                .collect::<Writing>()
        } else {
            vec![]
        };
    let m = &members[0];
    let split = if crops.exact
        && slices.len() == 1
        && members.len() == 1
        && m["layout_hints"]["has_diagram"] == false
        && m["layout_hints"]["shared_stimulus_pages"]
            .as_array()
            .is_none_or(Vec::is_empty)
    {
        let (pi, r) = slices[0];
        at_subparts(&doc.pages[pi], r, &writing).map(|parts| (pi, parts))
    } else {
        None
    };
    let slots = if let Some((pi, parts)) = split {
        slices = parts.into_iter().map(|r| (pi, r)).collect();
        writing
            .into_iter()
            .map(|group| vec![group])
            .collect::<Vec<_>>()
    } else {
        let mut slots = vec![vec![]; slices.len()];
        if let Some(last) = slots.last_mut() {
            *last = writing;
        }
        slots
    };
    (slices, slots)
}

#[cfg(test)]
mod layout_tests {
    use super::*;
    use pdf_document::Span;

    #[test]
    fn print_layout_uses_the_same_subtitle_normalization_as_saved_plans() {
        let subtitle = "\u{feff}班级\u{200b}";
        let plan = json!({"layout": {"subtitle": format!(" \u{3000}{subtitle} ")}});
        assert_eq!(Layout::read(&plan).unwrap().subtitle, subtitle);
        let invalid = json!({"layout": {"subtitle": "班\u{7f}级"}});
        assert!(Layout::read(&invalid).is_err());
    }

    #[test]
    fn shipped_paper_formats_control_answer_space_even_when_a_pack_recommends_lines() {
        let doc = Document {
            path: PathBuf::new(),
            pages: vec![Page {
                anchor_cache: Default::default(),
                width: 595.,
                height: 842.,
                rotation: 0,
                lines: vec![],
            }],
            ..Default::default()
        };
        let crops = QuestionSource {
            exact: true,
            whole: false,
            slices: vec![(0, Rect(35., 80., 550., 220.))],
        };
        for (subject, paper, marks, medium) in [
            ("9701", "paper1", 1, AnswerMedium::Choice),
            ("9708", "paper3", 1, AnswerMedium::Choice),
            ("9708", "paper2essay", 12, AnswerMedium::Booklet),
            ("9708", "paper4", 20, AnswerMedium::Booklet),
            ("9708", "paper2dr", 5, AnswerMedium::WriteOn),
            ("9702", "paper2", 5, AnswerMedium::WriteOn),
        ] {
            let plan = json!({"filters":{"subject":subject},"paperType":paper});
            assert_eq!(AnswerMedium::for_plan(&plan), medium);
            for hint in [None, Some(33)] {
                let member = json!({"marksTotal":marks,"questionRef":"1",
                    "layout_hints":{"answer_lines_recommended":hint,"has_diagram":true}});
                let (_, writing) = answer_space(&doc, &crops, &[member], Style::Exam, medium);
                let lines: usize = writing.into_iter().flatten().map(|(_, n)| n).sum();
                assert_eq!(
                    lines,
                    if medium == AnswerMedium::WriteOn {
                        hint.unwrap_or(10)
                    } else {
                        0
                    }
                );
            }
        }
    }

    #[test]
    fn eligible_subparts_and_compact_guide_runs_keep_source_text() {
        let line = |y: f64, text: &str| Span {
            text: text.into(),
            rect: Rect(48., y, 420., y + 8.),
        };
        let p = Page {
            anchor_cache: Default::default(),
            width: 595.,
            height: 842.,
            rotation: 0,
            lines: vec![
                line(96., "1(a) First prompt"),
                line(119., "...................................."),
                line(139., "...................................."),
                line(161., "1(b) Second prompt"),
            ],
        };
        let body = Rect(32., 82., 540., 181.);
        let writing = vec![("(a)".into(), 2), ("(b)".into(), 3)];
        let split = at_subparts(&p, body, &writing).unwrap();
        assert_eq!(split.len(), 2);
        assert_eq!(split[0].3, 159.);
        assert_eq!(split[1].1, 159.);
        assert!(at_subparts(&p, body, &[("(b)".into(), 2), ("(a)".into(), 3)]).is_none());
        let compact = compact_parts(&p, body);
        assert_eq!(compact.len(), 2);
        assert_eq!(compact[0].3, 119.);
        assert_eq!(compact[1].1, 147.);
    }
}
