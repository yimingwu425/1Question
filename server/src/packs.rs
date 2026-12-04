//! Static pack data is loaded once per process. A per-user data/packs entry overrides a bundled pack.
use super::*;
use std::{
    collections::BTreeMap,
    fs,
    path::Path as FsPath,
    sync::{OnceLock, RwLock},
};
pub struct Pack {
    pub manifest: Value,
    pub filename_re: Option<regex::Regex>,
    pub rules: Value,
    pub syllabus: Value,
    pub dir: PathBuf,
}
type Store = BTreeMap<String, Arc<Pack>>;
static REG: OnceLock<RwLock<Arc<Store>>> = OnceLock::new();
fn read(p: PathBuf) -> Result<Value, String> {
    if fs::metadata(&p).map_err(|e| e.to_string())?.len() > 20_000_000 {
        return Err(format!("Pack JSON too large: {}", p.display()));
    }
    serde_json::from_slice(&fs::read(&p).map_err(|e| e.to_string())?)
        .map_err(|e| format!("{}: {e}", p.display()))
}
fn scan(dir: &FsPath, out: &mut Store) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let dir = entry.map_err(|e| e.to_string())?.path();
        if !dir.is_dir() {
            continue;
        }
        let code = dir.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if code.len() != 4 || !code.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        out.insert(code.to_owned(), Arc::new(load(code, &dir)?));
    }
    Ok(())
}
pub fn load(code: &str, dir: &FsPath) -> Result<Pack, String> {
    let m = read(dir.join("manifest.json"))?;
    let rules = read(dir.join("composer_rules.json"))?;
    let syllabus = read(dir.join("syllabus.json"))?;
    if m["id"] != code
        || m["version"] != 1
        || m["nameCn"].as_str().is_none_or(str::is_empty)
        || !syllabus["points"].is_object()
        || !syllabus["chapters"].is_object()
    {
        return Err(format!("Invalid pack {code}"));
    }
    let papers = m["papers"]
        .as_object()
        .filter(|p| !p.is_empty())
        .ok_or("Missing paper types")?;
    for (k, v) in papers {
        if k.len() > 32
            || !k.bytes().all(|b| b.is_ascii_alphanumeric())
            || rules[k].is_null()
            || v["durationMinutes"]
                .as_u64()
                .is_none_or(|v| !(1..=600).contains(&v))
            || v["targetMarks"]
                .as_u64()
                .is_none_or(|v| !(1..=500).contains(&v))
        {
            return Err(format!("Invalid {code}/{k} paper rule"));
        }
    }
    let pdf_path = dir.join("syllabus.pdf");
    if pdf_path.exists() {
        let pdf = fs::read(pdf_path).map_err(|e| e.to_string())?;
        if !pdf.starts_with(b"%PDF-")
            || syllabus["sourceSha256"] != format!("{:x}", Sha256::digest(&pdf))
        {
            return Err(format!("Syllabus digest mismatch: {code}"));
        }
    }
    for (id, p) in syllabus["points"].as_object().unwrap() {
        if id.is_empty()
            || !p.is_object()
            || p["syllabusRef"].as_str().is_none_or(str::is_empty)
            || p["en"].as_str().is_none_or(str::is_empty)
        {
            return Err(format!("Invalid syllabus point: {code}/{id}"));
        }
    }
    let filename_re = m
        .get("filenameRegex")
        .map(|v| {
            let re = regex::Regex::new(&format!(
                r"\A(?:{})\z",
                v.as_str().ok_or("Invalid filenameRegex")?
            ))
            .map_err(|e| e.to_string())?;
            if !(6..=7).contains(&re.captures_len()) {
                return Err(format!("Expected five or six filename captures: {code}"));
            }
            Ok(re)
        })
        .transpose()?;
    Ok(Pack {
        filename_re,
        manifest: m,
        rules,
        syllabus,
        dir: dir.into(),
    })
}
fn bundled() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/packs")
}
pub fn start(root: &FsPath, data: &FsPath) -> Result<(), String> {
    let shipped = root.join("server/assets/packs");
    let mut s = Store::new();
    let shipped = if shipped.is_dir() { shipped } else { bundled() };
    scan(&shipped, &mut s)?;
    let user = data.join("packs");
    fs::create_dir_all(&user).map_err(|e| e.to_string())?;
    scan(&user, &mut s)?;
    if s.is_empty() {
        return Err("No subject packs installed".into());
    }
    REG.set(RwLock::new(Arc::new(s)))
        .map_err(|_| "Subject registry already loaded".to_owned())
}

