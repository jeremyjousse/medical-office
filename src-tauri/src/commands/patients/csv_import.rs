use super::titlecase_words;
use crate::error::AppError;
use crate::models::now_rails_timestamp;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// HTML entity escaping matching Ruby `CGI::escapeHTML`.
pub(super) fn escape_html_rails(raw: &str) -> String {
    html_escape::encode_double_quoted_attribute(raw).replace('\'', "&#39;")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportPatientsResult {
    pub imported_count: i64,
    pub skipped_count: i64,
    pub total_rows: i64,
}

pub(super) fn decode_google_contacts_csv_bytes(bytes: &[u8]) -> Result<String, AppError> {
    if bytes.is_empty() {
        return Err(AppError::message("Selected CSV file is empty."));
    }

    let text = if bytes.starts_with(&[0xFF, 0xFE]) {
        let (decoded, _, _) = encoding_rs::UTF_16LE.decode(&bytes[2..]);
        decoded.into_owned()
    } else if bytes.starts_with(&[0xFE, 0xFF]) {
        let (decoded, _, _) = encoding_rs::UTF_16BE.decode(&bytes[2..]);
        decoded.into_owned()
    } else if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        let (decoded, _, had_errors) = encoding_rs::UTF_8.decode(&bytes[3..]);
        if had_errors {
            return Err(AppError::message("CSV file is not valid UTF-8."));
        }
        decoded.into_owned()
    } else if bytes.len() >= 2 && bytes.len().is_multiple_of(2) && bytes[1] == 0 {
        let (decoded, _, _) = encoding_rs::UTF_16LE.decode(bytes);
        decoded.into_owned()
    } else {
        let (decoded, _, had_errors) = encoding_rs::UTF_8.decode(bytes);
        if had_errors {
            let (fallback, _, _) = encoding_rs::WINDOWS_1252.decode(bytes);
            fallback.into_owned()
        } else {
            decoded.into_owned()
        }
    };

    Ok(text)
}

fn raw_csv_col(
    record: &csv::StringRecord,
    header_map: &HashMap<&str, usize>,
    name: &str,
) -> Option<String> {
    let idx = *header_map.get(name)?;
    let val = record.get(idx)?.trim();
    if val.is_empty() {
        None
    } else {
        Some(val.to_string())
    }
}

pub async fn import_patients_csv_inner(
    pool: &SqlitePool,
    user_id: i64,
    path: &Path,
) -> Result<ImportPatientsResult, AppError> {
    let path_owned = path.to_path_buf();
    let decoded = tauri::async_runtime::spawn_blocking(move || -> Result<String, AppError> {
        if !path_owned.exists() || !path_owned.is_file() {
            return Err(AppError::message("Selected CSV file does not exist."));
        }
        let bytes = fs::read(&path_owned)
            .map_err(|e| AppError::message(format!("Failed to read CSV file: {e}")))?;
        decode_google_contacts_csv_bytes(&bytes)
    })
    .await
    .map_err(|e| AppError::message(format!("CSV read task failed: {e}")))??;

    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(decoded.as_bytes());

    let headers = reader
        .headers()
        .map_err(|e| AppError::message(format!("Failed to parse CSV headers: {e}")))?
        .clone();

    let header_map: HashMap<&str, usize> = headers
        .iter()
        .enumerate()
        .map(|(i, h)| (h.trim(), i))
        .collect();

    if !header_map.contains_key("Family Name") {
        return Err(AppError::message(
            "Invalid Google Contacts CSV: missing 'Family Name' column.",
        ));
    }

    let mut total_rows: i64 = 0;
    let mut imported_count: i64 = 0;
    let mut skipped_count: i64 = 0;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::message(format!("Failed to begin import transaction: {e}")))?;

    let now = now_rails_timestamp();

    for result in reader.records() {
        let record =
            result.map_err(|e| AppError::message(format!("Failed to parse CSV row: {e}")))?;
        total_rows += 1;

        if import_csv_record_tx(&mut tx, user_id, &record, &header_map, &now).await? {
            imported_count += 1;
        } else {
            skipped_count += 1;
        }
    }

    tx.commit()
        .await
        .map_err(|e| AppError::message(format!("Failed to commit import transaction: {e}")))?;

    Ok(ImportPatientsResult {
        imported_count,
        skipped_count,
        total_rows,
    })
}

