use super::*;
use bank::text;
pub fn question_result(q: &Value) -> Value {
    let mut primary = bank::tags(q)
        .find(|t| t["tag_role"] == "primary")
        .cloned()
        .unwrap_or(json!({}));
    syllabus::overlay(text(q, "subject"), &mut primary);
    json!({"id":q["id"],"paperId":q["source"],"questionRef":q["question_no"],"marks":q["marks"],"topic":primary["topic_cn"].as_str().filter(|s|!s.is_empty()).unwrap_or(text(&primary,"topic")),"subtopic":primary["subtopic_cn"].as_str().filter(|s|!s.is_empty()).unwrap_or(text(&primary,"subtopic")),"knowledgePoint":primary["knowledge_point_cn"],"confidence":q["legacy_metadata"]["question"]["confidence"],"evidence":q["legacy_metadata"]["question"]["evidence"],"qpPdfPage":q["qp_pages"][0],"msPdfPage":q["ms_pages"][0],"pdfSliceUrl":q["qp_url"],"qpUrl":q["qp_url"],"msUrl":q["ms_url"]})
}
