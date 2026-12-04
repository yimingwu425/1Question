//! Shared page flow: pagination, source stamps, numbering and vector assembly.
use super::crop;
use super::layout_exam::{self, writing_height, AnswerMedium, Layout, Style};
use super::layout_ms;
use super::plan::{marks_label, source_label};
use super::*;
use bank::{number as num, text as s};
use pdf_document::{gray_text, rule, step, text, write_text_pdf, Document, Rect, Text};
use std::collections::HashMap;
use std::path::Path;

const FIRST_Y: f64 = 66.;
const LAST_Y: f64 = 796.;
const LEFT: f64 = 44.;
const RIGHT: f64 = 551.;
const GAP: f64 = 12.;

fn add_heading(pages: &mut Vec<Vec<pdf_document::Text>>, heading: &str) -> usize {
    let index = pages.len();
    pages.push(vec![
        text(44., 35., 10., heading),
        text(290., 818., 9., index + 1),
    ]);
    index
}

fn page_header(
    pages: &mut Vec<Vec<pdf_document::Text>>,
    label: &str,
    layout: &Layout,
    kind: &str,
) -> usize {
    let p = add_heading(pages, label);
    if kind == "qp" && layout.style == Style::Wide {
        note_margin(&mut pages[p], 49.);
    }
    p
}
fn note_margin(page: &mut Vec<pdf_document::Text>, y: f32) {
    page.push(gray_text(44., y + 17., 9., 0.49, "Notes"));
    page.push(rule(216., y, 216., LAST_Y as f32, 0.6, 0.83));
}
fn block_top(cursor: f64, height: f64) -> bool {
    height <= LAST_Y - FIRST_Y && cursor + height > LAST_Y
}

#[derive(Clone, Copy)]
pub(super) enum SheetKind {
    Student,
    Scheme,
}

