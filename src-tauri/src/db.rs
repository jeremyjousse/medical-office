use crate::models::{now_rails_timestamp, Office, User, OFFICE_BY_ID_SQL};
use crate::seed::{COUNTRIES_SEED, SCHEMA_SQL};
use serde::{Deserialize, Serialize};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{Row, SqlitePool};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::async_runtime::RwLock;

pub const REQUIRED_TABLES: &[&str] = &[
    "users",
    "offices",
    "countries",
    "patients",
    "practitioners",
    "medical_treatment_types",
    "medical_treatments",
    "payments",
    "payment_bank_checks",
    "bank_accounts",
    "bank_deposits",
    "document_scans",
];

const DB_FILENAME: &str = "database.sqlite3";
const SETTINGS_FILENAME: &str = "settings.json";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Settings {
    pub db_path: String,
    pub active_user_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DbStatus {
    pub initialized: bool,
    pub db_path: Option<String>,
    pub active_user: Option<User>,
    pub office: Option<Office>,
    pub users_count: i64,
    pub needs_office_setup: bool,
}

pub struct AppState {
    pub app_data_dir: PathBuf,
    pub pool: RwLock<Option<SqlitePool>>,
    pub active_user_id: RwLock<Option<i64>>,
}

impl AppState {
    #[must_use]
    pub fn new(app_data_dir: PathBuf) -> Self {
        Self {
            app_data_dir,
            pool: RwLock::new(None),
            active_user_id: RwLock::new(None),
        }
    }

    #[must_use]
    pub fn db_file_path(&self) -> PathBuf {
        self.app_data_dir.join(DB_FILENAME)
    }

    #[must_use]
    pub fn settings_file_path(&self) -> PathBuf {
        self.app_data_dir.join(SETTINGS_FILENAME)
    }

    pub async fn init_from_saved_settings(&self) -> Result<DbStatus, String> {
        let settings_path = self.settings_file_path();
        let maybe_settings =
            tauri::async_runtime::spawn_blocking(move || -> Result<Option<Settings>, String> {
                if !settings_path.exists() {
                    return Ok(None);
                }
                let raw = fs::read_to_string(&settings_path)
                    .map_err(|e| format!("Failed to read settings: {e}"))?;
                let settings: Settings = serde_json::from_str(&raw)
                    .map_err(|e| format!("Failed to parse settings: {e}"))?;
                let db_path = PathBuf::from(&settings.db_path);
                if !db_path.exists() {
                    return Ok(None);
                }
                Ok(Some(settings))
            })
            .await
            .map_err(|e| format!("Failed to load settings task: {e}"))??;

        let Some(settings) = maybe_settings else {
            return Ok(uninitialized_status());
        };

        let db_path = PathBuf::from(&settings.db_path);
        self.open_existing_db(&db_path, settings.active_user_id)
            .await
    }

    pub async fn import_sqlite_db(&self, source_path: &Path) -> Result<DbStatus, String> {
        let source_owned = source_path.to_path_buf();
        let exists = tauri::async_runtime::spawn_blocking(move || {
            source_owned.exists() && source_owned.is_file()
        })
        .await
        .map_err(|e| format!("Failed to inspect source database: {e}"))?;
        if !exists {
            return Err("Selected database file does not exist.".to_string());
        }

        validate_sqlite_schema(source_path).await?;

        let target_path = self.db_file_path();
        if source_path == target_path {
            let app_data_dir = self.app_data_dir.clone();
            tauri::async_runtime::spawn_blocking(move || {
                fs::create_dir_all(&app_data_dir)
                    .map_err(|e| format!("Failed to create app data directory: {e}"))
            })
            .await
            .map_err(|e| format!("Failed to prepare app data directory: {e}"))??;
            return self.open_existing_db(&target_path, None).await;
        }

        self.close_pool().await;

        let app_data_dir = self.app_data_dir.clone();
        let src_copy = source_path.to_path_buf();
        let target_copy = target_path.clone();
        tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
            fs::create_dir_all(&app_data_dir)
                .map_err(|e| format!("Failed to create app data directory: {e}"))?;
            remove_sqlite_sidecars(&target_copy);
            fs::copy(&src_copy, &target_copy)
                .map_err(|e| format!("Failed to copy SQLite database: {e}"))?;
            Ok(())
        })
        .await
        .map_err(|e| format!("Failed to copy SQLite database task: {e}"))??;

        self.open_existing_db(&target_path, None).await
    }

    pub async fn create_empty_db(&self) -> Result<DbStatus, String> {
        let target_path = self.db_file_path();
        self.close_pool().await;

        let app_data_dir = self.app_data_dir.clone();
        let target_copy = target_path.clone();
        tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
            fs::create_dir_all(&app_data_dir)
                .map_err(|e| format!("Failed to create app data directory: {e}"))?;
            remove_sqlite_sidecars(&target_copy);
            if target_copy.exists() {
                fs::remove_file(&target_copy)
                    .map_err(|e| format!("Failed to replace existing database: {e}"))?;
            }
            Ok(())
        })
        .await
        .map_err(|e| format!("Failed to prepare database directory: {e}"))??;

        let opts = SqliteConnectOptions::new()
            .filename(&target_path)
            .create_if_missing(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect_with(opts)
            .await
            .map_err(|e| format!("Failed to create SQLite database: {e}"))?;

        initialize_empty_schema_and_seed(&pool).await?;

        let status = self.finalize_open(pool, &target_path, None).await?;
        Ok(status)
    }

    pub async fn export_sqlite_db(&self, dest_path: &Path) -> Result<(), String> {
        let pool = self
            .require_pool()
            .await
            .map_err(|_| "No active database to export.".to_string())?;

        let dest_owned = dest_path.to_path_buf();
        tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
            if dest_owned.exists() {
                fs::remove_file(&dest_owned)
                    .map_err(|e| format!("Failed to overwrite destination file: {e}"))?;
            }
            Ok(())
        })
        .await
        .map_err(|e| format!("Failed to prepare destination path: {e}"))??;

        let dest_str = dest_path
            .to_str()
            .ok_or_else(|| "Destination path is not valid UTF-8.".to_string())?;

        sqlx::query("VACUUM INTO ?")
            .bind(dest_str)
            .execute(&pool)
            .await
            .map_err(|e| format!("Failed to export database: {e}"))?;

        Ok(())
    }

    pub async fn list_users(&self) -> Result<Vec<User>, String> {
        let pool = self.require_pool().await?;

        sqlx::query_as::<_, User>(
            "SELECT id, email, office_id, created_at, updated_at FROM users ORDER BY id ASC",
        )
        .fetch_all(&pool)
        .await
        .map_err(|e| format!("Failed to list users: {e}"))
    }

    pub async fn switch_user(&self, user_id: i64) -> Result<DbStatus, String> {
        let pool = self.require_pool().await?;

        let exists: Option<i64> = sqlx::query_scalar("SELECT id FROM users WHERE id = ?")
            .bind(user_id)
            .fetch_optional(&pool)
            .await
            .map_err(|e| format!("Failed to check user {user_id}: {e}"))?;
        if exists.is_none() {
            return Err(format!("User {user_id} does not exist."));
        }

        let (user, office) = resolve_active_user(&pool, Some(user_id)).await?;
        *self.active_user_id.write().await = Some(user.id);
        let db_path = self.db_file_path();
        self.save_settings_async(&db_path, Some(user.id)).await?;

        let users_count = count_users(&pool).await?;
        Ok(build_status(&db_path, user, office, users_count))
    }

    pub async fn get_db_status(&self) -> Result<DbStatus, String> {
        let Some(pool) = self.pool.read().await.clone() else {
            return Ok(uninitialized_status());
        };
        let preferred_user_id = *self.active_user_id.read().await;
        let (user, office) = resolve_active_user(&pool, preferred_user_id).await?;
        let users_count = count_users(&pool).await?;
        Ok(build_status(
            &self.db_file_path(),
            user,
            office,
            users_count,
        ))
    }

    pub async fn require_pool(&self) -> Result<SqlitePool, String> {
        self.pool
            .read()
            .await
            .clone()
            .ok_or_else(|| "Database is not initialized.".to_string())
    }

    pub async fn require_active_context(&self) -> Result<(SqlitePool, User, Office), String> {
        let pool = self.require_pool().await?;
        let preferred_user_id = *self.active_user_id.read().await;
        let (user, office) = resolve_active_user(&pool, preferred_user_id).await?;
        Ok((pool, user, office))
    }

    async fn open_existing_db(
        &self,
        db_path: &Path,
        preferred_user_id: Option<i64>,
    ) -> Result<DbStatus, String> {
        validate_sqlite_schema(db_path).await?;
        self.close_pool().await;

        let opts = SqliteConnectOptions::new()
            .filename(db_path)
            .create_if_missing(false);
        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect_with(opts)
            .await
            .map_err(|e| format!("Failed to open SQLite database: {e}"))?;

        ensure_app_schema_migrations(&pool).await?;

        self.finalize_open(pool, db_path, preferred_user_id).await
    }

    async fn finalize_open(
        &self,
        pool: SqlitePool,
        db_path: &Path,
        preferred_user_id: Option<i64>,
    ) -> Result<DbStatus, String> {
        let (user, office) = resolve_active_user(&pool, preferred_user_id).await?;
        let users_count = count_users(&pool).await?;
        let user_id = user.id;

        *self.pool.write().await = Some(pool);
        *self.active_user_id.write().await = Some(user_id);
        self.save_settings_async(db_path, Some(user_id)).await?;

        Ok(build_status(db_path, user, office, users_count))
    }

    async fn close_pool(&self) {
        let old_pool = self.pool.write().await.take();
        if let Some(pool) = old_pool {
            pool.close().await;
        }
        *self.active_user_id.write().await = None;
    }

    async fn save_settings_async(
        &self,
        db_path: &Path,
        active_user_id: Option<i64>,
    ) -> Result<(), String> {
        let app_data_dir = self.app_data_dir.clone();
        let settings_path = self.settings_file_path();
        let settings = Settings {
            db_path: db_path.to_string_lossy().to_string(),
            active_user_id,
        };
        tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
            fs::create_dir_all(&app_data_dir)
                .map_err(|e| format!("Failed to create app data directory: {e}"))?;
            let json = serde_json::to_string_pretty(&settings)
                .map_err(|e| format!("Failed to serialize settings: {e}"))?;
            fs::write(&settings_path, json)
                .map_err(|e| format!("Failed to write settings: {e}"))?;
            Ok(())
        })
        .await
        .map_err(|e| format!("Failed to save settings task: {e}"))?
    }
}

