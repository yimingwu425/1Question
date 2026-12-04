//! Immutable saved plans; only UUID entries belong to our count-based retention policy.
use super::*;
use std::{fs, io, path::Path as FsPath, time::SystemTime};

pub(crate) fn entries(dir: &FsPath, folders: bool) -> io::Result<Vec<(SystemTime, PathBuf)>> {
    let mut found = vec![];
    let entries = match fs::read_dir(dir) {
        Ok(v) => v,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(found),
        Err(e) => return Err(e),
    };
    for item in entries {
        let e = item?;
        let p = e.path();
        let ty = match e.file_type() {
            Ok(ty) => ty,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        if (folders && !ty.is_dir())
            || (!folders
                && (!ty.is_file() || p.extension().and_then(|s| s.to_str()) != Some("json")))
        {
            continue;
        }
        let id = if folders {
            p.file_name()
        } else {
            p.file_stem()
        };
        if !id
            .and_then(|s| s.to_str())
            .is_some_and(|s| uuid::Uuid::parse_str(s).is_ok())
        {
            continue;
        }
        match e.metadata() {
            Ok(m) => found.push((m.modified()?, p)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e),
        }
    }
    found.sort_unstable_by(|a, b| b.cmp(a));
    Ok(found)
}
pub(crate) fn trim(
    dir: &FsPath,
    folders: bool,
    max: usize,
    pinned: impl Fn(&FsPath) -> bool,
) -> io::Result<()> {
    let rows = entries(dir, folders)?;
    let mut extra = rows.len().saturating_sub(max);
    for (_, p) in rows.into_iter().rev() {
        if extra == 0 {
            break;
        }
        if pinned(&p) {
            continue;
        }
        let res = if folders {
            fs::remove_dir_all(p)
        } else {
            fs::remove_file(p)
        };
        if let Err(e) = res {
            if e.kind() != io::ErrorKind::NotFound {
                return Err(e);
            }
        }
        extra -= 1;
    }
    Ok(())
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Summary {
    title: String,
    filters: Value,
    paper_type: String,
    mode: String,
    actual_marks: Value,
    target_marks: Value,
    actual_questions: usize,
    created_at: Option<String>,
}
pub async fn list(State(app): State<App>) -> Result<Json<Value>, ApiError> {
    tokio::task::spawn_blocking(move ||{
        let mut out=vec![];
        for (modified,path) in entries(&app.data.join("compositions"),false).map_err(internal)? {
            let file=match fs::File::open(&path){Ok(f)=>f,Err(e) if e.kind()==io::ErrorKind::NotFound=>continue,Err(e)=>return Err(internal(e))};
            let s:Summary=serde_json::from_reader(io::BufReader::new(file)).map_err(internal)?;
            let created=s.created_at.unwrap_or_else(||chrono::DateTime::<chrono::Utc>::from(modified).to_rfc3339());
            out.push(json!({"id":path.file_stem().and_then(|s|s.to_str()),"title":s.title,"subject":s.filters["subject"],"paperType":s.paper_type,"mode":s.mode,"actualMarks":s.actual_marks,"targetMarks":s.target_marks,"questionCount":s.actual_questions,"createdAt":created}));
        }
        out.sort_by_cached_key(|v|std::cmp::Reverse(chrono::DateTime::parse_from_rfc3339(v["createdAt"].as_str().unwrap()).ok()));
        Ok(Json(json!({"compositions":out})))
    }).await.map_err(internal)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trimming_keeps_pinned_and_unmanaged_entries() {
        let d = tempfile::tempdir().unwrap();
        for folders in [true, false] {
            let mut paths = vec![];
            for _ in 0..3 {
                let id = uuid::Uuid::new_v4();
                let path = d.path().join(if folders {
                    id.to_string()
                } else {
                    format!("{id}.json")
                });
                if folders {
                    fs::create_dir(&path).unwrap()
                } else {
                    fs::write(&path, b"{}").unwrap()
                }
                paths.push(path);
            }
            if folders {
                fs::create_dir(d.path().join(format!("{}.backup", uuid::Uuid::new_v4()))).unwrap();
            }
            fs::write(d.path().join("unmanaged.json"), "keep").unwrap();
            trim(d.path(), folders, 1, |p| p == paths[0]).unwrap();
            assert!(paths[0].exists());
            assert!(!paths[1].exists());
            assert!(!paths[2].exists());
            assert!(d.path().join("unmanaged.json").is_file());
        }
    }
}