pub(super) async fn assembled(
    app: &App,
    plan: &Value,
    sheet: SheetKind,
    work: &Path,
    docs: &mut HashMap<PathBuf, Document>,
) -> Result<Vec<u8>, ApiError> {
    let student = matches!(sheet, SheetKind::Student);
    let kind = if student { "qp" } else { "ms" };
    let options = Layout::read(plan)?;
    let medium = AnswerMedium::for_plan(plan);
    let title = s(plan, "title");
    let kind_title = if student {
        "STUDENT PAPER"
    } else {
        "MARK SCHEME"
    };
    let is_wide = student && options.style == Style::Wide;
    let x = if is_wide { 226. } else { LEFT };
    let width = RIGHT - x;
    let mut pages = vec![];
    static CLIPS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
    let mut jobs = tokio::task::JoinSet::new();
    let mut stamps: Vec<(usize, PathBuf, Rect)> = vec![];
    let mut numbering: Vec<(usize, Text)> = vec![];
    let mut current = add_heading(&mut pages, kind_title);
    let mut cursor = if student {
        layout_exam::opening(plan, &options, medium, &mut pages[current])?
    } else {
        layout_ms::opening(plan, &mut pages[current])?
    };
    if student && options.cover {
        current = page_header(&mut pages, kind_title, &options, kind);
        cursor = FIRST_Y;
    } else if is_wide {
        note_margin(&mut pages[current], cursor as f32 - 4.);
    }
    for (index, item) in plan["questions"].as_array().unwrap().iter().enumerate() {
        let members = item["members"].as_array().unwrap();
        let m = &members[0];
        let number = index + 1;
        let marks = num(&item["question"], "marksTotal");
        let file = PathBuf::from(s(m, if student { "qpFile" } else { "msFile" }));
        if !docs.contains_key(&file) {
            docs.insert(file.clone(), Document::load(app, &file, false).await?);
        }
        let src = docs.get_mut(&file).unwrap();
        let crops = if student {
            layout_exam::select(app, src, members, plan, options.style, medium).await?
        } else {
            layout_ms::select(app, src, members, plan, medium == AnswerMedium::Choice).await?
        };
        let whole = crops.whole;
        if crops.slices.is_empty() {
            return Err(bad(format!("第 {number} 题没有有效原卷裁切区")));
        }
        let (slices, writing_by_slice) = if student {
            layout_exam::answer_space(src, &crops, members, options.style, medium)
        } else {
            let slots = vec![vec![]; crops.slices.len()];
            (crops.slices, slots)
        };

        let sizes = slices
            .iter()
            .map(|(_, r)| {
                let ratio = if kind == "ms" && medium == AnswerMedium::Choice {
                    1.
                } else {
                    1.05
                };
                let scale = (width / r.width())
                    .min((LAST_Y - FIRST_Y - 82.) / r.height())
                    .min(ratio);
                (scale, r.height() * scale)
            })
            .collect::<Vec<_>>();
        let section = s(item, "section");
        let heading = if section.is_empty() {
            format!("Q{number}")
        } else {
            format!("Q{number}  /  {section}")
        };
        let detail = format!("[Total: {}]", marks_label(marks));
        let required = 24.
            + sizes.iter().map(|(_, h)| h + GAP).sum::<f64>()
            + writing_by_slice
                .iter()
                .map(|w| writing_height(w))
                .sum::<f64>()
            + 29.;
        if block_top(cursor, required)
            || block_top(
                cursor,
                sizes[0].1 + GAP + writing_height(&writing_by_slice[0]) + 37.,
            )
            || cursor + sizes[0].1 + 28. > LAST_Y
        {
            current = page_header(&mut pages, kind_title, &options, kind);
            cursor = FIRST_Y;
        }
        let add_badge =
            |pages: &mut Vec<Vec<pdf_document::Text>>, page: usize, y: f64, cont: bool| {
                let label = if cont {
                    format!("{heading}  Continued")
                } else {
                    heading.clone()
                };
                pages[page].push(text(
                    x as f32,
                    y as f32 + 9.,
                    if cont { 10. } else { 14. },
                    label,
                ));
                if !cont {
                    pages[page].push(gray_text(
                        (RIGHT - 69.) as f32,
                        y as f32 + 9.,
                        10.,
                        0.23,
                        &detail,
                    ));
                }
                pages[page].push(rule(
                    x as f32,
                    y as f32 + 13.,
                    RIGHT as f32,
                    y as f32 + 13.,
                    0.3,
                    0.79,
                ));
            };
        add_badge(&mut pages, current, cursor, false);
        cursor += 23.;
        let orig: u32 = s(m, "questionRef")
            .split('(')
            .next()
            .unwrap_or("")
            .parse()
            .unwrap_or(0);
        for (part, ((pi, rect), (scale, height))) in slices.iter().zip(sizes).enumerate() {
            if part > 0
                && (cursor + height + 8. > LAST_Y
                    || block_top(
                        cursor,
                        height + GAP + writing_height(&writing_by_slice[part]) + 37.,
                    ))
            {
                current = page_header(&mut pages, kind_title, &options, kind);
                cursor = FIRST_Y;
                add_badge(&mut pages, current, cursor, true);
                cursor += 23.;
            }
            let clip = work.join(format!("{kind}-{index}-{part}-clip.pdf"));
            let labels = if whole || orig == 0 {
                vec![]
            } else {
                crop::labels_for_slice(app, src, *pi, *rect, kind, orig).await?
            };
            let permit = CLIPS.acquire().await.map_err(internal)?;
            let (source, output, pi, rect_copy, old, app) = (
                file.clone(),
                clip.clone(),
                *pi,
                *rect,
                labels.clone(),
                app.clone(),
            );
            let (bounds, rotation) = (src.pages[pi].bounds(), src.pages[pi].rotation);
            jobs.spawn(async move {
                let _permit = permit;
                crop::clip_source(
                    &app, &source, bounds, rotation, pi, rect_copy, &old, &output,
                )
                .await
            });
            for (a, suffix) in labels {
                let label = format!("{number}{suffix}");
                let label_size =
                    (10. * scale).min(a.width() * scale / label.chars().count() as f64 * 1.7);
                numbering.push((
                    current,
                    text(
                        (x + (a.0 - rect.0) * scale) as f32,
                        (cursor + (a.3 - rect.1) * scale - 2.) as f32,
                        label_size as f32,
                        label,
                    ),
                ));
            }
            stamps.push((
                current,
                clip,
                Rect(x, cursor, x + rect.width() * scale, cursor + height),
            ));
            cursor += height + GAP;
            for (label, count) in &writing_by_slice[part] {
                if cursor + 28. > LAST_Y {
                    current = page_header(&mut pages, kind_title, &options, kind);
                    cursor = FIRST_Y;
                    add_badge(&mut pages, current, cursor, true);
                    cursor += 23.;
                }
                if !label.is_empty() {
                    pages[current].push(text(x as f32, cursor as f32 + 8., 9., label));
                    cursor += 12.;
                }
                for _ in 0..*count {
                    if cursor + 22. > LAST_Y {
                        current = page_header(&mut pages, kind_title, &options, kind);
                        cursor = FIRST_Y;
                        add_badge(&mut pages, current, cursor, true);
                        cursor += 23.;
                    }
                    pages[current].push(rule(
                        x as f32,
                        cursor as f32 + 10.,
                        RIGHT as f32,
                        cursor as f32 + 10.,
                        0.4,
                        0.72,
                    ));
                    cursor += 16.;
                }
            }
        }
        pages[current].push(gray_text(
            x as f32,
            (cursor + 8.).min(LAST_Y + 2.) as f32,
            8.,
            0.49,
            source_label(m),
        ));
        cursor += if student && options.style == Style::Compact {
            20.
        } else {
            28.
        };
    }
    while let Some(result) = jobs.join_next().await {
        result.map_err(internal)??;
    }
    let base = work.join(format!("{kind}-headings.pdf"));
    write_text_pdf(app, &base, title, &pages)?;
    let result = work.join(format!("{kind}.pdf"));
    let mut steps = vec![step("doc_open", json!({"path":base}))];
    for (page, path, rect) in stamps {
        steps.push(step(
            "stamp_custom",
            json!({"doc":1,"page":page+1,"path":path,"rect":rect.value()}),
        ));
    }
    steps.push(step("doc_flatten", json!({"doc":1})));
    for (page, t) in numbering {
        steps.push(step("page_add_text",json!({"doc":1,"page":page+1,"at":[t.x,t.y-t.size*0.8],"width":80,"text":t.text,"size":t.size})));
    }
    steps.push(step("doc_save", json!({"doc":1,"path":result,"full":true})));
    pdf_engine::report(app, json!(steps)).await?;
    std::fs::read(result).map_err(internal)
}

#[cfg(test)]
mod tests {
    use super::block_top;
    #[test]
    fn keeps_blocks_together_if_they_fit_on_a_fresh_page() {
        assert!(block_top(675., 160.));
        assert!(!block_top(80., 160.));
    }
}
