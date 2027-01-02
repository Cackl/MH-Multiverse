mod calligraphy;
mod config;
mod events;
mod game_data;
mod jarvis;
mod ini;
mod launcher;
mod server;
mod store;
mod tuning;
mod updater;
mod versions;
mod patches;
mod accounts;
mod paths;
mod app_update;
mod overlay;
mod profile_import;
mod pak_manifest;
#[cfg(test)]
mod test_helpers;
#[cfg(test)]
#[path = "../../tests/rust/test_stock_patterns.rs"]
mod stock_patterns;

pub use config::*;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_window_state::{AppHandleExt, StateFlags, WindowExt};
use server::{ServerProcess, ServerState};

/// Restore size, position and maximised state of window
const WINDOW_STATE_FLAGS: StateFlags = StateFlags::from_bits_truncate(
    StateFlags::SIZE.bits()
        | StateFlags::POSITION.bits()
        | StateFlags::MAXIMIZED.bits()
);

/// Kills the server child, saves window state and exits. Shared by the window
/// close hook and the app self-updater.
pub(crate) fn shutdown(app: &AppHandle) {
    let state = app.state::<ServerState>();
    if let Ok(mut proc) = state.0.lock() {
        server::kill_child(&mut proc);
    }
    let _ = app.save_window_state(WINDOW_STATE_FLAGS);
    app.exit(0);
}

static CLOSE_REQUESTS: AtomicU64 = AtomicU64::new(0);
static CLOSE_ACKED: AtomicU64 = AtomicU64::new(0);

/// Hands the close to the window, which checks for unsaved edits and a running
/// update, then calls `exit_app`. If the window doesn't answer within 3 s it is
/// hung, so the server is stopped gracefully and the app exits from here.
// The fallback drops unsaved edits, the hung window couldn't save them anyway.
fn request_close(app: &AppHandle) {
    let id = CLOSE_REQUESTS.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = app.emit("close-requested", id);
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(3));
        if CLOSE_ACKED.load(Ordering::SeqCst) < id && !updater::update_running() {
            server::exit_gracefully(&app);
        }
    });
}

/// The clipboard's text, read only when the user clicks the paste icon in Add Server's Host field.
/// Capped at 2048 characters, more than any host or server link needs.
#[tauri::command]
fn read_clipboard_text() -> Result<String, String> {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    const MAX_CHARS: usize = 2048;
    unsafe {
        OpenClipboard(None).map_err(|_| "The clipboard is in use by another app. Try again.".to_string())?;
        let text = (|| {
            let Ok(handle) = GetClipboardData(CF_UNICODETEXT) else { return String::new() };
            let mem = HGLOBAL(handle.0);
            let ptr = GlobalLock(mem) as *const u16;
            if ptr.is_null() {
                return String::new();
            }
            let units = std::slice::from_raw_parts(ptr, (GlobalSize(mem) / 2).min(MAX_CHARS));
            let end = units.iter().position(|&c| c == 0).unwrap_or(units.len());
            let text = String::from_utf16_lossy(&units[..end]);
            let _ = GlobalUnlock(mem);
            text
        })();
        let _ = CloseClipboard();
        Ok(text)
    }
}

/// The window received close request `id`.
#[tauri::command]
fn close_ack(id: u64) {
    CLOSE_ACKED.fetch_max(id, Ordering::SeqCst);
}

/// Stops the server gracefully, then exits. Called by the window once it agreed to close.
#[tauri::command]
fn exit_app(app: AppHandle) -> Result<(), String> {
    if updater::update_running() {
        return Err("Wait for the update to finish".into());
    }
    std::thread::spawn(move || server::exit_gracefully(&app));
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
/// Turns off Edge's reload/find/print hotkeys, its right-click menu and its form autofill.
unsafe fn disable_browser_defaults(
    controller: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller,
) -> windows::core::Result<()> {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2Settings3, ICoreWebView2Settings4,
    };
    use windows::core::Interface;
    let settings = controller.CoreWebView2()?.Settings()?;
    settings.SetAreDefaultContextMenusEnabled(false)?;
    settings.cast::<ICoreWebView2Settings3>()?.SetAreBrowserAcceleratorKeysEnabled(false)?;
    settings.cast::<ICoreWebView2Settings4>()?.SetIsGeneralAutofillEnabled(false)?;
    Ok(())
}

