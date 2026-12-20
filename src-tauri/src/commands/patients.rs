mod csv_import;
#[cfg(test)]
mod tests;

pub use crate::models::PatientView;
pub use csv_import::{import_patients_csv_inner, ImportPatientsResult};

use crate::db::AppState;
use crate::error::{escape_like_pattern, AppError, ValidationBuilder};
use crate::models::{
    normalize_pagination, normalize_rails_date, now_rails_timestamp, PaginatedResult, RailsBool,
    MAX_LISTING_PER_PAGE,
};
use serde::{Deserialize, Serialize};
use sqlx::{QueryBuilder, Sqlite, SqlitePool};
use std::path::Path;
use tauri::State;

pub const DEFAULT_PATIENTS_PER_PAGE: i64 = 10;

/// Word capitalization matching Rails `Patient#set_first_name_and_last_name_uppercase` (`gsub(/\b(\w)/)`).
pub(super) fn titlecase_words(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut at_word_start = true;
    for ch in raw.chars() {
        if ch.is_alphanumeric() {
            if at_word_start {
                for upper in ch.to_uppercase() {
                    out.push(upper);
                }
                at_word_start = false;
            } else {
                out.push(ch);
            }
        } else {
            out.push(ch);
            at_word_start = true;
        }
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct PatientChoice {
    pub id: i64,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub city: Option<String>,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct PractitionerOption {
    pub id: i64,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub city: Option<String>,
    pub speciality_id: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct PatientFilter {
    pub page: Option<i64>,
    pub per_page: Option<i64>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub phone: Option<String>,
    pub diabetic: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatientInput {
    pub first_name: Option<String>,
    pub last_name: String,
    pub birthdate: Option<String>,
    pub profession: Option<String>,
    pub phone: Option<String>,
    pub mobile_phone: Option<String>,
    pub email: Option<String>,
    pub address: Option<String>,
    pub postal_code: Option<String>,
    pub city: String,
    pub country_id: Option<i64>,
    pub national_insurance_number: Option<String>,
    pub family_doctor_id: Option<i64>,
    pub physical_therapists_id: Option<i64>,
    pub osteopath_id: Option<i64>,
    pub legal_guardian_id: Option<i64>,
    pub note: Option<String>,
    #[serde(default)]
    pub diabetic: bool,
    #[serde(default)]
    pub universal_healthcare_coverage: bool,
    #[serde(default)]
    pub long_duration_disease: bool,
    pub diabete_network_id: Option<i64>,
    #[serde(default)]
    pub pod_grade: Option<i64>,
}

const PATIENT_SELECT_SQL: &str = "
SELECT
    p.id,
    p.first_name,
    p.last_name,
    p.birthdate,
    p.profession,
    p.phone,
    p.mobile_phone,
    p.email,
    p.address,
    p.postal_code,
    p.city,
    p.country_id,
    c.name AS country_name,
    p.national_insurance_number,
    p.family_doctor_id,
    CASE
        WHEN fd.id IS NOT NULL THEN TRIM(COALESCE(fd.first_name, '') || ' ' || COALESCE(fd.last_name, ''))
            || CASE WHEN COALESCE(fd.city, '') != '' THEN ' (' || fd.city || ')' ELSE '' END
        ELSE NULL
    END AS family_doctor_label,
    p.physical_therapists_id,
    CASE
        WHEN pt.id IS NOT NULL THEN TRIM(COALESCE(pt.first_name, '') || ' ' || COALESCE(pt.last_name, ''))
            || CASE WHEN COALESCE(pt.city, '') != '' THEN ' (' || pt.city || ')' ELSE '' END
        ELSE NULL
    END AS physical_therapists_label,
    p.osteopath_id,
    CASE
        WHEN os.id IS NOT NULL THEN TRIM(COALESCE(os.first_name, '') || ' ' || COALESCE(os.last_name, ''))
            || CASE WHEN COALESCE(os.city, '') != '' THEN ' (' || os.city || ')' ELSE '' END
        ELSE NULL
    END AS osteopath_label,
    p.legal_guardian_id,
    p.note,
    p.diabetic,
    p.universal_healthcare_coverage,
    p.long_duration_disease,
    p.diabete_network_id,
    p.pod_grade,
    p.user_id,
    p.created_at,
    p.updated_at,
    COALESCE(mt.cnt, 0) AS treatments_count
FROM patients p
LEFT JOIN countries c ON c.id = p.country_id
LEFT JOIN practitioners fd ON fd.id = p.family_doctor_id
LEFT JOIN practitioners pt ON pt.id = p.physical_therapists_id
LEFT JOIN practitioners os ON os.id = p.osteopath_id
LEFT JOIN (
    SELECT patient_id, COUNT(*) AS cnt
    FROM medical_treatments
    WHERE user_id = ";

#[tauri::command]
pub async fn list_patients(
    filter: PatientFilter,
    state: State<'_, AppState>,
) -> Result<PaginatedResult<PatientView>, AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    list_patients_inner(&pool, user.id, filter).await
}

#[tauri::command]
pub async fn get_patient(id: i64, state: State<'_, AppState>) -> Result<PatientView, AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    get_patient_inner(&pool, user.id, id).await
}

#[tauri::command]
pub async fn create_patient(
    input: PatientInput,
    state: State<'_, AppState>,
) -> Result<PatientView, AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    create_patient_inner(&pool, user.id, input).await
}

#[tauri::command]
pub async fn update_patient(
    id: i64,
    input: PatientInput,
    state: State<'_, AppState>,
) -> Result<PatientView, AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    update_patient_inner(&pool, user.id, id, input).await
}

#[tauri::command]
pub async fn delete_patient(id: i64, state: State<'_, AppState>) -> Result<(), AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    delete_patient_inner(&pool, user.id, id).await
}

#[tauri::command]
pub async fn finder_patients(
    query: String,
    limit: Option<i64>,
    state: State<'_, AppState>,
) -> Result<Vec<PatientChoice>, AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    finder_patients_inner(&pool, user.id, &query, limit).await
}

#[tauri::command]
pub async fn list_practitioner_options(
    state: State<'_, AppState>,
) -> Result<Vec<PractitionerOption>, AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    list_practitioner_options_inner(&pool, user.id).await
}

#[tauri::command]
pub async fn import_patients_csv(
    path: String,
    state: State<'_, AppState>,
) -> Result<ImportPatientsResult, AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    import_patients_csv_inner(&pool, user.id, Path::new(&path)).await
}