pub async fn validate_sqlite_schema(db_path: &Path) -> Result<(), String> {
    let opts = SqliteConnectOptions::new()
        .filename(db_path)
        .read_only(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(opts)
        .await
        .map_err(|e| format!("Invalid SQLite file: {e}"))?;

    let rows = sqlx::query("SELECT name FROM sqlite_master WHERE type = 'table'")
        .fetch_all(&pool)
        .await
        .map_err(|e| format!("Failed to inspect SQLite schema: {e}"))?;

    let present: HashSet<String> = rows
        .into_iter()
        .filter_map(|r| r.try_get::<String, _>("name").ok())
        .collect();

    pool.close().await;

    let missing: Vec<&str> = REQUIRED_TABLES
        .iter()
        .copied()
        .filter(|t| !present.contains(*t))
        .collect();

    if !missing.is_empty() {
        return Err(format!(
            "Incompatible database: missing required table(s): {}",
            missing.join(", ")
        ));
    }

    Ok(())
}

pub async fn ensure_app_schema_migrations(pool: &SqlitePool) -> Result<(), String> {
    const OFFICE_NEW_COLUMNS: &[(&str, &str)] = &[
        (
            "practitioner_last_name",
            "ALTER TABLE \"offices\" ADD COLUMN \"practitioner_last_name\" varchar",
        ),
        (
            "practitioner_first_name",
            "ALTER TABLE \"offices\" ADD COLUMN \"practitioner_first_name\" varchar",
        ),
        (
            "practitioner_title",
            "ALTER TABLE \"offices\" ADD COLUMN \"practitioner_title\" varchar",
        ),
        (
            "adeli_number",
            "ALTER TABLE \"offices\" ADD COLUMN \"adeli_number\" varchar",
        ),
        (
            "rpps_number",
            "ALTER TABLE \"offices\" ADD COLUMN \"rpps_number\" varchar",
        ),
        (
            "signature_file",
            "ALTER TABLE \"offices\" ADD COLUMN \"signature_file\" varchar",
        ),
    ];

    let office_cols = table_columns_from_pragma(pool, "PRAGMA table_info(\"offices\")").await?;
    for &(col, alter_sql) in OFFICE_NEW_COLUMNS {
        if !office_cols.contains(col) {
            sqlx::query(alter_sql)
                .execute(pool)
                .await
                .map_err(|e| format!("Failed to migrate offices.{col}: {e}"))?;
        }
    }

    let patient_cols = table_columns_from_pragma(pool, "PRAGMA table_info(\"patients\")").await?;
    if !patient_cols.contains("pod_grade") {
        sqlx::query("ALTER TABLE \"patients\" ADD COLUMN \"pod_grade\" integer")
            .execute(pool)
            .await
            .map_err(|e| format!("Failed to migrate patients.pod_grade: {e}"))?;
    }

    sqlx::raw_sql(
        r#"
CREATE TABLE IF NOT EXISTS "prescriptions" (
  "id" INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
  "user_id" integer NOT NULL,
  "patient_id" integer NOT NULL,
  "prescription_type" varchar NOT NULL,
  "date" date NOT NULL,
  "pod_grade" integer,
  "care_location" varchar,
  "annual_sessions" integer,
  "note" text,
  "created_at" datetime,
  "updated_at" datetime
);
CREATE INDEX IF NOT EXISTS "index_prescriptions_on_patient_id" ON "prescriptions" ("patient_id");
CREATE INDEX IF NOT EXISTS "index_prescriptions_on_user_id" ON "prescriptions" ("user_id");
"#,
    )
    .execute(pool)
    .await
    .map_err(|e| format!("Failed to ensure prescriptions table: {e}"))?;

    Ok(())
}

async fn table_columns_from_pragma(
    pool: &SqlitePool,
    pragma: &'static str,
) -> Result<HashSet<String>, String> {
    let rows = sqlx::query(pragma)
        .fetch_all(pool)
        .await
        .map_err(|e| format!("Failed to inspect table columns: {e}"))?;
    Ok(rows
        .into_iter()
        .filter_map(|r| r.try_get::<String, _>("name").ok())
        .collect())
}

pub async fn initialize_empty_schema_and_seed(pool: &SqlitePool) -> Result<(), String> {
    sqlx::raw_sql(SCHEMA_SQL)
        .execute(pool)
        .await
        .map_err(|e| format!("Failed to create schema: {e}"))?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| format!("Failed to begin seed transaction: {e}"))?;

    for &(id, iso, name) in COUNTRIES_SEED {
        sqlx::query("INSERT INTO countries (id, iso, name) VALUES (?, ?, ?)")
            .bind(id)
            .bind(iso)
            .bind(name)
            .execute(&mut *tx)
            .await
            .map_err(|e| format!("Failed to seed country {iso}: {e}"))?;
    }

    let now = now_rails_timestamp();
    let office_res = sqlx::query("INSERT INTO offices (created_at, updated_at) VALUES (?, ?)")
        .bind(&now)
        .bind(&now)
        .execute(&mut *tx)
        .await
        .map_err(|e| format!("Failed to create default office: {e}"))?;
    let office_id = office_res.last_insert_rowid();

    sqlx::query(
        "INSERT INTO users (email, encrypted_password, sign_in_count, created_at, updated_at, office_id) VALUES (?, '', 0, ?, ?, ?)",
    )
    .bind("local@medical-office.app")
    .bind(&now)
    .bind(&now)
    .bind(office_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| format!("Failed to create default user: {e}"))?;

    tx.commit()
        .await
        .map_err(|e| format!("Failed to commit seed transaction: {e}"))?;

    Ok(())
}

