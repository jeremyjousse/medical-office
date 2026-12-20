use crate::commands::document_scans::{
    is_safe_single_filename, sanitize_upload_filename_with_allowed,
};
use crate::db::{is_office_incomplete, AppState};
use crate::error::{is_valid_email, is_valid_http_url, AppError, ValidationBuilder};
use crate::models::{now_rails_timestamp, Country, Office, OFFICE_BY_ID_SQL};
use crate::pdf::{load_signature_image_from_path, PdfSignatureImage};
use image::ImageReader;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::State;

pub const ALLOWED_SIGNATURE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HomeSummary {
    pub unpaid_medical_treatments_count: i64,
    pub office: Office,
    pub needs_office_setup: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfficeInput {
    pub name: String,
    pub address: String,
    pub postal_code: String,
    pub city: String,
    pub country_id: Option<i64>,
    pub phone: String,
    pub website: Option<String>,
    pub email: String,
    #[serde(default)]
    pub practitioner_last_name: Option<String>,
    #[serde(default)]
    pub practitioner_first_name: Option<String>,
    #[serde(default)]
    pub practitioner_title: Option<String>,
    #[serde(default)]
    pub adeli_number: Option<String>,
    #[serde(default)]
    pub rpps_number: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OfficeSignatureView {
    pub signature_file: Option<String>,
    pub signature_path: Option<String>,
    pub signature_exists: bool,
}

#[tauri::command]
pub async fn get_home_summary(state: State<'_, AppState>) -> Result<HomeSummary, AppError> {
    let (pool, user, office) = state.require_active_context().await?;
    get_home_summary_inner(&pool, user.id, office).await
}

#[tauri::command]
pub async fn list_countries(state: State<'_, AppState>) -> Result<Vec<Country>, AppError> {
    let pool = state.require_pool().await?;
    list_countries_inner(&pool).await
}

#[tauri::command]
pub async fn get_office(state: State<'_, AppState>) -> Result<Office, AppError> {
    let (_, _, office) = state.require_active_context().await?;
    Ok(office)
}

#[tauri::command]
pub async fn update_office(
    input: OfficeInput,
    state: State<'_, AppState>,
) -> Result<Office, AppError> {
    let (pool, _, office) = state.require_active_context().await?;
    update_office_inner(&pool, office.id, input).await
}

#[tauri::command]
pub async fn get_office_signature(
    state: State<'_, AppState>,
) -> Result<OfficeSignatureView, AppError> {
    let (_, _, office) = state.require_active_context().await?;
    Ok(build_office_signature_view(&state.app_data_dir, &office))
}

#[tauri::command]
pub async fn upload_office_signature(
    source_path: String,
    state: State<'_, AppState>,
) -> Result<OfficeSignatureView, AppError> {
    let (pool, _, office) = state.require_active_context().await?;
    upload_office_signature_inner(
        &pool,
        &state.app_data_dir,
        office.id,
        Path::new(&source_path),
    )
    .await
}

#[tauri::command]
pub async fn remove_office_signature(
    state: State<'_, AppState>,
) -> Result<OfficeSignatureView, AppError> {
    let (pool, _, office) = state.require_active_context().await?;
    remove_office_signature_inner(&pool, &state.app_data_dir, office.id).await
}

pub fn office_signature_dir(app_data_dir: &Path, office_id: i64) -> PathBuf {
    app_data_dir
        .join("uploads")
        .join("office_signature")
        .join(office_id.to_string())
}

pub fn build_office_signature_view(app_data_dir: &Path, office: &Office) -> OfficeSignatureView {
    let safe_filename = office
        .signature_file
        .as_deref()
        .map(str::trim)
        .filter(|name| is_safe_single_filename(name));

    if let Some(filename) = safe_filename {
        let full = office_signature_dir(app_data_dir, office.id).join(filename);
        let exists = full.is_file();
        OfficeSignatureView {
            signature_file: Some(filename.to_string()),
            signature_path: exists.then(|| full.to_string_lossy().to_string()),
            signature_exists: exists,
        }
    } else {
        OfficeSignatureView {
            signature_file: None,
            signature_path: None,
            signature_exists: false,
        }
    }
}

pub fn load_office_signature_for_pdf(
    app_data_dir: &Path,
    office: &Office,
) -> Option<PdfSignatureImage> {
    let view = build_office_signature_view(app_data_dir, office);
    let path = view.signature_path.filter(|_| view.signature_exists)?;
    load_signature_image_from_path(Path::new(&path)).ok()
}

pub async fn get_home_summary_inner(
    pool: &SqlitePool,
    user_id: i64,
    office: Office,
) -> Result<HomeSummary, AppError> {
    let unpaid_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM medical_treatments WHERE user_id = ? AND status = 0",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await
    .map_err(|e| AppError::message(format!("Failed to count unpaid medical treatments: {e}")))?;

    let needs_office_setup = is_office_incomplete(&office);
    Ok(HomeSummary {
        unpaid_medical_treatments_count: unpaid_count,
        office,
        needs_office_setup,
    })
}

pub async fn list_countries_inner(pool: &SqlitePool) -> Result<Vec<Country>, AppError> {
    sqlx::query_as::<_, Country>("SELECT id, name, iso FROM countries ORDER BY name ASC")
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::message(format!("Failed to list countries: {e}")))
}

fn validate_optional_11_digits(
    v: &mut ValidationBuilder,
    field: &str,
    code: &str,
    raw: Option<&str>,
) -> Option<String> {
    let digits: String = raw
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if digits.is_empty() {
        return None;
    }
    if digits.len() != 11 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        v.push(field, code, format!("{field} must be exactly 11 digits."));
    }
    Some(digits)
}