pub async fn list_patients_inner(
    pool: &SqlitePool,
    user_id: i64,
    filter: PatientFilter,
) -> Result<PaginatedResult<PatientView>, AppError> {
    let (page, per_page, offset) = normalize_pagination(
        filter.page,
        filter.per_page,
        DEFAULT_PATIENTS_PER_PAGE,
        MAX_LISTING_PER_PAGE,
    );

    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM patients WHERE user_id = ?")
        .bind(user_id)
        .fetch_one(pool)
        .await
        .map_err(|e| AppError::message(format!("Failed to count patients: {e}")))?;

    let mut count_qb: QueryBuilder<Sqlite> =
        QueryBuilder::new("SELECT COUNT(*) FROM patients p WHERE p.user_id = ");
    count_qb.push_bind(user_id);
    apply_patient_filters(&mut count_qb, &filter);

    let filtered_total: i64 = count_qb
        .build_query_scalar()
        .fetch_one(pool)
        .await
        .map_err(|e| AppError::message(format!("Failed to count filtered patients: {e}")))?;

    let mut list_qb: QueryBuilder<Sqlite> = QueryBuilder::new(PATIENT_SELECT_SQL);
    list_qb.push_bind(user_id);
    list_qb.push(" GROUP BY patient_id) mt ON mt.patient_id = p.id WHERE p.user_id = ");
    list_qb.push_bind(user_id);
    apply_patient_filters(&mut list_qb, &filter);
    list_qb.push(" ORDER BY p.id DESC LIMIT ");
    list_qb.push_bind(per_page);
    list_qb.push(" OFFSET ");
    list_qb.push_bind(offset);

    let items: Vec<PatientView> = list_qb
        .build_query_as()
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::message(format!("Failed to list patients: {e}")))?;

    Ok(PaginatedResult {
        items,
        page,
        per_page,
        filtered_total,
        total,
    })
}