async fn import_csv_record_tx(
    conn: &mut sqlx::SqliteConnection,
    user_id: i64,
    record: &csv::StringRecord,
    header_map: &HashMap<&str, usize>,
    now: &str,
) -> Result<bool, AppError> {
    let Some(raw_last_name) = raw_csv_col(record, header_map, "Family Name") else {
        return Ok(false);
    };

    let raw_first_name = raw_csv_col(record, header_map, "Given Name");
    let raw_phone = raw_csv_col(record, header_map, "Phone 1 - Value");

    let last_name_escaped = escape_html_rails(&titlecase_words(&raw_last_name));
    let first_name_escaped = raw_first_name
        .as_deref()
        .map(|s| escape_html_rails(&titlecase_words(s)));
    let phone_escaped = raw_phone.as_deref().map(escape_html_rails);

    // Deduplicate on (user_id, last_name, first_name, phone) matching both raw and escaped forms.
    let exists: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM patients WHERE user_id = ?
         AND (LOWER(COALESCE(last_name, '')) = LOWER(?) OR LOWER(COALESCE(last_name, '')) = LOWER(?))
         AND (LOWER(COALESCE(first_name, '')) = LOWER(?) OR LOWER(COALESCE(first_name, '')) = LOWER(?))
         AND (LOWER(COALESCE(phone, '')) = LOWER(?) OR LOWER(COALESCE(phone, '')) = LOWER(?))
         LIMIT 1",
    )
    .bind(user_id)
    .bind(&last_name_escaped)
    .bind(&raw_last_name)
    .bind(first_name_escaped.as_deref().unwrap_or(""))
    .bind(raw_first_name.as_deref().unwrap_or(""))
    .bind(phone_escaped.as_deref().unwrap_or(""))
    .bind(raw_phone.as_deref().unwrap_or(""))
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| AppError::message(format!("Failed to check duplicate patient: {e}")))?;

    if exists.is_some() {
        return Ok(false);
    }

    let birthdate = raw_csv_col(record, header_map, "Birthday").map(|s| escape_html_rails(&s));
    let profession = raw_csv_col(record, header_map, "Occupation").map(|s| escape_html_rails(&s));
    let email = raw_csv_col(record, header_map, "E-mail 1 - Value").map(|s| escape_html_rails(&s));
    let mobile_phone =
        raw_csv_col(record, header_map, "Phone 2 - Value").map(|s| escape_html_rails(&s));
    let address = raw_csv_col(record, header_map, "Address 1 - Street")
        .map(|s| escape_html_rails(&titlecase_words(&s)));
    let postal_code =
        raw_csv_col(record, header_map, "Address 1 - Postal Code").map(|s| escape_html_rails(&s));
    let city = raw_csv_col(record, header_map, "Address 1 - City")
        .map(|s| escape_html_rails(&titlecase_words(&s)));
    let note = raw_csv_col(record, header_map, "Notes").map(|s| escape_html_rails(&s));

    sqlx::query(
        "INSERT INTO patients (user_id, first_name, last_name, birthdate, profession, email, phone, mobile_phone, address, postal_code, city, note, diabetic, universal_healthcare_coverage, long_duration_disease, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'f', 'f', 'f', ?, ?)",
    )
    .bind(user_id)
    .bind(&first_name_escaped)
    .bind(&last_name_escaped)
    .bind(&birthdate)
    .bind(&profession)
    .bind(&email)
    .bind(&phone_escaped)
    .bind(&mobile_phone)
    .bind(&address)
    .bind(&postal_code)
    .bind(&city)
    .bind(&note)
    .bind(now)
    .bind(now)
    .execute(&mut *conn)
    .await
    .map_err(|e| AppError::message(format!("Failed to insert imported patient: {e}")))?;

    Ok(true)
}