pub async fn update_office_inner(
    pool: &SqlitePool,
    office_id: i64,
    input: OfficeInput,
) -> Result<Office, AppError> {
    let mut v = ValidationBuilder::new();
    let name = v.required_len("name", &input.name, 2, 255);
    let address = v.required_len("address", &input.address, 2, 255);
    let postal_code = v.required_len("postal_code", &input.postal_code, 2, 100);
    let city = v.required_len("city", &input.city, 2, 255);
    let phone = v.required_len("phone", &input.phone, 5, 100);
    let email = v.required_len("email", &input.email, 5, 255);
    if !email.is_empty() && !is_valid_email(&email) {
        v.push("email", "invalid_email", "email format is invalid.");
    }

    let website = v.optional_max_len("website", input.website.as_deref(), 255);
    if let Some(ref url) = website {
        if !is_valid_http_url(url) {
            v.push(
                "website",
                "invalid_url",
                "website must start with http:// or https://.",
            );
        }
    }

    let practitioner_last_name = v.optional_max_len(
        "practitioner_last_name",
        input.practitioner_last_name.as_deref(),
        255,
    );
    let practitioner_first_name = v.optional_max_len(
        "practitioner_first_name",
        input.practitioner_first_name.as_deref(),
        255,
    );
    let practitioner_title = v.optional_max_len(
        "practitioner_title",
        input.practitioner_title.as_deref(),
        255,
    );
    let adeli_number = validate_optional_11_digits(
        &mut v,
        "adeli_number",
        "invalid_adeli_number",
        input.adeli_number.as_deref(),
    );
    let rpps_number = validate_optional_11_digits(
        &mut v,
        "rpps_number",
        "invalid_rpps_number",
        input.rpps_number.as_deref(),
    );

    let country_id = match input.country_id {
        Some(id) if id > 0 => {
            let exists: Option<i64> = sqlx::query_scalar("SELECT id FROM countries WHERE id = ?")
                .bind(id)
                .fetch_optional(pool)
                .await
                .map_err(|e| AppError::message(format!("Failed to verify country: {e}")))?;
            if exists.is_none() {
                v.push(
                    "country_id",
                    "invalid_country",
                    "Selected country is invalid.",
                );
                None
            } else {
                Some(id)
            }
        }
        _ => {
            v.push("country_id", "required", "country_id is required.");
            None
        }
    };

    v.finish()?;

    let now = now_rails_timestamp();
    let rows_affected = sqlx::query(
        "UPDATE offices SET name = ?, address = ?, postal_code = ?, city = ?, country_id = ?, phone = ?, website = ?, email = ?, practitioner_last_name = ?, practitioner_first_name = ?, practitioner_title = ?, adeli_number = ?, rpps_number = ?, updated_at = ? WHERE id = ?",
    )
    .bind(&name)
    .bind(&address)
    .bind(&postal_code)
    .bind(&city)
    .bind(country_id)
    .bind(&phone)
    .bind(&website)
    .bind(&email)
    .bind(&practitioner_last_name)
    .bind(&practitioner_first_name)
    .bind(&practitioner_title)
    .bind(&adeli_number)
    .bind(&rpps_number)
    .bind(&now)
    .bind(office_id)
    .execute(pool)
    .await
    .map_err(|e| AppError::message(format!("Failed to update office: {e}")))?
    .rows_affected();

    if rows_affected == 0 {
        return Err(AppError::not_found("Office not found."));
    }

    sqlx::query_as::<_, Office>(OFFICE_BY_ID_SQL)
        .bind(office_id)
        .fetch_one(pool)
        .await
        .map_err(|e| AppError::message(format!("Failed to fetch updated office: {e}")))
}

