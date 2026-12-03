//! Optional, pinned, local-only multilingual MiniLM. Installing the pack never sends student data.
use super::*;
use ort::{session::Session, value::Tensor};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path as FsPath,
    sync::LazyLock,
};
use tokenizers::{Tokenizer, TruncationParams};
const MODEL: &str = "paraphrase-multilingual-MiniLM-L12-v2:q8:66fc00f5:clean-stem-v2";
const BUILTIN: &str = "builtin-hybrid-v1";
const MODEL_SHA: &str = "66fc00f5f29afcaff34092e1bdd20008ca3918265a82fb9695a551e510cc4ebc";
const TOKENIZER_SHA: &str = "b60b6b43406a48bf3638526314f3d232d97058bc93472ff2de930d43686fa441";
const ORT_SHA: &str = "637c0aed2688fe886ea69adbb260bbad8af9bdd40ea45b879f692d0bd0c1e459";
static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn shutdown() {
    STOP.store(true, std::sync::atomic::Ordering::Release);
    ENGINE.lock().unwrap().take();
}
struct Engine {
    session: Session,
    tokenizer: Tokenizer,
}
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
struct Worker {
    child: Child,
    input: Option<ChildStdin>,
    out: BufReader<ChildStdout>,
}
impl Worker {
    fn start(dir: &FsPath) -> Result<Self, ApiError> {
        let mut child = Command::new(std::env::current_exe().map_err(internal)?)
            .args(["--embedding-worker"])
            .arg(dir)
            .env_clear()
            .env("RAYON_NUM_THREADS", "2")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(internal)?;
        let input = child.stdin.take();
        let out = BufReader::new(child.stdout.take().unwrap());
        Ok(Self { child, input, out })
    }
    fn embed(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>, ApiError> {
        let w = self.input.as_mut().unwrap();
        serde_json::to_writer(&mut *w, texts).map_err(internal)?;
        w.write_all(b"\n")
            .and_then(|_| w.flush())
            .map_err(internal)?;
        let mut line = String::new();
        if self.out.read_line(&mut line).map_err(internal)? == 0 {
            return Err(bad("向量进程已退出；请检查模型包"));
        }
        let answer: Result<Vec<Vec<f32>>, String> =
            serde_json::from_str(&line).map_err(internal)?;
        let v = answer.map_err(bad)?;
        if v.len() != texts.len()
            || v.iter()
                .any(|x| x.len() != 384 || x.iter().any(|y| !y.is_finite()))
        {
            return Err(bad("向量进程输出无效"));
        }
        Ok(v)
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.input.take();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while matches!(self.child.try_wait(), Ok(None)) && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10))
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
pub fn worker(dir: PathBuf) -> ! {
    let mut engine = Engine::load(&dir).map_err(|e| {
        e.1 .0["error"]
            .as_str()
            .unwrap_or("模型加载失败")
            .to_owned()
    });
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let result: Result<Vec<Vec<f32>>, String> = (|| {
            let texts: Vec<String> =
                serde_json::from_str(&line).map_err(|_| "无效输入".to_string())?;
            if texts.is_empty()
                || texts.len() > 32
                || texts.iter().any(|s| s.chars().count() > 5000)
            {
                return Err("输入超限".into());
            }
            engine
                .as_mut()
                .map_err(|e| e.clone())?
                .embed(&texts)
                .map_err(|e| e.1 .0["error"].as_str().unwrap_or("推理失败").to_owned())
        })();
        if serde_json::to_writer(&mut out, &result).is_err()
            || out.write_all(b"\n").and_then(|_| out.flush()).is_err()
        {
            break;
        }
    }
    drop(engine);
    drop(out);
    // The worker owns no DB or persistent files. After flushing the pipe and dropping
    // its session, skip the vendor dylib's faulty macOS process-global exit handlers.
    #[cfg(unix)]
    unsafe {
        libc::_exit(0)
    }
    #[cfg(not(unix))]
    std::process::exit(0)
}
static ENGINE: LazyLock<Mutex<Option<(PathBuf, Worker)>>> = LazyLock::new(Default::default);
static INDEXING: LazyLock<Mutex<HashSet<(PathBuf, String, String)>>> =
    LazyLock::new(Default::default);
