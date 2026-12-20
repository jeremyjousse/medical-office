use serde::Serialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{App, AppHandle, Emitter, Manager, State, Wry};

pub const NATIVE_MENU_ACTION_EVENT: &str = "native-menu-action";

pub const MENU_ID_CHECK_UPDATES: &str = "check_updates";
pub const MENU_ID_IMPORT_DB: &str = "import_db";
pub const MENU_ID_EXPORT_DB: &str = "export_db";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum NativeMenuAction {
    CheckUpdates,
    ImportDb,
    ExportDb,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuLabels {
    pub file: &'static str,
    pub edit: &'static str,
    pub view: &'static str,
    pub window: &'static str,
    pub check_updates: &'static str,
    pub import_db: &'static str,
    pub export_db: &'static str,
}

impl MenuLabels {
    #[must_use]
    pub fn for_locale(locale: &str) -> Self {
        if locale.eq_ignore_ascii_case("fr") {
            Self {
                file: "Fichier",
                edit: "Édition",
                view: "Présentation",
                window: "Fenêtre",
                check_updates: "Rechercher des mises à jour...",
                import_db: "Importer une base SQLite...",
                export_db: "Exporter la base SQLite...",
            }
        } else {
            Self {
                file: "File",
                edit: "Edit",
                view: "View",
                window: "Window",
                check_updates: "Check for Updates...",
                import_db: "Import SQLite DB...",
                export_db: "Export SQLite DB...",
            }
        }
    }
}

#[must_use]
pub fn action_for_menu_id(id: &str) -> Option<NativeMenuAction> {
    match id {
        MENU_ID_CHECK_UPDATES => Some(NativeMenuAction::CheckUpdates),
        MENU_ID_IMPORT_DB => Some(NativeMenuAction::ImportDb),
        MENU_ID_EXPORT_DB => Some(NativeMenuAction::ExportDb),
        _ => None,
    }
}

#[derive(Clone)]
pub struct NativeMenuState {
    check_updates: MenuItem<Wry>,
    import_db: MenuItem<Wry>,
    export_db: MenuItem<Wry>,
    file_menu: Submenu<Wry>,
    edit_menu: Submenu<Wry>,
    view_menu: Submenu<Wry>,
    window_menu: Submenu<Wry>,
}

impl NativeMenuState {
    fn apply(&self, locale: &str, db_initialized: bool) -> tauri::Result<()> {
        let labels = MenuLabels::for_locale(locale);
        self.check_updates.set_text(labels.check_updates)?;
        self.import_db.set_text(labels.import_db)?;
        self.export_db.set_text(labels.export_db)?;
        self.file_menu.set_text(labels.file)?;
        self.edit_menu.set_text(labels.edit)?;
        self.view_menu.set_text(labels.view)?;
        self.window_menu.set_text(labels.window)?;
        self.import_db.set_enabled(db_initialized)?;
        self.export_db.set_enabled(db_initialized)?;
        Ok(())
    }
}

pub fn setup_native_menu(app: &App<Wry>, db_initialized: bool) -> tauri::Result<()> {
    let labels = MenuLabels::for_locale("en");

    let check_updates = MenuItem::with_id(
        app,
        MENU_ID_CHECK_UPDATES,
        labels.check_updates,
        true,
        None::<&str>,
    )?;
    let import_db = MenuItem::with_id(
        app,
        MENU_ID_IMPORT_DB,
        labels.import_db,
        db_initialized,
        None::<&str>,
    )?;
    let export_db = MenuItem::with_id(
        app,
        MENU_ID_EXPORT_DB,
        labels.export_db,
        db_initialized,
        None::<&str>,
    )?;

    let app_menu = Submenu::with_items(
        app,
        app.package_info().name.clone(),
        true,
        &[
            &PredefinedMenuItem::about(app, None, None)?,
            &PredefinedMenuItem::separator(app)?,
            &check_updates,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::services(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::hide(app, None)?,
            &PredefinedMenuItem::hide_others(app, None)?,
            &PredefinedMenuItem::show_all(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::quit(app, None)?,
        ],
    )?;

    let file_menu = Submenu::with_items(
        app,
        labels.file,
        true,
        &[
            &import_db,
            &export_db,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::close_window(app, None)?,
        ],
    )?;

    let edit_menu = Submenu::with_items(
        app,
        labels.edit,
        true,
        &[
            &PredefinedMenuItem::undo(app, None)?,
            &PredefinedMenuItem::redo(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::select_all(app, None)?,
        ],
    )?;

    let view_menu = Submenu::with_items(
        app,
        labels.view,
        true,
        &[&PredefinedMenuItem::fullscreen(app, None)?],
    )?;

    let window_menu = Submenu::with_items(
        app,
        labels.window,
        true,
        &[
            &PredefinedMenuItem::minimize(app, None)?,
            &PredefinedMenuItem::maximize(app, None)?,
        ],
    )?;

    let menu = Menu::with_items(
        app,
        &[&app_menu, &file_menu, &edit_menu, &view_menu, &window_menu],
    )?;
    app.set_menu(menu)?;

    app.manage(NativeMenuState {
        check_updates,
        import_db,
        export_db,
        file_menu,
        edit_menu,
        view_menu,
        window_menu,
    });

    Ok(())
}

pub fn handle_menu_event(app: &AppHandle<Wry>, id: &str) {
    if let Some(action) = action_for_menu_id(id) {
        if let Err(err) = app.emit(NATIVE_MENU_ACTION_EVENT, action) {
            eprintln!("Failed to emit native menu action {action:?}: {err}");
        }
    }
}

#[tauri::command]
pub async fn sync_native_menu(
    app: AppHandle<Wry>,
    menu_state: State<'_, NativeMenuState>,
    locale: String,
    db_initialized: bool,
) -> Result<(), String> {
    let state = menu_state.inner().clone();
    app.run_on_main_thread(move || {
        if let Err(err) = state.apply(&locale, db_initialized) {
            eprintln!("Failed to sync native menu: {err}");
        }
    })
    .map_err(|e| format!("Failed to schedule native menu sync: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_labels_localize_en_and_fr() {
        let en = MenuLabels::for_locale("en");
        assert_eq!(en.file, "File");
        assert_eq!(en.check_updates, "Check for Updates...");
        assert_eq!(en.import_db, "Import SQLite DB...");
        assert_eq!(en.export_db, "Export SQLite DB...");

        let fr = MenuLabels::for_locale("FR");
        assert_eq!(fr.file, "Fichier");
        assert_eq!(fr.edit, "Édition");
        assert_eq!(fr.view, "Présentation");
        assert_eq!(fr.window, "Fenêtre");
        assert_eq!(fr.check_updates, "Rechercher des mises à jour...");
        assert_eq!(fr.import_db, "Importer une base SQLite...");
        assert_eq!(fr.export_db, "Exporter la base SQLite...");

        // Unknown locale falls back to English.
        assert_eq!(MenuLabels::for_locale("de"), en);
    }

    #[test]
    fn maps_known_menu_ids_to_actions() {
        assert_eq!(
            action_for_menu_id(MENU_ID_CHECK_UPDATES),
            Some(NativeMenuAction::CheckUpdates)
        );
        assert_eq!(
            action_for_menu_id(MENU_ID_IMPORT_DB),
            Some(NativeMenuAction::ImportDb)
        );
        assert_eq!(
            action_for_menu_id(MENU_ID_EXPORT_DB),
            Some(NativeMenuAction::ExportDb)
        );
        assert_eq!(action_for_menu_id("unknown"), None);
    }
}