pub async fn upload_office_signature_inner(
    pool: &SqlitePool,
    app_data_dir: &Path,
    office_id: i64,
    source_path: &Path,
) -> Result<OfficeSignatureView, AppError> {
    if !source_path.exists() || !source_path.is_file() {
        return Err(AppError::message("Selected signature file does not exist."));
    }

    let (filename, _) =
        sanitize_upload_filename_with_allowed(source_path, ALLOWED_SIGNATURE_EXTENSIONS)?;
    let target_dir = office_signature_dir(app_data_dir, office_id);
    let src_owned = source_path.to_path_buf();
    let target_dir_clone = target_dir.clone();
    let filename_clone = filename.clone();

    tauri::async_runtime::spawn_blocking(move || -> Result<(), AppError> {
        let decoded = ImageReader::open(&src_owned)
            .map_err(|e| AppError::message(format!("Failed to read signature image: {e}")))?
            .with_guessed_format()
            .map_err(|e| AppError::message(format!("Failed to detect signature format: {e}")))?
            .decode()
            .map_err(|e| AppError::message(format!("Invalid or corrupted signature image: {e}")))?;
        if decoded.width() == 0 || decoded.height() == 0 {
            return Err(AppError::message("Signature image has zero dimensions."));
        }

        if target_dir_clone.exists() {
            let entries = fs::read_dir(&target_dir_clone).map_err(|e| {
                AppError::message(format!("Failed to inspect signature directory: {e}"))
            })?;
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    let _ = fs::remove_file(path);
                }
            }
        } else {
            fs::create_dir_all(&target_dir_clone).map_err(|e| {
                AppError::message(format!("Failed to create signature directory: {e}"))
            })?;
        }

        let dest = target_dir_clone.join(&filename_clone);
        fs::copy(&src_owned, &dest)
            .map_err(|e| AppError::message(format!("Failed to copy signature file: {e}")))?;
        Ok(())
    })
    .await
    .map_err(|e| AppError::message(format!("Signature upload task failed: {e}")))??;

    let now = now_rails_timestamp();
    let rows_affected =
        sqlx::query("UPDATE offices SET signature_file = ?, updated_at = ? WHERE id = ?")
            .bind(&filename)
            .bind(&now)
            .bind(office_id)
            .execute(pool)
            .await
            .map_err(|e| AppError::message(format!("Failed to save office signature: {e}")))?
            .rows_affected();

    if rows_affected == 0 {
        let _ = fs::remove_file(target_dir.join(&filename));
        return Err(AppError::not_found("Office not found."));
    }

    let office = sqlx::query_as::<_, Office>(OFFICE_BY_ID_SQL)
        .bind(office_id)
        .fetch_one(pool)
        .await
        .map_err(|e| AppError::message(format!("Failed to fetch office: {e}")))?;

    Ok(build_office_signature_view(app_data_dir, &office))
}

