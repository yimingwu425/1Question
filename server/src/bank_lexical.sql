-- Lexical postings are derived from the question bank and current syllabus, not from a model.
CREATE VIRTUAL TABLE question_terms_fts USING fts5(body, tokenize='porter unicode61');
CREATE VIRTUAL TABLE syllabus_terms_fts USING fts5(
    subject UNINDEXED, tag_id UNINDEXED, body, tokenize='porter unicode61'
);
CREATE VIEW question_terms_source AS
SELECT b.rowid AS bank_rowid,
       coalesce(q.source,'') || ' ' || coalesce(q.question_no,'') || ' ' ||
       coalesce(json_extract(q.data,'$.title'),'') || ' ' ||
       coalesce(json_extract(q.data,'$.topics'),'') || ' ' ||
       coalesce((SELECT group_concat(
           coalesce(json_extract(value,'$.tag_id'),'') || ' ' ||
           coalesce(json_extract(value,'$.syllabus_ref'),'') || ' ' ||
           coalesce(json_extract(value,'$.topic'),'') || ' ' ||
           coalesce(json_extract(value,'$.topic_cn'),'') || ' ' ||
           coalesce(json_extract(value,'$.subtopic'),'') || ' ' ||
           coalesce(json_extract(value,'$.subtopic_cn'),'') || ' ' ||
           coalesce(json_extract(value,'$.knowledge_point_en'),'') || ' ' ||
           coalesce(json_extract(value,'$.knowledge_point_cn'),'') || ' ' ||
           coalesce(json_extract(value,'$.keywords'),''), ' ')
         FROM json_each(q.data,'$.legacy_metadata.tags')),'') || ' ' ||
       CASE WHEN q.legacy=0 OR q.status IN ('reviewed','agent_verified','unclassified','needs_review')
         THEN coalesce(json_extract(q.data,'$.stem_text'),json_extract(q.data,'$.text'),'') || ' ' ||
              coalesce(json_extract(q.data,'$.answer_text'),json_extract(q.data,'$.answer'),'')
         ELSE '' END AS body
FROM bank_index b JOIN questions q ON q.id=b.id;
CREATE VIEW syllabus_terms_source AS
SELECT rowid AS syllabus_rowid, subject, tag_id,
       coalesce(json_extract(data,'$.syllabus_ref'),'') || ' ' ||
       coalesce(json_extract(data,'$.topic'),'') || ' ' ||
       coalesce(json_extract(data,'$.topic_cn'),'') || ' ' ||
       coalesce(json_extract(data,'$.knowledge_point_en'),'') || ' ' ||
       coalesce(json_extract(data,'$.knowledge_point_cn'),'') AS body
FROM syllabus_points;

INSERT INTO question_terms_fts(rowid,body)
SELECT bank_rowid,body FROM question_terms_source;
INSERT INTO syllabus_terms_fts(rowid,subject,tag_id,body)
SELECT syllabus_rowid,subject,tag_id,body FROM syllabus_terms_source;

CREATE TRIGGER question_terms_insert AFTER INSERT ON bank_index BEGIN
  INSERT INTO question_terms_fts(rowid,body)
  SELECT bank_rowid,body FROM question_terms_source WHERE bank_rowid=new.rowid;
END;
CREATE TRIGGER question_terms_delete AFTER DELETE ON bank_index BEGIN
  DELETE FROM question_terms_fts WHERE rowid=old.rowid;
END;
CREATE TRIGGER syllabus_terms_insert AFTER INSERT ON syllabus_points BEGIN
  DELETE FROM syllabus_terms_fts WHERE rowid=new.rowid;
  INSERT INTO syllabus_terms_fts(rowid,subject,tag_id,body)
  SELECT syllabus_rowid,subject,tag_id,body FROM syllabus_terms_source WHERE syllabus_rowid=new.rowid;
END;
CREATE TRIGGER syllabus_terms_update AFTER UPDATE OF subject,tag_id,data ON syllabus_points BEGIN
  DELETE FROM syllabus_terms_fts WHERE rowid=old.rowid OR rowid=new.rowid;
  INSERT INTO syllabus_terms_fts(rowid,subject,tag_id,body)
  SELECT syllabus_rowid,subject,tag_id,body FROM syllabus_terms_source WHERE syllabus_rowid=new.rowid;
END;
CREATE TRIGGER syllabus_terms_delete AFTER DELETE ON syllabus_points BEGIN
  DELETE FROM syllabus_terms_fts WHERE rowid=old.rowid;
END;