pub async fn resolve_active_user(
    pool: &SqlitePool,
    preferred_user_id: Option<i64>,
) -> Result<(User, Office), String> {
    let mut user = if let Some(uid) = preferred_user_id {
        sqlx::query_as::<_, User>(
            "SELECT id, email, office_id, created_at, updated_at FROM users WHERE id = ?",
        )
        .bind(uid)
        .fetch_optional(pool)
        .await
        .map_err(|e| format!("Failed to query user {uid}: {e}"))?
    } else {
        None
    };

    if user.is_none() {
        user = sqlx::query_as::<_, User>(
            "SELECT id, email, office_id, created_at, updated_at FROM users ORDER BY id ASC LIMIT 1",
        )
        .fetch_optional(pool)
        .await
        .map_err(|e| format!("Failed to query default user: {e}"))?;
    }

    let mut user = if let Some(u) = user {
        u
    } else {
        let now = now_rails_timestamp();
        let office_id = create_empty_office(pool).await?;
        let res = sqlx::query(
            "INSERT INTO users (email, encrypted_password, sign_in_count, created_at, updated_at, office_id) VALUES (?, '', 0, ?, ?, ?)",
        )
        .bind("local@medical-office.app")
        .bind(&now)
        .bind(&now)
        .bind(office_id)
        .execute(pool)
        .await
        .map_err(|e| format!("Failed to insert fallback user: {e}"))?;

        User {
            id: res.last_insert_rowid(),
            email: "local@medical-office.app".to_string(),
            office_id: Some(office_id),
            created_at: Some(now.clone()),
            updated_at: Some(now),
        }
    };

    let office = match user.office_id {
        Some(oid) => {
            let existing = sqlx::query_as::<_, Office>(OFFICE_BY_ID_SQL)
                .bind(oid)
                .fetch_optional(pool)
                .await
                .map_err(|e| format!("Failed to load office {oid}: {e}"))?;

            match existing {
                Some(o) => o,
                None => attach_new_office(pool, &mut user).await?,
            }
        }
        None => attach_new_office(pool, &mut user).await?,
    };

    Ok((user, office))
}

