use super::*;

pub async fn open(
    State(app): State<App>,
    Path(key): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    if key.len() != 32 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad("无效的导入文件标识"));
    }
    let path = app
        .data
        .join("incoming-qpacks")
        .join(format!("{key}.1qpack"));
    let meta = tokio::fs::symlink_metadata(&path).await.map_err(|_| {
        err(
            StatusCode::NOT_FOUND,
            "打开的文件已失效，请在数据包管理中选择文件",
        )
    })?;
    if !meta.is_file() || !(1..=96 * 1024 * 1024).contains(&meta.len()) {
        return Err(bad("无效的数据包大小"));
    }
    let bytes = tokio::fs::read(path).await.map_err(internal)?;
    Ok((
        [
            ("content-type", "application/octet-stream"),
            ("cache-control", "no-store"),
        ],
        bytes,
    ))
}
