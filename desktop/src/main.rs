#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod incoming_pack;
mod runtime;
struct Inbox(PathBuf, url::Url);
use std::{path::PathBuf, sync::Mutex};
use tauri::Manager;

fn main() {
    let app = tauri::Builder::default()
        .setup(|app| {
            let dev_root = if cfg!(debug_assertions) {
                std::env::var_os("STUDY_ROOT")
                    .map(PathBuf::from)
                    .or_else(|| {
                        std::env::current_exe().ok().and_then(|exe| {
                            exe.ancestors()
                                .find(|p| {
                                    p.join("web/dist/index.html").is_file()
                                        && p.join("server/target/debug/onequestion-core").is_file()
                                })
                                .map(|p| p.to_path_buf())
                        })
                    })
            } else {
                None
            };
            let development_layout = dev_root.is_some();
            let (root, binary) = if let Some(root) = dev_root {
                let binary = root.join("server/target/debug").join(if cfg!(windows) {
                    "onequestion-core.exe"
                } else {
                    "onequestion-core"
                });
                (root, binary)
            } else {
                let root = app.path().resource_dir()?.join("runtime");
                let binary = root.join("bin").join(if cfg!(windows) {
                    "onequestion-core.exe"
                } else {
                    "onequestion-core"
                });
                (root, binary)
            };
            let data = std::env::var_os("STUDY_DATA_DIR")
                .map(PathBuf::from)
                .unwrap_or(if development_layout {
                    root.join("data")
                } else {
                    app.path().app_data_dir()?
                });
            let (core, address) = runtime::Core::start(&binary, &root, &data)?;
            app.manage(Mutex::new(Some(core)));
            let url = url::Url::parse(&address)?;
            let expected_origin = url.origin();
            app.manage(Inbox(data, url.clone()));
            let initial = std::env::args_os()
                .skip(1)
                .map(PathBuf::from)
                .find_map(|path| incoming_pack::stage(&app.state::<Inbox>().0, &path).ok())
                .map_or_else(|| url.clone(), |key| inbox_url(&url, &key));
            tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::External(initial))
                .title("1Question")
                .inner_size(1280.0, 860.0)
                .min_inner_size(900.0, 600.0)
                // This web UI has no Tauri IPC grants and cannot navigate to another origin.
                .on_navigation(move |url| url.origin() == expected_origin)
                .build()?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("Could not start 1Question desktop; inspect core.log in the app data directory");
    app.run(|handle, event| {
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Opened { ref urls, .. } = event {
            if let (Some(inbox), Some(window)) = (
                handle.try_state::<Inbox>(),
                handle.get_webview_window("main"),
            ) {
                if let Some(key) = urls
                    .iter()
                    .filter_map(|url| url.to_file_path().ok())
                    .find_map(|path| incoming_pack::stage(&inbox.0, &path).ok())
                {
                    let _ = window.navigate(inbox_url(&inbox.1, &key));
                    let _ = window.set_focus();
                }
            }
        }
        if matches!(event, tauri::RunEvent::Exit) {
            if let Some(core) = handle.try_state::<Mutex<Option<runtime::Core>>>() {
                if let Ok(mut core) = core.lock() {
                    core.take();
                }
            }
        }
    });
}

fn inbox_url(base: &url::Url, key: &str) -> url::Url {
    let mut url = base.clone();
    url.query_pairs_mut().append_pair("open_qpack", key);
    url.set_fragment(Some("/packs"));
    url
}