async fn attach_new_office(pool: &SqlitePool, user: &mut User) -> Result<Office, String> {
    let now = now_rails_timestamp();
    let office_id = create_empty_office(pool).await?;
    sqlx::query("UPDATE users SET office_id = ?, updated_at = ? WHERE id = ?")
        .bind(office_id)
        .bind(&now)
        .bind(user.id)
        .execute(pool)
        .await
        .map_err(|e| format!("Failed to link office to user: {e}"))?;
    user.office_id = Some(office_id);

    sqlx::query_as::<_, Office>(OFFICE_BY_ID_SQL)
        .bind(office_id)
        .fetch_one(pool)
        .await
        .map_err(|e| format!("Failed to fetch created office: {e}"))
}

async fn create_empty_office(pool: &SqlitePool) -> Result<i64, String> {
    let now = now_rails_timestamp();
    let res = sqlx::query("INSERT INTO offices (created_at, updated_at) VALUES (?, ?)")
        .bind(&now)
        .bind(&now)
        .execute(pool)
        .await
        .map_err(|e| format!("Failed to create empty office: {e}"))?;
    Ok(res.last_insert_rowid())
}

async fn count_users(pool: &SqlitePool) -> Result<i64, String> {
    sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM users")
        .fetch_one(pool)
        .await
        .map_err(|e| format!("Failed to count users: {e}"))
}

