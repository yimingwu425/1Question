//! Optional, pinned, local-only multilingual MiniLM. Installing the pack never sends student data.
use super::*;
#[cfg(feature = "embedding-worker")]
pub use inference::worker;
#[cfg(not(feature = "embedding-worker"))]
pub fn worker(_: PathBuf) -> ! {
    eprintln!("Rebuild with --features embedding-worker to enable local embeddings");
    std::process::exit(2)
}
#[cfg(feature = "embedding-worker")]
mod inference {
    use super::*;
    use ort::{session::Session, value::Tensor};
    use std::{fs, path::Path as FsPath};
    use tokenizers::{Tokenizer, TruncationParams};
    const MODEL_SHA: &str = "66fc00f5f29afcaff34092e1bdd20008ca3918265a82fb9695a551e510cc4ebc";
    const TOKENIZER_SHA: &str = "b60b6b43406a48bf3638526314f3d232d97058bc93472ff2de930d43686fa441";
    const ORT_SHA: &str = "637c0aed2688fe886ea69adbb260bbad8af9bdd40ea45b879f692d0bd0c1e459";
    struct Engine {
        session: Session,
        tokenizer: Tokenizer,
    }
    use std::io::{BufRead, Write};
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
            let mut inputs =
                ort::inputs!["input_ids"=>tensor(ids)?,"attention_mask"=>tensor(mask)?];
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
}
pub fn init(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS local_embeddings(question_id TEXT NOT NULL REFERENCES questions(id) ON DELETE CASCADE,model TEXT NOT NULL,dimensions INTEGER NOT NULL,vector BLOB NOT NULL,PRIMARY KEY(question_id,model));
 CREATE TRIGGER IF NOT EXISTS local_embedding_dirty AFTER UPDATE OF data ON questions WHEN json_extract(old.data,'$.title') IS NOT json_extract(new.data,'$.title') OR json_extract(old.data,'$.text') IS NOT json_extract(new.data,'$.text') OR json_extract(old.data,'$.topics') IS NOT json_extract(new.data,'$.topics') OR json_extract(old.data,'$.legacy_metadata.tags') IS NOT json_extract(new.data,'$.legacy_metadata.tags') BEGIN DELETE FROM local_embeddings WHERE question_id=old.id; END;")
}
