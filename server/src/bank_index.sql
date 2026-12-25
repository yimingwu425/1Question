ALTER TABLE questions ADD COLUMN source TEXT GENERATED ALWAYS AS (json_extract(data,'$.source')) VIRTUAL;
ALTER TABLE questions ADD COLUMN legacy INTEGER GENERATED ALWAYS AS (json_extract(data,'$.legacy_metadata') IS NOT NULL) VIRTUAL;
ALTER TABLE questions ADD COLUMN year INTEGER GENERATED ALWAYS AS (coalesce(json_extract(data,'$.year'), CASE WHEN (legacy=0 AND source GLOB '[0-9][0-9][0-9][0-9]_[msw][0-9][0-9]_[0-9]*' AND length(source) IN (10,11)) THEN 2000+cast(substr(source,7,2) as integer) END)) VIRTUAL;
ALTER TABLE questions ADD COLUMN paper_type TEXT GENERATED ALWAYS AS (CASE WHEN (legacy=0 AND source GLOB '[0-9][0-9][0-9][0-9]_[msw][0-9][0-9]_[0-9]*' AND length(source) IN (10,11)) THEN ('paper'||substr(source,10,1)) ELSE json_extract(data,'$.paper_type') END) VIRTUAL;
ALTER TABLE questions ADD COLUMN season TEXT GENERATED ALWAYS AS (CASE WHEN (legacy=0 AND source GLOB '[0-9][0-9][0-9][0-9]_[msw][0-9][0-9]_[0-9]*' AND length(source) IN (10,11)) THEN substr(source,6,1) ELSE coalesce(json_extract(data,'$.legacy_metadata.paper.season'),json_extract(data,'$.source_metadata.season')) END) VIRTUAL;
ALTER TABLE questions ADD COLUMN component TEXT GENERATED ALWAYS AS (CASE WHEN (legacy=0 AND source GLOB '[0-9][0-9][0-9][0-9]_[msw][0-9][0-9]_[0-9]*' AND length(source) IN (10,11)) THEN substr(source,10) ELSE coalesce(json_extract(data,'$.legacy_metadata.paper.component'),json_extract(data,'$.source_metadata.component')) END) VIRTUAL;
ALTER TABLE questions ADD COLUMN variant TEXT GENERATED ALWAYS AS (CASE WHEN (legacy=0 AND source GLOB '[0-9][0-9][0-9][0-9]_[msw][0-9][0-9]_[0-9]*' AND length(source) IN (10,11)) THEN substr(source,-1) ELSE coalesce(json_extract(data,'$.legacy_metadata.paper.variant'),json_extract(data,'$.source_metadata.variant')) END) VIRTUAL;
ALTER TABLE questions ADD COLUMN source_type TEXT GENERATED ALWAYS AS (CASE WHEN (legacy=0 AND source GLOB '[0-9][0-9][0-9][0-9]_[msw][0-9][0-9]_[0-9]*' AND length(source) IN (10,11)) THEN 'past_paper' ELSE coalesce(json_extract(data,'$.legacy_metadata.paper.source_type'),json_extract(data,'$.source_metadata.source_type')) END) VIRTUAL;
ALTER TABLE questions ADD COLUMN question_no TEXT GENERATED ALWAYS AS (json_extract(data,'$.question_no')) VIRTUAL;
ALTER TABLE questions ADD COLUMN marks REAL GENERATED ALWAYS AS (json_extract(data,'$.marks')) VIRTUAL;
ALTER TABLE questions ADD COLUMN status TEXT GENERATED ALWAYS AS (json_extract(data,'$.status')) VIRTUAL;
ALTER TABLE questions ADD COLUMN confidence TEXT GENERATED ALWAYS AS (json_extract(data,'$.legacy_metadata.question.confidence')) VIRTUAL;
ALTER TABLE questions ADD COLUMN needs_review INTEGER GENERATED ALWAYS AS (json_extract(data,'$.legacy_metadata.question.needs_review')) VIRTUAL;
ALTER TABLE questions ADD COLUMN primary_tag_id TEXT GENERATED ALWAYS AS (coalesce(json_extract(data,'$.legacy_metadata.question.primary_tag_id'),json_extract(data,'$.legacy_metadata.tags[0].tag_id'))) VIRTUAL;
CREATE TABLE bank_index(id TEXT PRIMARY KEY,subject TEXT,source TEXT,legacy INTEGER,year INTEGER,paper_type TEXT,season TEXT,component TEXT,variant TEXT,source_type TEXT,question_no TEXT,marks REAL,status TEXT,confidence TEXT,needs_review INTEGER,primary_tag_id TEXT,top_no TEXT,qorder REAL,cscore REAL,section TEXT,legacy_id INTEGER,legacy_season TEXT);