#[must_use]
pub fn is_office_incomplete(office: &Office) -> bool {
    let is_blank = |s: &Option<String>| s.as_deref().is_none_or(|v| v.trim().is_empty());
    is_blank(&office.name)
        || is_blank(&office.address)
        || is_blank(&office.postal_code)
        || is_blank(&office.city)
        || office.country_id.is_none()
        || is_blank(&office.phone)
        || is_blank(&office.email)
}

fn build_status(db_path: &Path, user: User, office: Office, users_count: i64) -> DbStatus {
    let needs_office_setup = is_office_incomplete(&office);

    DbStatus {
        initialized: true,
        db_path: Some(db_path.to_string_lossy().to_string()),
        active_user: Some(user),
        office: Some(office),
        users_count,
        needs_office_setup,
    }
}

fn uninitialized_status() -> DbStatus {
    DbStatus {
        initialized: false,
        db_path: None,
        active_user: None,
        office: None,
        users_count: 0,
        needs_office_setup: false,
    }
}

fn remove_sqlite_sidecars(db_path: &Path) {
    let base = db_path.to_string_lossy();
    for suffix in ["-wal", "-shm", "-journal"] {
        let sidecar = PathBuf::from(format!("{base}{suffix}"));
        if sidecar.exists() {
            let _ = fs::remove_file(sidecar);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[tokio::test]
    async fn creates_empty_db_seeds_countries_and_resolves_user() {
        let tmp = TempDir::new().unwrap();
        let state = AppState::new(tmp.path().to_path_buf());

        let status = state.create_empty_db().await.unwrap();
        assert!(status.initialized);
        assert_eq!(status.users_count, 1);
        assert!(status.needs_office_setup);
        assert!(status.active_user.is_some());
        assert!(status.office.is_some());

        let pool_guard = state.pool.read().await;
        let pool = pool_guard.as_ref().unwrap();
        let country_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM countries")
            .fetch_one(pool)
            .await
            .unwrap();
        assert_eq!(country_count, 251);
    }

    #[tokio::test]
    async fn rejects_invalid_sqlite_file_and_imports_valid_copy() {
        let source_dir = TempDir::new().unwrap();
        let invalid_db = source_dir.path().join("invalid.sqlite3");
        {
            let opts = SqliteConnectOptions::new()
                .filename(&invalid_db)
                .create_if_missing(true);
            let p = SqlitePoolOptions::new().connect_with(opts).await.unwrap();
            sqlx::query("CREATE TABLE foo (id INTEGER PRIMARY KEY)")
                .execute(&p)
                .await
                .unwrap();
            p.close().await;
        }

        let app_dir = TempDir::new().unwrap();
        let state = AppState::new(app_dir.path().to_path_buf());

        let err = state.import_sqlite_db(&invalid_db).await.unwrap_err();
        assert!(err.contains("missing required table"));

        // Create a valid legacy-like DB without office_id on user
        let valid_db = source_dir.path().join("legacy.sqlite3");
        {
            let opts = SqliteConnectOptions::new()
                .filename(&valid_db)
                .create_if_missing(true);
            let p = SqlitePoolOptions::new().connect_with(opts).await.unwrap();
            sqlx::raw_sql(SCHEMA_SQL).execute(&p).await.unwrap();
            sqlx::query(
                "INSERT INTO users (id, email, encrypted_password, sign_in_count) VALUES (7, 'dr@cabinet.fr', '$2a$10$hash', 3)",
            )
            .execute(&p)
            .await
            .unwrap();
            p.close().await;
        }

        let status = state.import_sqlite_db(&valid_db).await.unwrap();
        assert!(status.initialized);
        assert_eq!(status.active_user.as_ref().unwrap().id, 7);
        assert!(status.active_user.as_ref().unwrap().office_id.is_some());
        assert!(status.needs_office_setup);

        // Verify export produces a valid standalone copy
        let exported = source_dir.path().join("backup.sqlite3");
        state.export_sqlite_db(&exported).await.unwrap();
        validate_sqlite_schema(&exported).await.unwrap();

        // Verify saved settings reload cleanly on new AppState
        let reloaded_state = AppState::new(app_dir.path().to_path_buf());
        let reloaded_status = reloaded_state.init_from_saved_settings().await.unwrap();
        assert!(reloaded_status.initialized);
        assert_eq!(reloaded_status.active_user.unwrap().id, 7);

        // Verify switch_user rejects unknown user_id
        let switch_err = reloaded_state.switch_user(999).await.unwrap_err();
        assert!(switch_err.contains("999"));
    }

    #[tokio::test]
    async fn migrates_pre_prescription_rails_db_non_destructively() {
        let tmp = TempDir::new().unwrap();
        let old_db = tmp.path().join("old_rails.sqlite3");
        {
            let opts = SqliteConnectOptions::new()
                .filename(&old_db)
                .create_if_missing(true);
            let p = SqlitePoolOptions::new().connect_with(opts).await.unwrap();
            // Create the original 12 Rails tables without pod_grade, practitioner columns, or prescriptions
            let legacy_sql = r#"
CREATE TABLE "bank_accounts" ("id" INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, "bank_name" varchar, "bank_check_deposit_number" integer, "user_id" integer, "created_at" datetime, "updated_at" datetime, "account_number" integer);
CREATE TABLE "bank_deposits" ("id" INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, "deposit_type" integer, "number" integer, "amount" decimal, "created_at" datetime, "updated_at" datetime, "user_id" integer, "deposit_date" date, "bank_account_id" integer);
CREATE TABLE "countries" ("id" INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, "name" varchar, "iso" varchar);
CREATE TABLE "document_scans" ("id" INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, "patient_id" integer, "user_id" integer, "file" varchar, "created_at" datetime, "updated_at" datetime, "title" varchar);
CREATE TABLE "medical_treatment_types" ("id" INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, "name" varchar, "price" decimal, "user_id" integer, "created_at" datetime, "updated_at" datetime);
CREATE TABLE "medical_treatments" ("id" INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, "user_id" integer, "patient_id" integer, "date" date, "location_id" integer, "treatment_type_id" integer, "price" decimal, "note" text, "created_at" datetime, "updated_at" datetime, "medical_treatment_type_id" integer, "status" integer DEFAULT 0);
CREATE TABLE "offices" ("id" INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, "name" varchar, "address" varchar, "city" varchar, "postal_code" varchar, "country_id" integer, "phone" varchar, "website" varchar, "email" varchar, "created_at" datetime, "updated_at" datetime);
CREATE TABLE "patients" ("id" INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, "first_name" varchar, "last_name" varchar, "birthdate" date, "profession" varchar, "phone" varchar, "mobile_phone" varchar, "email" varchar, "address" varchar, "postal_code" varchar, "city" varchar, "country_id" integer, "national_insurance_number" varchar, "family_doctor_id" integer, "physical_therapists_id" integer, "osteopath_id" integer, "legal_guardian_id" integer, "note" text, "diabetic" boolean, "universal_healthcare_coverage" boolean, "long_duration_disease" boolean, "diabete_network_id" integer, "user_id" integer, "created_at" datetime, "updated_at" datetime);
CREATE TABLE "payment_bank_checks" ("id" INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, "account_owner" varchar, "bank_name" varchar, "check_number" varchar, "amount" decimal, "status" integer, "bank_deposit_id" integer, "payment_id" integer, "created_at" datetime, "updated_at" datetime, "user_id" integer);
CREATE TABLE "payments" ("id" INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, "medical_treatment_id" integer, "paid_at" date, "payment_type" integer, "amount" decimal, "created_at" datetime, "updated_at" datetime, "user_id" integer, "bank_deposit_id" integer);
CREATE TABLE "practitioners" ("id" INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, "first_name" varchar, "last_name" varchar, "phone" varchar, "mobile_phone" varchar, "email" varchar, "address" varchar, "postal_code" varchar, "city" varchar, "country_id" integer, "note" text, "speciality_id" integer, "created_at" datetime, "updated_at" datetime, "user_id" integer);
CREATE TABLE "users" ("id" INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, "email" varchar DEFAULT '' NOT NULL, "encrypted_password" varchar DEFAULT '' NOT NULL, "sign_in_count" integer DEFAULT 0 NOT NULL, "created_at" datetime, "updated_at" datetime, "office_id" integer);
INSERT INTO offices (id, name, address, city, postal_code, country_id, phone, email) VALUES (1, 'Legacy Office', '1 Rue Test', 'Lyon', '69001', 75, '0472000000', 'legacy@cabinet.fr');
INSERT INTO users (id, email, office_id) VALUES (1, 'legacy@cabinet.fr', 1);
INSERT INTO patients (id, first_name, last_name, city, country_id, diabetic, user_id) VALUES (1, 'Jean', 'Legacy', 'Lyon', 75, 't', 1);
"#;
            sqlx::raw_sql(legacy_sql).execute(&p).await.unwrap();
            p.close().await;
        }

        let state = AppState::new(tmp.path().join("app_data"));
        let status = state.import_sqlite_db(&old_db).await.unwrap();
        assert!(status.initialized);
        assert_eq!(
            status.office.as_ref().and_then(|o| o.name.as_deref()),
            Some("Legacy Office")
        );

        let pool = state.require_pool().await.unwrap();
        let office_cols = table_columns_from_pragma(&pool, "PRAGMA table_info(\"offices\")")
            .await
            .unwrap();
        assert!(office_cols.contains("adeli_number"));
        assert!(office_cols.contains("rpps_number"));
        assert!(office_cols.contains("signature_file"));

        let patient_cols = table_columns_from_pragma(&pool, "PRAGMA table_info(\"patients\")")
            .await
            .unwrap();
        assert!(patient_cols.contains("pod_grade"));

        let rx_exists: Option<String> = sqlx::query_scalar(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'prescriptions'",
        )
        .fetch_optional(&pool)
        .await
        .unwrap();
        assert_eq!(rx_exists.as_deref(), Some("prescriptions"));
    }
}
