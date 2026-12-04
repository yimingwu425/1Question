#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod incoming_pack;
mod runtime;
struct Inbox(PathBuf, url::Url);
use std::{path::PathBuf, sync::Mutex};
use tauri::Manager;

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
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
    let url = url::Url::parse(&address)?;
    let expected_origin = url.origin();
    app.manage(Inbox(data, url.clone()));
    let initial = std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .find_map(|path| incoming_pack::stage(&app.state::<Inbox>().0, &path).ok())
        .and_then(|key| inbox_url(&url, &key))
        .unwrap_or_else(|| url.clone());
    let builder = tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::External(initial))
        .title("1Question")
        .inner_size(1280.0, 860.0)
        .min_inner_size(900.0, 600.0)
        .disable_drag_drop_handler()
        // This web UI has no Tauri IPC grants and cannot navigate to another origin.
        .on_navigation(move |url| navigation_allowed(&expected_origin, url));
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true);
    builder.build()?;
    // Until all fallible setup completes, Core's Drop reaps the sidecar on error.
    app.manage(Mutex::new(Some(core)));
    Ok(())
}

fn startup_failure(error: impl std::fmt::Display) -> ! {
    let message = format!(
        "1Question 桌面启动失败：{error}。\n请查看应用数据目录中的 core.log 获取详细日志。"
    );
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("/usr/bin/osascript")
            .args([
                "-e",
                "on run argv\ndisplay alert \"1Question\" message (item 1 of argv) as critical\nend run",
                &message,
            ])
            .status();
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.MessageBox]::Show($env:ONEQUESTION_ERR, '1Question', 'OK', 'Error') | Out-Null",
            ])
            .env("ONEQUESTION_ERR", &message)
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
    eprintln!("1Question desktop startup failed: {error}. See core.log in the app data directory for sidecar details.");
    std::process::exit(1);
}

fn main() {
    let app = tauri::Builder::default()
        .setup(|app| {
            if let Err(error) = setup(app) {
                startup_failure(error);
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .unwrap_or_else(|error| startup_failure(error));
    app.run(|handle, event| {
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Opened { ref urls, .. } = event {
            if let (Some(inbox), Some(window)) = (
                handle.try_state::<Inbox>(),
                handle.get_webview_window("main"),
            ) {
                if let Some(target) = urls
                    .iter()
                    .filter_map(|url| url.to_file_path().ok())
                    .find_map(|path| incoming_pack::stage(&inbox.0, &path).ok())
                    .and_then(|key| inbox_url(&inbox.1, &key))
                {
                    let _ = window.navigate(target);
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

fn navigation_allowed(expected: &url::Origin, target: &url::Url) -> bool {
    target.scheme() == "http" && target.origin() == *expected
}

fn inbox_url(base: &url::Url, key: &str) -> Option<url::Url> {
    if !incoming_pack::valid_key(key) {
        return None;
    }
    let mut url = base.clone();
    url.query_pairs_mut().append_pair("open_qpack", key);
    url.set_fragment(Some("/packs"));
    Some(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staged_link_opens_packs_on_the_original_origin() {
        let base = url::Url::parse("http://127.0.0.1:54321/").unwrap();
        let key = "0123456789abcdef0123456789abcdef";
        let link = inbox_url(&base, key).unwrap();
        assert_eq!(link.as_str(), format!("{base}?open_qpack={key}#/packs"));
        assert!(navigation_allowed(&base.origin(), &link));
        assert!(inbox_url(&base, "../invalid").is_none());
    }

    #[test]
    fn navigation_rejects_different_scheme_host_port_or_non_web_url() {
        let origin = url::Url::parse("http://127.0.0.1:54321/").unwrap().origin();
        for target in [
            "https://127.0.0.1:54321/",
            "http://localhost:54321/",
            "http://127.0.0.1:8080/",
            "file:///tmp/index.html",
            "blob:http://127.0.0.1:54321/id",
        ] {
            assert!(
                !navigation_allowed(&origin, &url::Url::parse(target).unwrap()),
                "{target}"
            );
        }
    }
}