CREATE INDEX bank_subject_year ON bank_index(subject,year DESC,paper_type);
CREATE INDEX bank_source_ref ON bank_index(subject,source,question_no);
CREATE INDEX bank_source_top ON bank_index(subject,source,top_no,marks);
CREATE INDEX bank_component ON bank_index(subject,component,variant);
CREATE INDEX bank_unclassified ON bank_index(subject,year DESC,source) WHERE status='unclassified';
CREATE TABLE question_tags(question_id TEXT NOT NULL,tag_id TEXT,syllabus_ref TEXT,tag_role TEXT,weighted_marks REAL,topic TEXT,subtopic TEXT,kp_cn TEXT,kp_en TEXT,keywords TEXT,raw TEXT);
CREATE INDEX tag_question ON question_tags(question_id,tag_role);
CREATE INDEX tag_lookup ON question_tags(tag_id,question_id);
CREATE INDEX tag_syllabus ON question_tags(syllabus_ref,question_id);
CREATE INDEX tag_topic ON question_tags(topic,tag_role,question_id);
CREATE INDEX tag_subtopic ON question_tags(subtopic,tag_role,question_id);
CREATE VIRTUAL TABLE questions_fts USING fts5(question_id UNINDEXED,title,text,topics_text,keyword_text,tokenize='trigram');
CREATE VIEW bank_index_source AS
SELECT q.id,
       q.subject,
       q.source,
       q.legacy,
       q.year,
       q.paper_type,
       q.season,
       q.component,
       q.variant,
       q.source_type,
       q.question_no,
       q.marks,
       q.status,
       q.confidence,
       q.needs_review,
       q.primary_tag_id,
       substr(q.question_no,1,instr(q.question_no||'(','(')-1) AS top_no,
       json_extract(q.data,'$.legacy_metadata.question.question_order') AS qorder,
       json_extract(q.data,'$.legacy_metadata.question.confidence_score') AS cscore,
       json_extract(q.data,'$.syllabus_refs[0]') AS section,
       json_extract(q.data,'$.legacy_metadata.question.question_id') AS legacy_id,
       json_extract(q.data,'$.legacy_metadata.paper.season') AS legacy_season
FROM questions q;
CREATE VIEW question_tags_source AS
SELECT q.id AS question_id,
       json_extract(t.value,'$.tag_id') AS tag_id,
       json_extract(t.value,'$.syllabus_ref') AS syllabus_ref,
       json_extract(t.value,'$.tag_role') AS tag_role,
       json_extract(t.value,'$.weighted_marks_for_tag') AS weighted_marks,
       json_extract(t.value,'$.topic') AS topic,
       json_extract(t.value,'$.subtopic') AS subtopic,
       json_extract(t.value,'$.knowledge_point_cn') AS kp_cn,
       json_extract(t.value,'$.knowledge_point_en') AS kp_en,
       json_extract(t.value,'$.keywords') AS keywords,
       t.value AS raw
FROM questions q, json_each(q.data,'$.legacy_metadata.tags') t
UNION ALL
SELECT q.id AS question_id,
       NULL AS tag_id,
       NULL AS syllabus_ref,
       NULL AS tag_role,
       NULL AS weighted_marks,
       t.value AS topic,
       NULL AS subtopic,
       NULL AS kp_cn,
       NULL AS kp_en,
       NULL AS keywords,
       NULL AS raw
FROM questions q, json_each(q.data,'$.topics') t
WHERE q.legacy=0 AND t.type='text';
CREATE VIEW questions_fts_source AS
SELECT b.rowid AS bank_rowid,
       q.id AS question_id,
       json_extract(q.data,'$.title') AS title,
       json_extract(q.data,'$.text') AS text,
       json_extract(q.data,'$.topics') AS topics_text,
       coalesce(json_extract(q.data,'$.source'),'')||char(10)||
       coalesce(json_extract(q.data,'$.question_no'),'')||char(10)||
       coalesce(json_extract(q.data,'$.legacy_metadata.paper.qp_file'),'')||char(10)||
       coalesce(json_extract(q.data,'$.legacy_metadata.paper.ms_file'),'')||char(10)||
       coalesce(json_extract(q.data,'$.legacy_metadata.question.evidence'),'')||char(10)||
       coalesce((SELECT group_concat(
           coalesce(json_extract(value,'$.tag_id'),'')||char(10)||
           coalesce(json_extract(value,'$.topic'),'')||char(10)||
           coalesce(json_extract(value,'$.topic_cn'),'')||char(10)||
           coalesce(json_extract(value,'$.subtopic'),'')||char(10)||
           coalesce(json_extract(value,'$.subtopic_cn'),'')||char(10)||
           coalesce(json_extract(value,'$.knowledge_point_cn'),'')||char(10)||
           coalesce(json_extract(value,'$.knowledge_point_en'),'')||char(10)||
           coalesce(json_extract(value,'$.keywords'),''),char(10))
         FROM json_each(q.data,'$.legacy_metadata.tags')),'')||
       CASE WHEN q.legacy=0 THEN
           coalesce(json_extract(q.data,'$.text'),'')||char(10)||
           coalesce(json_extract(q.data,'$.answer'),'')||char(10)||
           coalesce(json_extract(q.data,'$.title'),'')||char(10)||
           coalesce(json_extract(q.data,'$.topics'),'')
       ELSE '' END||char(10)||char(10) AS keyword_text
