#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bing;
mod osc;
mod services;
mod vrchat;

use tauri::Manager;
use tauri_plugin_updater::UpdaterExt;

fn update_distance(
    installed: &semver::Version,
    previous: Option<&str>,
    latest: &str,
) -> &'static str {
    match (
        previous.and_then(|v| v.parse::<semver::Version>().ok()),
        latest.parse::<semver::Version>(),
    ) {
        (Some(previous), Ok(latest)) if previous < latest => {
            if installed < &previous {
                "multiple"
            } else {
                "one"
            }
        }
        _ => "available",
    }
}

#[tauri::command]
async fn update_on_startup(
    app: tauri::AppHandle,
    on_status: tauri::ipc::Channel<(String, &'static str)>,
) -> tauri_plugin_updater::Result<()> {
    let installed = &app.package_info().version;
    let report = |state| on_status.send((installed.to_string(), state));
    if tauri::is_dev() {
        report("unchecked")?;
        return Ok(());
    }
    report("checking")?;
    let updater = app
        .updater_builder()
        .timeout(std::time::Duration::from_secs(5))
        .build()?;
    if let Some(mut update) = updater.check().await? {
        report(update_distance(
            installed,
            update.raw_json["previousVersion"].as_str(),
            &update.version,
        ))?;
        update.timeout = Some(std::time::Duration::from_secs(120));
        update.download_and_install(|_, _| {}, || {}).await?;
    } else {
        report("current")?;
    }
    Ok(())
}

#[cfg(test)]
mod update_tests {
    use super::*;

    #[test]
    fn distance_counts_published_releases_across_version_jumps() {
        let installed = "1.0.9".parse().unwrap();
        for (previous, expected) in [
            (Some("1.0.9"), "one"),
            (Some("1.0.10"), "multiple"),
            (Some("1.0.8"), "one"),
            (None, "available"),
            (Some("broken"), "available"),
            (Some("2.0.0"), "available"),
        ] {
            assert_eq!(update_distance(&installed, previous, "2.0.0"), expected);
        }
    }
}

#[tauri::command]
fn send_chatbox(
    translation: String,
    original: String,
    include_original: bool,
) -> Result<String, String> {
    osc::send_to(
        std::net::SocketAddrV4::new(std::net::Ipv4Addr::LOCALHOST, vrchat::OSC_PORT),
        &translation,
        &original,
        include_original,
    )
}

#[tauri::command]
fn set_typing(typing: bool) -> Result<(), String> {
    osc::send_typing(
        std::net::SocketAddrV4::new(std::net::Ipv4Addr::LOCALHOST, vrchat::OSC_PORT),
        typing,
    )
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            app.manage(services::ServiceState::new(app.path().app_data_dir()?));
            app.manage(bing::SpeechState::default());
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Destroyed) {
                window.app_handle().exit(0);
            }
        })
        .invoke_handler(tauri::generate_handler![
            update_on_startup,
            bing::open_bing,
            bing::read_bing,
            bing::close_bing,
            bing::list_microphones,
            services::load_service_settings,
            services::save_service_settings,
            services::translate,
            send_chatbox,
            set_typing,
            vrchat::osc_status
        ])
        .run(tauri::generate_context!())
        .expect("VRCNT-Lite could not start");
}