pub fn run() {
    tauri::Builder::default()
        .manage(ServerState(Arc::new(Mutex::new(ServerProcess::empty()))))
        .manage(server::PlayerState::empty())
        .manage(server::DbPath::empty())
        .manage(calligraphy::CatalogueState(Mutex::new(None)))
        .manage(store::DisplayNameState::new())
        .manage(launcher::GameProcessState::new())
        .manage(launcher::LaunchedGame::default())
        .setup(|app| {
            app.handle().plugin(tauri_plugin_dialog::init())?;
            app.handle().plugin(tauri_plugin_opener::init())?;
            app.handle().plugin(tauri_plugin_window_state::Builder::default().build())?;
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.restore_state(WINDOW_STATE_FLAGS);
                let _ = window.with_webview(|wv| unsafe {
                    let _ = disable_browser_defaults(&wv.controller());
                });
            }
            std::thread::spawn(app_update::cleanup_leftovers);
            let handle = app.handle().clone();
            std::thread::spawn(move || launcher::scrub_launch_logs_for(&handle));
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                request_close(window.app_handle());
            }
        })
        .invoke_handler(tauri::generate_handler![
            close_ack,
            read_clipboard_text,
            exit_app,
            config::get_config,
            config::take_config_notice,
            config::cmd_save_config,
            config::upsert_server,
            config::delete_server,
            config::set_active_server,
            config::set_game_exe,
            config::set_server_exe,
            ini::uses_json_persistence,
            config::set_theme,
            config::set_text_size,
            config::set_launch_options,
            config::set_shutdown_config,
            config::set_backup_targets,
            config::set_keep_auto_backups,
            config::activate_linked,
            config::upsert_linked,
            config::delete_linked,
            versions::detect_server_version,
            versions::detect_client_version,
            game_data::get_client_dir,
            game_data::missing_game_data,
            game_data::changed_game_data,
            game_data::copy_game_data,
            jarvis::jarvis_status,
            jarvis::remove_jarvis,
            jarvis::check_game_files,
            jarvis::trust_game_files,
            jarvis::list_patch_paks,
            pak_manifest::check_pak_manifest,
            pak_manifest::download_manifest_pak,
            pak_manifest::check_server_files,
            jarvis::add_patch_pak,
            config::set_console_presets,
            config::set_advanced_data,
            config::set_apache_auto_start,
            launcher::launch_game,
            launcher::game_is_running,
            launcher::normalize_host,
            server::start_server,
            server::stop_server,
            server::start_apache,
            server::stop_apache,
            server::send_command,
            server::server_is_running,
            server::apache_is_running,
            server::get_players,
            ini::read_config,
            ini::write_config,
            ini::get_config_dir,
            tuning::scan_tuning_files,
            tuning::read_tuning_file,
            tuning::write_tuning_file,
            tuning::create_tuning_file,
            tuning::get_live_tuning_dir,
            tuning::toggle_tuning_file,
            tuning::read_global_tuning,
            updater::check_update_available,
            updater::run_update,
            updater::cancel_update,
            updater::install_server,
            app_update::check_server_release,
            updater::create_backup,
            updater::list_backups,
            updater::restore_backup,
            updater::delete_backup,
            updater::put_back_edits,
            updater::get_backups_dir,
            app_update::check_app_update,
            app_update::check_overlay_update,
            app_update::check_jarvis_release,
            app_update::install_jarvis_release,
            app_update::install_app_update,
            calligraphy::search_prototypes,
            calligraphy::name_patch_targets,
            store::get_mtxstore_dir,
            store::list_catalog_files,
            store::list_off_catalog_files,
            store::set_catalog_file_enabled,
            store::create_catalog_file,
            store::load_catalog_entries,
            store::save_catalog_entry,
            store::delete_catalog_entry,
            store::apply_store_changes,
            store::load_store_state,
            store::get_next_sku_id,
            store::resolve_display_name,
            store::generate_bundle_html,
            store::save_thumbnail,
            store::apache_bundles_found,
            patches::scan_patch_files,
            patches::patch_manager_enabled,
            patches::load_patch_file,
            patches::save_patch_file,
            patches::create_patch_file,
            patches::set_patch_file_enabled,
            patches::get_patches_dir,
            events::load_events,
            events::load_event_schedule,
            events::save_events_override,
            events::save_schedule_override,
            events::save_event_bundle,
            events::load_stock_events,
            events::reset_events_override,
            events::reset_schedule_override,
            events::merge_events_override,
            events::merge_schedule_override,
            accounts::parse_import_json,
            accounts::scan_download_backups,
            accounts::list_accounts_for_import,
            accounts::blocked_player_names,
            accounts::account_exists,
            accounts::account_password_matches,
            accounts::import_account,
            accounts::restore_json_account,
            overlay::overlay_status,
            overlay::overlay_set_dir,
            overlay::overlay_trust,
            overlay::overlay_untrust,
            overlay::overlay_set_auto_inject,
            overlay::overlay_inject_now,
            overlay::overlay_set_omega_gear,
            overlay::overlay_get_flags,
            overlay::overlay_set_flag,
            profile_import::preview_profile_import,
            profile_import::import_profiles,
            profile_import::detect_profile_sources,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}