fn registry() -> &'static RwLock<Arc<Store>> {
    REG.get_or_init(|| {
        let mut s = Store::new();
        scan(&bundled(), &mut s).expect("valid bundled subject packs");
        RwLock::new(Arc::new(s))
    })
}
pub fn all() -> Arc<Store> {
    registry().read().unwrap().clone()
}
pub fn get(id: &str) -> Option<Arc<Pack>> {
    all().get(id).cloned()
}
pub fn activate(code: String, pack: Pack) {
    let mut guard = registry().write().unwrap();
    Arc::make_mut(&mut guard).insert(code, Arc::new(pack));
}
pub fn default_code() -> String {
    let all = all();
    all.iter()
        .find(|(_, p)| p.manifest["default"] == true)
        .map(|(k, _)| k)
        .or_else(|| all.keys().next())
        .expect("subject packs")
        .clone()
}
pub fn catalog() -> Value {
    json!({"subjects":all().values().map(|p|{let mut v=p.manifest.clone();v["paperRules"]=p.rules.clone();v}).collect::<Vec<_>>()})
}
pub async fn subjects() -> Json<Value> {
    Json(catalog())
}
pub fn seed(db: &Connection) -> rusqlite::Result<()> {
    let tx = db.unchecked_transaction()?;
    for (code, pack) in all().iter() {
        seed_subject(&tx, code, pack, false)?;
    }
    tx.commit()
}

pub fn seed_subject(
    db: &Connection,
    code: &str,
    pack: &Pack,
    replace: bool,
) -> rusqlite::Result<()> {
    if replace {
        db.execute("DELETE FROM syllabus_points WHERE subject=?1", [code])?;
    }
    for (id, v) in pack.syllabus["points"].as_object().unwrap() {
        let reference = v["syllabusRef"].as_str().unwrap_or("");
        let ch = reference.split('.').next().unwrap_or("");
        let row = json!({"tag_id":id,"syllabus_ref":reference,"topic":pack.syllabus["chaptersEn"][ch],"topic_cn":pack.syllabus["chapters"][ch],"knowledge_point_cn":v["cn"],"knowledge_point_en":v["en"],"syllabus_page":v["page"]});
        db.execute(
            "INSERT INTO syllabus_points VALUES(?1,?2,?3) ON CONFLICT(subject,tag_id) DO UPDATE SET data=json_set(syllabus_points.data,'$.topic',json_extract(excluded.data,'$.topic')) WHERE json_type(excluded.data,'$.topic')='text' AND (json_extract(syllabus_points.data,'$.topic') IS NULL OR json_extract(syllabus_points.data,'$.topic')=json_extract(syllabus_points.data,'$.topic_cn'))",
            params![code, id, row.to_string()],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled_chapters_have_separate_bilingual_titles() {
        for subject in ["9701", "9702", "9708", "9709"] {
            let pack = load(subject, &bundled().join(subject)).unwrap();
            for (chapter, cn) in pack.syllabus["chapters"].as_object().unwrap() {
                let en = pack.syllabus["chaptersEn"][chapter].as_str().unwrap();
                assert!(en.chars().any(|c| c.is_ascii_alphabetic()));
                assert_ne!(cn, en);
            }
        }
    }
}