fn apply_patient_filters(qb: &mut QueryBuilder<Sqlite>, filter: &PatientFilter) {
    if let Some(ref first_name) = filter.first_name {
        if !first_name.trim().is_empty() {
            qb.push(" AND LOWER(COALESCE(p.first_name, '')) LIKE ");
            qb.push_bind(escape_like_pattern(first_name));
            qb.push(" ESCAPE '\\'");
        }
    }
    if let Some(ref last_name) = filter.last_name {
        if !last_name.trim().is_empty() {
            qb.push(" AND LOWER(COALESCE(p.last_name, '')) LIKE ");
            qb.push_bind(escape_like_pattern(last_name));
            qb.push(" ESCAPE '\\'");
        }
    }
    if let Some(ref phone) = filter.phone {
        if !phone.trim().is_empty() {
            let pat = escape_like_pattern(phone);
            qb.push(" AND (LOWER(COALESCE(p.phone, '')) LIKE ");
            qb.push_bind(pat.clone());
            qb.push(" ESCAPE '\\' OR LOWER(COALESCE(p.mobile_phone, '')) LIKE ");
            qb.push_bind(pat);
            qb.push(" ESCAPE '\\')");
        }
    }
    if let Some(true) = filter.diabetic {
        qb.push(" AND LOWER(COALESCE(CAST(p.diabetic AS TEXT), '')) IN ('t', 'true', '1')");
    }
}

pub async fn get_patient_inner(
    pool: &SqlitePool,
    user_id: i64,
    id: i64,
) -> Result<PatientView, AppError> {
    let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(PATIENT_SELECT_SQL);
    qb.push_bind(user_id);
    qb.push(" GROUP BY patient_id) mt ON mt.patient_id = p.id WHERE p.id = ");
    qb.push_bind(id);
    qb.push(" AND p.user_id = ");
    qb.push_bind(user_id);

    qb.build_query_as::<PatientView>()
        .fetch_optional(pool)
        .await
        .map_err(|e| AppError::message(format!("Failed to load patient {id}: {e}")))?
        .ok_or_else(|| AppError::not_found(format!("Patient {id} not found.")))
}

struct ValidatedPatient {
    first_name: Option<String>,
    last_name: String,
    birthdate: Option<String>,
    profession: Option<String>,
    phone: Option<String>,
    mobile_phone: Option<String>,
    email: Option<String>,
    address: Option<String>,
    postal_code: Option<String>,
    city: String,
    country_id: i64,
    national_insurance_number: Option<String>,
    family_doctor_id: Option<i64>,
    physical_therapists_id: Option<i64>,
    osteopath_id: Option<i64>,
    legal_guardian_id: Option<i64>,
    note: Option<String>,
    diabetic: RailsBool,
    universal_healthcare_coverage: RailsBool,
    long_duration_disease: RailsBool,
    diabete_network_id: Option<i64>,
    pod_grade: Option<i64>,
}

async fn validate_country_ref(
    pool: &SqlitePool,
    country_id: Option<i64>,
    v: &mut ValidationBuilder,
) -> Result<i64, AppError> {
    match country_id {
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
                Ok(0)
            } else {
                Ok(id)
            }
        }
        _ => {
            v.push("country_id", "required", "country_id is required.");
            Ok(0)
        }
    }
}

async fn validate_practitioner_ref(
    pool: &SqlitePool,
    user_id: i64,
    field: &str,
    practitioner_id: Option<i64>,
    v: &mut ValidationBuilder,
) -> Result<Option<i64>, AppError> {
    match practitioner_id {
        Some(pid) if pid > 0 => {
            let exists: Option<i64> =
                sqlx::query_scalar("SELECT id FROM practitioners WHERE id = ? AND user_id = ?")
                    .bind(pid)
                    .bind(user_id)
                    .fetch_optional(pool)
                    .await
                    .map_err(|e| AppError::message(format!("Failed to verify {field}: {e}")))?;
            if exists.is_none() {
                v.push(
                    field,
                    "invalid_practitioner",
                    format!("Selected {field} is invalid."),
                );
                Ok(None)
            } else {
                Ok(Some(pid))
            }
        }
        Some(_) => {
            v.push(
                field,
                "invalid_practitioner",
                format!("Selected {field} is invalid."),
            );
            Ok(None)
        }
        None => Ok(None),
    }
}