pub async fn remove_office_signature_inner(
    pool: &SqlitePool,
    app_data_dir: &Path,
    office_id: i64,
) -> Result<OfficeSignatureView, AppError> {
    let now = now_rails_timestamp();
    let rows_affected =
        sqlx::query("UPDATE offices SET signature_file = NULL, updated_at = ? WHERE id = ?")
            .bind(&now)
            .bind(office_id)
            .execute(pool)
            .await
            .map_err(|e| AppError::message(format!("Failed to remove office signature: {e}")))?
            .rows_affected();

    if rows_affected == 0 {
        return Err(AppError::not_found("Office not found."));
    }

    let dir = office_signature_dir(app_data_dir, office_id);
    tauri::async_runtime::spawn_blocking(move || {
        if dir.exists() {
            let _ = fs::remove_dir_all(&dir);
        }
    })
    .await
    .map_err(|e| AppError::message(format!("Signature cleanup task failed: {e}")))?;

    Ok(OfficeSignatureView {
        signature_file: None,
        signature_path: None,
        signature_exists: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{initialize_empty_schema_and_seed, resolve_active_user};
    use sqlx::sqlite::SqlitePoolOptions;

    #[tokio::test]
    async fn validates_and_updates_office_and_counts_unpaid_treatments() {
        let pool = SqlitePoolOptions::new()
            .connect("sqlite::memory:")
            .await
            .unwrap();
        initialize_empty_schema_and_seed(&pool).await.unwrap();
        let (user, office) = resolve_active_user(&pool, None).await.unwrap();

        let summary = get_home_summary_inner(&pool, user.id, office.clone())
            .await
            .unwrap();
        assert!(summary.needs_office_setup);
        assert_eq!(summary.unpaid_medical_treatments_count, 0);

        // Insert 2 unpaid and 1 paid treatments for user
        sqlx::query(
            "INSERT INTO medical_treatments (user_id, status) VALUES (?, 0), (?, 0), (?, 1)",
        )
        .bind(user.id)
        .bind(user.id)
        .bind(user.id)
        .execute(&pool)
        .await
        .unwrap();

        // Invalid office update
        let err = update_office_inner(
            &pool,
            office.id,
            OfficeInput {
                name: "A".to_string(),
                address: "".to_string(),
                postal_code: "75001".to_string(),
                city: "Paris".to_string(),
                country_id: None,
                phone: "123".to_string(),
                website: Some("ftp://bad".to_string()),
                email: "not-an-email".to_string(),
                adeli_number: Some("12345".to_string()),
                rpps_number: Some("1234567890A".to_string()),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
        let fields = err.validation_errors().unwrap();
        assert!(fields
            .iter()
            .any(|f| f.field == "name" && f.code == "too_short"));
        assert!(fields
            .iter()
            .any(|f| f.field == "address" && f.code == "required"));
        assert!(fields
            .iter()
            .any(|f| f.field == "country_id" && f.code == "required"));
        assert!(fields
            .iter()
            .any(|f| f.field == "phone" && f.code == "too_short"));
        assert!(fields
            .iter()
            .any(|f| f.field == "website" && f.code == "invalid_url"));
        assert!(fields
            .iter()
            .any(|f| f.field == "email" && f.code == "invalid_email"));
        assert!(fields
            .iter()
            .any(|f| f.field == "adeli_number" && f.code == "invalid_adeli_number"));
        assert!(fields
            .iter()
            .any(|f| f.field == "rpps_number" && f.code == "invalid_rpps_number"));

        // Valid office update
        let updated = update_office_inner(
            &pool,
            office.id,
            OfficeInput {
                name: "Cabinet Podologie".to_string(),
                address: "12 Rue de la Paix".to_string(),
                postal_code: "75002".to_string(),
                city: "Paris".to_string(),
                country_id: Some(75),
                phone: "0142685500".to_string(),
                website: Some("https://cabinet.example.fr".to_string()),
                email: "contact@cabinet.fr".to_string(),
                practitioner_last_name: Some("Jousse".to_string()),
                practitioner_first_name: Some("Jérémy".to_string()),
                practitioner_title: Some("Pédicure-Podologue DE".to_string()),
                adeli_number: Some("7570 1234 567".to_string()),
                rpps_number: Some("10101234567".to_string()),
            },
        )
        .await
        .unwrap();
        assert_eq!(updated.name.as_deref(), Some("Cabinet Podologie"));
        assert_eq!(updated.adeli_number.as_deref(), Some("75701234567"));
        assert_eq!(updated.rpps_number.as_deref(), Some("10101234567"));

        // Signature upload & removal
        let tmp = tempfile::TempDir::new().unwrap();
        let sig_src = tmp.path().join("sig.png");
        image::DynamicImage::ImageRgba8(image::ImageBuffer::from_pixel(
            40,
            20,
            image::Rgba([0, 0, 0, 128]),
        ))
        .save_with_format(&sig_src, image::ImageFormat::Png)
        .unwrap();

        let uploaded_sig = upload_office_signature_inner(&pool, tmp.path(), office.id, &sig_src)
            .await
            .unwrap();
        assert!(uploaded_sig.signature_exists);
        assert_eq!(uploaded_sig.signature_file.as_deref(), Some("sig.png"));

        let removed_sig = remove_office_signature_inner(&pool, tmp.path(), office.id)
            .await
            .unwrap();
        assert!(!removed_sig.signature_exists);
        assert!(removed_sig.signature_file.is_none());

        let summary_after = get_home_summary_inner(&pool, user.id, updated)
            .await
            .unwrap();
        assert!(!summary_after.needs_office_setup);
        assert_eq!(summary_after.unpaid_medical_treatments_count, 2);

        let countries = list_countries_inner(&pool).await.unwrap();
        assert_eq!(countries.len(), 251);
    }
}
