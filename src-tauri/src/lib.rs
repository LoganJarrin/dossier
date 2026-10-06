mod bindings;
mod core;
mod modules;

use tauri::Manager;

use crate::core::{db::Db, AppState};
use crate::modules::{agents, ambient, backup, connector, integrations, storage, study, workouts};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let specta = bindings::builder();
    let invoke_handler = specta.invoke_handler();
    let mut builder = tauri::Builder::default();

    #[cfg(desktop)]
    {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            ambient::show_main(app);
        }));
        builder = builder.plugin(tauri_plugin_global_shortcut::Builder::new().build());
    }
    #[cfg(target_os = "macos")]
    {
        builder = builder.plugin(tauri_nspanel::init());
    }

    builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_denylist(&[ambient::NOTCH_LABEL, ambient::CAPTURE_LABEL])
                .build(),
        )
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            // Before anything derives a path or keychain service from it.
            core::app_id::set(&app.config().identifier);
            // First: emitting a typed event panics until its type is mounted.
            specta.mount_events(app);
            // Built here, not from config, so links that open a new window go to the browser.
            core::main_window::build(app)?;
            let dir = app.path().app_data_dir()?;
            core::personal::init(&dir);
            // backup: a restore staged before the last relaunch is swapped in before the DB opens.
            if let Err(e) = backup::apply_pending_restore(&dir) {
                log::warn!("backup: restore not applied: {e}");
            }
            let db = Db::open(&dir.join("dossier.sqlite3"))?;
            db.migrate(modules::MIGRATIONS)?;
            db.with(|c| connector::watch::install(c))?;
            workouts::setup(&db)?;
            app.manage(AppState { db: db.clone() });
            // module setup hooks (background workers) go here
            integrations::setup(app.handle());
            study::setup(app.handle(), &db)?;
            agents::setup(app.handle(), db.clone())?;
            backup::setup(app.handle(), db.clone(), dir.clone());
            storage::setup(app.handle(), db.clone());
            connector::engine::start(app.handle().clone(), db.clone());
            // Menu bar, notch box and quick capture are extras: a failure is
            // logged and the main window still opens.
            if let Err(e) = ambient::setup(app.handle(), db) {
                log::warn!("ambient: setup failed: {e}");
            }
            Ok(())
        })
        .on_window_event(ambient::on_window_event)
        .invoke_handler(invoke_handler)
        .build(tauri::generate_context!())
        .expect("error while building Dossier")
        .run(|app, event| {
            ambient::on_run_event(app, &event);
            if let tauri::RunEvent::Exit = event {
                agents::shutdown(app);
            }
        });
}