async fn validate_patient_input(
    pool: &SqlitePool,
    user_id: i64,
    input: &PatientInput,
) -> Result<ValidatedPatient, AppError> {
    let mut v = ValidationBuilder::new();

    let first_name = v
        .optional_max_len("first_name", input.first_name.as_deref(), 255)
        .map(|s| titlecase_words(&s));
    let last_name = titlecase_words(&v.required_len("last_name", &input.last_name, 2, 255));
    let birthdate_raw = v.optional_max_len("birthdate", input.birthdate.as_deref(), 100);
    let birthdate = birthdate_raw.map(|raw| normalize_rails_date(&raw).unwrap_or(raw));
    let profession = v.optional_max_len("profession", input.profession.as_deref(), 255);
    let phone = v.optional_max_len("phone", input.phone.as_deref(), 255);
    let mobile_phone = v.optional_max_len("mobile_phone", input.mobile_phone.as_deref(), 255);
    let email = v.optional_max_len("email", input.email.as_deref(), 255);
    let address = v
        .optional_max_len("address", input.address.as_deref(), 255)
        .map(|s| titlecase_words(&s));
    let postal_code = v.optional_max_len("postal_code", input.postal_code.as_deref(), 255);
    let city = titlecase_words(&v.required_len("city", &input.city, 2, 255));
    let national_insurance_number = v.optional_max_len(
        "national_insurance_number",
        input.national_insurance_number.as_deref(),
        255,
    );
    let note = v.optional_max_len("note", input.note.as_deref(), 5000);

    let country_id = validate_country_ref(pool, input.country_id, &mut v).await?;
    let family_doctor_id = validate_practitioner_ref(
        pool,
        user_id,
        "family_doctor_id",
        input.family_doctor_id,
        &mut v,
    )
    .await?;
    let physical_therapists_id = validate_practitioner_ref(
        pool,
        user_id,
        "physical_therapists_id",
        input.physical_therapists_id,
        &mut v,
    )
    .await?;
    let osteopath_id =
        validate_practitioner_ref(pool, user_id, "osteopath_id", input.osteopath_id, &mut v)
            .await?;

    let pod_grade = match input.pod_grade {
        None => None,
        Some(g @ 1..=3) => Some(g),
        Some(_) => {
            v.push(
                "pod_grade",
                "invalid_pod_grade",
                "pod_grade must be 1, 2, or 3.",
            );
            None
        }
    };

    v.finish()?;

    Ok(ValidatedPatient {
        first_name,
        last_name,
        birthdate,
        profession,
        phone,
        mobile_phone,
        email,
        address,
        postal_code,
        city,
        country_id,
        national_insurance_number,
        family_doctor_id,
        physical_therapists_id,
        osteopath_id,
        legal_guardian_id: input.legal_guardian_id,
        note,
        diabetic: RailsBool(input.diabetic),
        universal_healthcare_coverage: RailsBool(input.universal_healthcare_coverage),
        long_duration_disease: RailsBool(input.long_duration_disease),
        diabete_network_id: input.diabete_network_id,
        pod_grade,
    })
}