static FAILED: LazyLock<Mutex<HashMap<(PathBuf, String, String), String>>> =
    LazyLock::new(Default::default);
fn dir(app: &App) -> PathBuf {
    app.data.join("models/multilingual-minilm")
}
pub fn installed(app: &App) -> bool {
    dir(app).is_dir()
}
fn check(p: &FsPath, sha: &str) -> Result<(), ApiError> {
    let hash = format!(
        "{:x}",
        Sha256::digest(fs::read(p).map_err(|_| bad("本地向量模型包不完整，请重新安装"))?)
    );
    if hash != sha {
        return Err(bad("本地模型包文件校验失败"));
    }
    Ok(())
}
impl Engine {
    fn load(d: &FsPath) -> Result<Self, ApiError> {
        let lib = d.join("libonnxruntime.dylib");
        let model = d.join("model_quantized.onnx");
        let config = d.join("tokenizer.json");
        check(&lib, ORT_SHA)?;
        check(&model, MODEL_SHA)?;
        check(&config, TOKENIZER_SHA)?;
        ort::init_from(lib.to_string_lossy())
            .with_name("1Learn MiniLM")
            .commit()
            .map_err(internal)?;
        let session = Session::builder()
            .map_err(internal)?
            .with_intra_threads(3)
            .map_err(internal)?
            .commit_from_file(model)
            .map_err(internal)?;
        let mut tokenizer = Tokenizer::from_file(config).map_err(internal)?;
        tokenizer.with_padding(None);
        tokenizer
            .with_truncation(Some(TruncationParams {
                max_length: 128,
                ..Default::default()
            }))
            .map_err(internal)?;
        Ok(Self { session, tokenizer })
    }
    fn embed(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>, ApiError> {
        let rows = self
            .tokenizer
            .encode_batch(texts.iter().map(|s| s.as_str()).collect::<Vec<_>>(), true)
            .map_err(internal)?;
        let width = rows.iter().map(|x| x.len()).max().unwrap_or(0);
        if width == 0 || rows.len() > 32 {
            return Err(bad("向量输入为空或批量过大"));
        }
        let len = rows.len() * width;
        let mut ids = vec![1i64; len];
        let mut mask = vec![0i64; len];
        let mut types = vec![0i64; len];
        for (i, r) in rows.iter().enumerate() {
            for (j, &id) in r.get_ids().iter().enumerate() {
                ids[i * width + j] = id as i64;
                mask[i * width + j] = 1;
                types[i * width + j] = r.get_type_ids()[j] as i64
            }
        }
        let shape = [rows.len(), width];
        let tensor = |v| Tensor::from_array((shape, v)).map_err(internal);
        let mut inputs = ort::inputs!["input_ids"=>tensor(ids)?,"attention_mask"=>tensor(mask)?];
        if self
            .session
            .inputs
            .iter()
            .any(|i| i.name == "token_type_ids")
        {
            inputs.push(("token_type_ids".into(), tensor(types)?.into()))
        }
        let out = self.session.run(inputs).map_err(internal)?;
        let (s, values) = out[0].try_extract_tensor::<f32>().map_err(internal)?;
        if s.as_ref() != [rows.len() as i64, width as i64, 384] {
            return Err(bad("多语言模型输出维度不符"));
        }
        let mut result = vec![];
        for (i, r) in rows.iter().enumerate() {
            let mut v = vec![0f32; 384];
            for j in 0..r.len() {
                let offset = (i * width + j) * 384;
                for (x, y) in v.iter_mut().zip(&values[offset..offset + 384]) {
                    *x += *y;
                }
            }
            let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
            if !norm.is_finite() || norm <= 0. {
                return Err(bad("模型返回无效向量"));
            }
            v.iter_mut().for_each(|x| *x /= norm);
            result.push(v)
        }
        Ok(result)
    }
}
fn encode(app: &App, model: &str, texts: &[String]) -> Result<Vec<Vec<f32>>, ApiError> {
    if model == BUILTIN {
        return Ok(texts.iter().map(|s| semantic::embedding(s)).collect());
    }
    let d = dir(app);
    let mut slot = ENGINE.lock().unwrap();
    if slot.as_ref().is_none_or(|(path, _)| path != &d) {
        *slot = Some((d.clone(), Worker::start(&d)?))
    }
    let v = slot.as_mut().unwrap().1.embed(texts);
    if v.is_err() {
        slot.take();
    }
    v
}
pub fn init(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS local_embeddings(question_id TEXT NOT NULL REFERENCES questions(id) ON DELETE CASCADE,model TEXT NOT NULL,dimensions INTEGER NOT NULL,vector BLOB NOT NULL,PRIMARY KEY(question_id,model));
 CREATE TRIGGER IF NOT EXISTS local_embedding_dirty AFTER UPDATE OF data ON questions WHEN json_extract(old.data,'$.title') IS NOT json_extract(new.data,'$.title') OR json_extract(old.data,'$.text') IS NOT json_extract(new.data,'$.text') OR json_extract(old.data,'$.topics') IS NOT json_extract(new.data,'$.topics') OR json_extract(old.data,'$.legacy_metadata.tags') IS NOT json_extract(new.data,'$.legacy_metadata.tags') BEGIN DELETE FROM local_embeddings WHERE question_id=old.id; END;")
}
fn counts(app: &App, subject: &str, model: &str) -> Result<(usize, usize), ApiError> {
    app.db.lock().unwrap().query_row("SELECT count(*),count(e.question_id) FROM bank_index b LEFT JOIN local_embeddings e ON e.question_id=b.id AND e.model=?2 WHERE b.subject=?1",params![subject,model],|r|Ok((r.get(0)?,r.get(1)?))).map_err(internal)
}
fn build(app: &App, subject: &str, model: &str) -> Result<(), ApiError> {
    loop {
        if STOP.load(std::sync::atomic::Ordering::Acquire) {
            return Ok(());
        }
        let batch: Vec<(String, String)> = {
            let db = app.db.lock().unwrap();
            let mut st=db.prepare("SELECT b.id,q.data FROM bank_index b JOIN questions q ON q.id=b.id WHERE b.subject=?1 AND NOT EXISTS(SELECT 1 FROM local_embeddings e WHERE e.question_id=b.id AND e.model=?2) ORDER BY b.id LIMIT 16").map_err(internal)?;
            let it = st
                .query_map(params![subject, model], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(internal)?;
            it.collect::<rusqlite::Result<_>>().map_err(internal)?
        };
        if batch.is_empty() {
            break;
        }
        let texts = batch
            .iter()
            .map(|(_, raw)| {
                let q: Value = serde_json::from_str(raw).map_err(internal)?;
                let tags = bank::tags(&q)
                    .flat_map(|t| {
                        ["knowledge_point_en", "knowledge_point_cn"]
                            .into_iter()
                            .filter_map(|k| t[k].as_str())
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                let topics = q["topics"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" ");
                let raw = bank::text(&q, "text")
                    .replace('ﬁ', "fi")
                    .replace('ﬃ', "ffi")
                    .replace('ﬀ', "ff")
                    .replace('ﬂ', "fl");
                // Raw text layers include isolated axis labels, whitespace and answer lines.
                // Keep the source untouched; clean only the input to the retrieval index.
                let stem = raw
                    .split(|c: char| !c.is_alphabetic())
                    .filter(|w| w.chars().count() > 1)
                    .take(350)
                    .collect::<Vec<_>>()
                    .join(" ");
                let mut unique = HashSet::new();
                let keywords = stem
                    .split_whitespace()
                    .map(str::to_lowercase)
                    .filter(|s| {
                        s.len() > 3
                            && ![
                                "show",
                                "that",
                                "find",
                                "given",
                                "each",
                                "value",
                                "values",
                                "where",
                                "using",
                                "hence",
                                "following",
                                "which",
                                "with",
                                "possible",
                                "other",
                                "this",
                                "question",
                                "answer",
                                "term",
                                "diagram",
                                "terms",
                                "point",
                                "form",
                                "integer",
                                "integers",
                            ]
                            .contains(&s.as_str())
                            && unique.insert(s.clone())
                    })
                    .take(16)
                    .collect::<Vec<_>>()
                    .join(" ");
                Ok(format!(
                    "{topics} {tags} {keywords}. {stem} {}",
                    bank::text(&q, "title")
                )
                .chars()
                .take(4000)
                .collect::<String>())
            })
            .collect::<Result<Vec<_>, ApiError>>()?;
        let vecs = encode(app, model, &texts)?;
        let mut db = app.db.lock().unwrap();
        let tx = db.transaction().map_err(internal)?;
        for ((id, raw), v) in batch.iter().zip(vecs) {
            let bytes: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
            tx.execute("INSERT OR REPLACE INTO local_embeddings SELECT id,?2,?3,?4 FROM questions WHERE id=?1 AND data=?5",params![id,model,v.len(),bytes,raw]).map_err(internal)?;
        }
        tx.commit().map_err(internal)?;
    }
    Ok(())
}
pub async fn search(
    app: &App,
    subject: &str,
    query: &str,
    f: indexed::Filter,
    limit: usize,
) -> Result<Value, ApiError> {
    let model = if installed(app) { MODEL } else { BUILTIN };
    let key = (app.data.clone(), subject.to_string(), model.to_string());
    let (total, ready) = counts(app, subject, model)?;
    if ready < total {
        let need = INDEXING.lock().unwrap().insert(key.clone());
        if need {
            let clone = app.clone();
            let k = key.clone();
            let job = tokio::task::spawn_blocking(move || {
                let result = build(&clone, &k.1, &k.2);
                if let Err(err) = &result {
                    FAILED.lock().unwrap().insert(
                        k.clone(),
                        err.1 .0["error"].as_str().unwrap_or("索引失败").into(),
                    );
                }
                INDEXING.lock().unwrap().remove(&k);
                result
            });
            if total - ready <= 32 {
                job.await.map_err(internal)??
            }
        }
        let (n, r) = counts(app, subject, model)?;
        if r < n {
            if let Some(error) = FAILED.lock().unwrap().remove(&key) {
                return Err(bad(error));
            }
            return Ok(
                json!({"query":query,"model":model,"total":0,"results":[],"indexing":true,"indexed":r,"required":n}),
            );
        }
    }
    let clone = app.clone();
    let query = query.to_owned();
    tokio::task::spawn_blocking(move||{
 let vector=encode(&clone,model,std::slice::from_ref(&query))?.pop().unwrap();let mut ranked:Vec<(String,f64)>=vec![];
 {let db=clone.db.lock().unwrap();let mut args=f.args;args.push(model.into());let mut st=db.prepare(&format!("SELECT e.question_id,e.dimensions,e.vector FROM bank_index b JOIN local_embeddings e ON e.question_id=b.id WHERE {} AND e.model=?{}",f.sql,args.len())).map_err(internal)?;
 let mut rows=st.query(rusqlite::params_from_iter(&args)).map_err(internal)?;while let Some(r)=rows.next().map_err(internal)?{let dim:usize=r.get(1).map_err(internal)?;let bytes=r.get_ref(2).map_err(internal)?.as_blob().map_err(internal)?;if dim!=vector.len()||bytes.len()!=dim*4{return Err(bad("本地向量维度错误"))}let sim=bytes.chunks_exact(4).zip(&vector).map(|(b,y)|f32::from_le_bytes(b.try_into().unwrap())as f64*(*y as f64)).sum::<f64>();if sim>=0.08{ranked.push((r.get(0).map_err(internal)?,sim))}}}
 ranked.sort_by(|a,b|b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));let mut results=vec![];for(id,sim)in ranked.into_iter().take(limit){let q=get_question(&clone,&id)?;let mut v=agent::question_result(&q);v["similarity"]=json!(sim);v["matchScorePct"]=json!((sim*100.).round());v["question"]=q;results.push(v)}Ok(json!({"query":query,"model":model,"engine":"rust","total":results.len(),"results":results,"indexing":false}))
 }).await.map_err(internal)?
}
