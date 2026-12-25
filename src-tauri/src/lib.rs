//! MOMW Tools GUI: a front end for the MOMW Tools Pack.
//! See docs/PLAN.md for the architecture.

mod appupdate;
mod archives;
mod bugreport;
mod commands;
mod configure;
mod domain;
mod downloads;
mod import;
mod install;
mod instance;
mod lists;
mod locations;
mod nexus;
pub mod nxm;
// Its tests run everywhere.
#[cfg(any(test, target_os = "linux"))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod nxm_linux;
#[cfg(any(test, target_os = "macos"))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod nxm_mac;
mod own;
mod pack;
mod play;
pub mod process;
mod runnable;
mod saved;
mod settings;
mod skip;
mod tracker;
mod umo;
mod validate;

use tauri::Manager;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let platform =
                pack::current_platform().map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
            // Local (non-roaming) data: packs are large and machine-specific.
            let data_dir = app.path().app_local_data_dir()?;
            let instances = instance::InstanceStore::load(data_dir.clone())
                .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
            app.manage(commands::Instances::new(instances));
            app.manage(play::Games::default());
            app.manage(appupdate::AppUpdate::default());
            appupdate::clean_up(platform.os);
            app.manage(install::Jobs::load(data_dir.clone()));
            app.manage(locations::LocationStore::load(data_dir.clone(), platform.os));
            app.manage(nexus::Nexus::new(
                Box::new(nexus::key::OsKeyStore::new("com.momwtoolsgui.app")),
                nexus::Servers::default(),
            ));
            app.manage(pack::PackStore::load(data_dir, platform));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_platform,
            commands::get_settings,
            commands::save_settings,
            commands::get_app_info,
            commands::check_app_update,
            commands::skip_app_update,
            commands::install_app_update,
            commands::stop_app_update,
            commands::get_pack_status,
            commands::find_downloaded_pack,
            commands::find_downloaded_openmw,
            commands::get_downloads_dir,
            commands::inspect_pack_archive,
            commands::install_pack_archive,
            commands::cancel_pack_install,
            commands::set_current_pack,
            commands::remove_pack,
            commands::run_pack_smoke_test,
            commands::get_locations,
            commands::get_openmw_download,
            commands::find_games,
            commands::set_morrowind,
            commands::inspect_engine,
            commands::add_engine,
            commands::use_engine,
            commands::forget_engine,
            commands::rename_engine,
            commands::engine_delete_plan,
            commands::delete_engine,
            commands::unused_engines,
            commands::delete_unused_engine,
            commands::import_engine,
            commands::cancel_engine_import,
            commands::nexus_status,
            commands::nexus_sign_in,
            commands::nexus_cancel,
            commands::nexus_use_key,
            commands::nexus_sign_out,
            commands::list_instances,
            commands::check_instance,
            commands::forget_instance,
            commands::delete_plan,
            commands::delete_instance,
            commands::bug_report,
            commands::list_save_copies,
            commands::restore_save_copy,
            commands::check_updates,
            commands::validate_instance,
            commands::get_own,
            commands::add_own,
            commands::save_own,
            commands::remove_own,
            commands::get_mods,
            commands::save_mods,
            commands::get_storage,
            commands::get_shared_downloads,
            commands::share_downloads_now,
            commands::delete_unused_shared,
            commands::get_downloads,
            commands::delete_downloads,
            commands::open_portable,
            commands::inspect_engine_download,
            commands::get_mod_lists,
            commands::count_mods,
            commands::plan_standard,
            commands::create_standard,
            commands::find_umo_cache,
            commands::inspect_import,
            commands::start_import,
            commands::get_install,
            commands::start_install,
            commands::stop_install,
            commands::plan_portable,
            commands::create_portable,
            commands::cancel_portable,
            commands::list_unfinished,
            commands::delete_unfinished,
            commands::get_configure,
            commands::start_configure,
            commands::leave_out_missing,
            commands::restore_settings,
            commands::get_play,
            commands::start_play,
        ])
        .build(tauri::generate_context!())
        .expect("error while running MOMW Tools GUI")
        .run(|app, event| {
            // macOS hands Nexus links to the running app. They go to umo.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = &event {
                let links: Vec<String> =
                    urls.iter().map(|u| u.to_string()).filter(|u| u.starts_with("nxm://")).collect();
                std::thread::spawn(move || {
                    for link in links {
                        let _ = nxm::forward(&link, nxm::UMO);
                    }
                });
            }
            if let tauri::RunEvent::Exit = event {
                app.state::<install::Jobs>().shut_down();
                let restart = app.state::<appupdate::AppUpdate>().restart.lock().unwrap().take();
                if let Some(file) = restart {
                    // macOS opens a new copy of the `.app`; this one is closing.
                    let _ = if cfg!(target_os = "macos") {
                        process::command("/usr/bin/open").arg("-n").arg(file).spawn()
                    } else {
                        process::command(file).spawn()
                    };
                }
            }
        });
}