pub async fn create_patient_inner(
    pool: &SqlitePool,
    user_id: i64,
    input: PatientInput,
) -> Result<PatientView, AppError> {
    let data = validate_patient_input(pool, user_id, &input).await?;
    let now = now_rails_timestamp();

    let res = sqlx::query(
        "INSERT INTO patients (first_name, last_name, birthdate, profession, phone, mobile_phone, email, address, postal_code, city, country_id, national_insurance_number, family_doctor_id, physical_therapists_id, osteopath_id, legal_guardian_id, note, diabetic, universal_healthcare_coverage, long_duration_disease, diabete_network_id, pod_grade, user_id, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&data.first_name)
    .bind(&data.last_name)
    .bind(&data.birthdate)
    .bind(&data.profession)
    .bind(&data.phone)
    .bind(&data.mobile_phone)
    .bind(&data.email)
    .bind(&data.address)
    .bind(&data.postal_code)
    .bind(&data.city)
    .bind(data.country_id)
    .bind(&data.national_insurance_number)
    .bind(data.family_doctor_id)
    .bind(data.physical_therapists_id)
    .bind(data.osteopath_id)
    .bind(data.legal_guardian_id)
    .bind(&data.note)
    .bind(data.diabetic)
    .bind(data.universal_healthcare_coverage)
    .bind(data.long_duration_disease)
    .bind(data.diabete_network_id)
    .bind(data.pod_grade)
    .bind(user_id)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await
    .map_err(|e| AppError::message(format!("Failed to create patient: {e}")))?;

    get_patient_inner(pool, user_id, res.last_insert_rowid()).await
}

pub async fn update_patient_inner(
    pool: &SqlitePool,
    user_id: i64,
    id: i64,
    input: PatientInput,
) -> Result<PatientView, AppError> {
    let _existing = get_patient_inner(pool, user_id, id).await?;
    let data = validate_patient_input(pool, user_id, &input).await?;
    let now = now_rails_timestamp();

    sqlx::query(
        "UPDATE patients SET first_name = ?, last_name = ?, birthdate = ?, profession = ?, phone = ?, mobile_phone = ?, email = ?, address = ?, postal_code = ?, city = ?, country_id = ?, national_insurance_number = ?, family_doctor_id = ?, physical_therapists_id = ?, osteopath_id = ?, legal_guardian_id = ?, note = ?, diabetic = ?, universal_healthcare_coverage = ?, long_duration_disease = ?, diabete_network_id = ?, pod_grade = ?, updated_at = ? WHERE id = ? AND user_id = ?",
    )
    .bind(&data.first_name)
    .bind(&data.last_name)
    .bind(&data.birthdate)
    .bind(&data.profession)
    .bind(&data.phone)
    .bind(&data.mobile_phone)
    .bind(&data.email)
    .bind(&data.address)
    .bind(&data.postal_code)
    .bind(&data.city)
    .bind(data.country_id)
    .bind(&data.national_insurance_number)
    .bind(data.family_doctor_id)
    .bind(data.physical_therapists_id)
    .bind(data.osteopath_id)
    .bind(data.legal_guardian_id)
    .bind(&data.note)
    .bind(data.diabetic)
    .bind(data.universal_healthcare_coverage)
    .bind(data.long_duration_disease)
    .bind(data.diabete_network_id)
    .bind(data.pod_grade)
    .bind(&now)
    .bind(id)
    .bind(user_id)
    .execute(pool)
    .await
    .map_err(|e| AppError::message(format!("Failed to update patient {id}: {e}")))?;

    get_patient_inner(pool, user_id, id).await
}

pub async fn delete_patient_inner(
    pool: &SqlitePool,
    user_id: i64,
    id: i64,
) -> Result<(), AppError> {
    let _existing = get_patient_inner(pool, user_id, id).await?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::message(format!("Failed to begin delete transaction: {e}")))?;

    let treatments_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM medical_treatments WHERE patient_id = ? AND user_id = ?",
    )
    .bind(id)
    .bind(user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| AppError::message(format!("Failed to verify patient treatments: {e}")))?;

    if treatments_count > 0 {
        return Err(AppError::blocked(
            "patient_has_treatments",
            "Cannot delete patient because they have existing medical treatments.",
        ));
    }

    sqlx::query("DELETE FROM prescriptions WHERE patient_id = ? AND user_id = ?")
        .bind(id)
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::message(format!("Failed to delete patient prescriptions: {e}")))?;

    sqlx::query("DELETE FROM patients WHERE id = ? AND user_id = ?")
        .bind(id)
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::message(format!("Failed to delete patient {id}: {e}")))?;

    tx.commit()
        .await
        .map_err(|e| AppError::message(format!("Failed to commit delete transaction: {e}")))?;

    Ok(())
}

pub async fn finder_patients_inner(
    pool: &SqlitePool,
    user_id: i64,
    query: &str,
    limit: Option<i64>,
) -> Result<Vec<PatientChoice>, AppError> {
    let limit = limit.unwrap_or(25).clamp(1, 100);
    let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
        "SELECT id, first_name, last_name, city, TRIM(COALESCE(first_name, '') || ' ' || COALESCE(last_name, '')) || CASE WHEN COALESCE(city, '') != '' THEN ' (' || city || ')' ELSE '' END AS label FROM patients WHERE user_id = ",
    );
    qb.push_bind(user_id);

    if !query.trim().is_empty() {
        let pat = escape_like_pattern(query);
        qb.push(" AND (LOWER(COALESCE(last_name, '')) LIKE ");
        qb.push_bind(pat.clone());
        qb.push(" ESCAPE '\\' OR LOWER(COALESCE(first_name, '')) LIKE ");
        qb.push_bind(pat);
        qb.push(" ESCAPE '\\')");
    }

    qb.push(
        " ORDER BY LOWER(COALESCE(last_name, '')) ASC, LOWER(COALESCE(first_name, '')) ASC LIMIT ",
    );
    qb.push_bind(limit);

    qb.build_query_as::<PatientChoice>()
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::message(format!("Failed to search patients: {e}")))
}

pub async fn list_practitioner_options_inner(
    pool: &SqlitePool,
    user_id: i64,
) -> Result<Vec<PractitionerOption>, AppError> {
    sqlx::query_as::<_, PractitionerOption>(
        "SELECT id, first_name, last_name, city, speciality_id FROM practitioners WHERE user_id = ? ORDER BY LOWER(COALESCE(last_name, '')) ASC, LOWER(COALESCE(first_name, '')) ASC",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::message(format!("Failed to list practitioner options: {e}")))
}