FROM bank_index b JOIN questions q ON q.id=b.id;
CREATE TRIGGER bank_insert AFTER INSERT ON questions BEGIN
  DELETE FROM questions_fts WHERE rowid=(SELECT rowid FROM bank_index WHERE id=new.id);
  DELETE FROM question_tags WHERE question_id=new.id;
  DELETE FROM bank_index WHERE id=new.id;
  INSERT INTO bank_index(id,subject,source,legacy,year,paper_type,season,component,variant,source_type,question_no,marks,status,confidence,needs_review,primary_tag_id,top_no,qorder,cscore,section,legacy_id,legacy_season)
  SELECT id,subject,source,legacy,year,paper_type,season,component,variant,source_type,question_no,marks,status,confidence,needs_review,primary_tag_id,top_no,qorder,cscore,section,legacy_id,legacy_season
  FROM bank_index_source WHERE id=new.id;
  INSERT INTO question_tags(question_id,tag_id,syllabus_ref,tag_role,weighted_marks,topic,subtopic,kp_cn,kp_en,keywords,raw)
  SELECT question_id,tag_id,syllabus_ref,tag_role,weighted_marks,topic,subtopic,kp_cn,kp_en,keywords,raw
  FROM question_tags_source WHERE question_id=new.id;
  INSERT INTO questions_fts(rowid,question_id,title,text,topics_text,keyword_text)
  SELECT bank_rowid,question_id,title,text,topics_text,keyword_text
  FROM questions_fts_source WHERE question_id=new.id;
END;
CREATE TRIGGER bank_update AFTER UPDATE OF data,id,subject ON questions BEGIN
  DELETE FROM questions_fts WHERE rowid=(SELECT rowid FROM bank_index WHERE id=old.id);
  DELETE FROM question_tags WHERE question_id=old.id;
  DELETE FROM bank_index WHERE id=old.id;
  DELETE FROM questions_fts WHERE new.id!=old.id AND rowid=(SELECT rowid FROM bank_index WHERE id=new.id);
  DELETE FROM question_tags WHERE new.id!=old.id AND question_id=new.id;
  DELETE FROM bank_index WHERE new.id!=old.id AND id=new.id;
  INSERT INTO bank_index(id,subject,source,legacy,year,paper_type,season,component,variant,source_type,question_no,marks,status,confidence,needs_review,primary_tag_id,top_no,qorder,cscore,section,legacy_id,legacy_season)
  SELECT id,subject,source,legacy,year,paper_type,season,component,variant,source_type,question_no,marks,status,confidence,needs_review,primary_tag_id,top_no,qorder,cscore,section,legacy_id,legacy_season
  FROM bank_index_source WHERE id=new.id;
  INSERT INTO question_tags(question_id,tag_id,syllabus_ref,tag_role,weighted_marks,topic,subtopic,kp_cn,kp_en,keywords,raw)
  SELECT question_id,tag_id,syllabus_ref,tag_role,weighted_marks,topic,subtopic,kp_cn,kp_en,keywords,raw
  FROM question_tags_source WHERE question_id=new.id;
  INSERT INTO questions_fts(rowid,question_id,title,text,topics_text,keyword_text)
  SELECT bank_rowid,question_id,title,text,topics_text,keyword_text
  FROM questions_fts_source WHERE question_id=new.id;
END;
CREATE TRIGGER bank_delete AFTER DELETE ON questions BEGIN DELETE FROM questions_fts WHERE rowid=(SELECT rowid FROM bank_index WHERE id=old.id); DELETE FROM question_tags WHERE question_id=old.id; DELETE FROM bank_index WHERE id=old.id; END;
UPDATE questions SET data=data;
