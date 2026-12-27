mod invoice;
#[cfg(test)]
mod tests;

pub use crate::models::MedicalTreatmentView;
pub use invoice::{
    prepare_treatment_invoice_inner, prepare_treatment_invoice_message_inner,
    prepare_treatment_invoice_message_preview_inner, PreparedTreatmentInvoice,
    PreparedTreatmentInvoiceMessage,
};

use crate::commands::office::load_office_signature_async;
use crate::commands::treatment_types::get_treatment_type_inner;
use crate::db::AppState;
use crate::error::{AppError, ValidationBuilder};
use crate::models::{
    from_cents, normalize_pagination, normalize_rails_date, now_rails_timestamp, to_cents,
    MedicalTreatmentType, PaginatedResult, Payment, RailsDecimal, MAX_LISTING_PER_PAGE,
};
use crate::pdf::PdfLocale;
use crate::platform::{send_pdf_apple_message, send_pdf_mail_draft, PreparedMessagePreview};
use serde::{Deserialize, Serialize};
use sqlx::{QueryBuilder, Sqlite, SqliteConnection, SqlitePool};
use tauri::State;

pub const DEFAULT_TREATMENTS_PER_PAGE: i64 = 10;
pub const VALID_LOCATION_IDS: &[i64] = &[1, 2];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MedicalTreatmentDetail {
    pub treatment: MedicalTreatmentView,
    pub payments: Vec<Payment>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct TreatmentFilter {
    pub page: Option<i64>,
    pub per_page: Option<i64>,
    pub patient_id: Option<i64>,
    pub medical_treatment_type_id: Option<i64>,
    pub date_gteq: Option<String>,
    pub date_lteq: Option<String>,
    pub location_id: Option<i64>,
    pub status: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MedicalTreatmentInput {
    pub patient_id: Option<i64>,
    pub date: String,
    pub location_id: Option<i64>,
    pub medical_treatment_type_id: Option<i64>,
    pub price: Option<f64>,
    pub note: Option<String>,
}

const TREATMENT_SELECT_SQL: &str = "
SELECT
    mt.id,
    mt.user_id,
    mt.patient_id,
    p.first_name AS patient_first_name,
    p.last_name AS patient_last_name,
    p.city AS patient_city,
    mt.date,
    mt.location_id,
    mt.medical_treatment_type_id,
    mtt.name AS treatment_type_name,
    mtt.price AS treatment_type_price,
    mt.price,
    mt.note,
    mt.status,
    COALESCE(pay.cnt, 0) AS payments_count,
    COALESCE(pay.total_amount, 0.0) AS payments_total,
    mt.created_at,
    mt.updated_at
FROM medical_treatments mt
LEFT JOIN patients p ON p.id = mt.patient_id
LEFT JOIN medical_treatment_types mtt ON mtt.id = mt.medical_treatment_type_id
LEFT JOIN (
    SELECT medical_treatment_id, COUNT(*) AS cnt, COALESCE(SUM(amount), 0.0) AS total_amount
    FROM payments
    GROUP BY medical_treatment_id
) pay ON pay.medical_treatment_id = mt.id
WHERE mt.user_id = ";

#[tauri::command]
pub async fn list_treatments(
    filter: TreatmentFilter,
    state: State<'_, AppState>,
) -> Result<PaginatedResult<MedicalTreatmentView>, AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    list_treatments_inner(&pool, user.id, filter).await
}

#[tauri::command]
pub async fn get_treatment(
    id: i64,
    state: State<'_, AppState>,
) -> Result<MedicalTreatmentDetail, AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    get_treatment_detail_inner(&pool, user.id, id).await
}

#[tauri::command]
pub async fn create_treatment(
    input: MedicalTreatmentInput,
    state: State<'_, AppState>,
) -> Result<MedicalTreatmentView, AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    create_treatment_inner(&pool, user.id, input).await
}

#[tauri::command]
pub async fn update_treatment(
    id: i64,
    input: MedicalTreatmentInput,
    state: State<'_, AppState>,
) -> Result<MedicalTreatmentView, AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    update_treatment_inner(&pool, user.id, id, input).await
}

#[tauri::command]
pub async fn delete_treatment(id: i64, state: State<'_, AppState>) -> Result<(), AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    delete_treatment_inner(&pool, user.id, id).await
}

#[tauri::command]
pub async fn price_finder(
    medical_treatment_type_id: i64,
    state: State<'_, AppState>,
) -> Result<Option<f64>, AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    price_finder_inner(&pool, user.id, medical_treatment_type_id).await
}

#[tauri::command]
pub async fn list_treatment_type_options(
    state: State<'_, AppState>,
) -> Result<Vec<MedicalTreatmentType>, AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    list_treatment_type_options_inner(&pool, user.id).await
}

#[tauri::command]
pub async fn send_treatment_invoice_mail(
    id: i64,
    locale: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let (pool, user, office) = state.require_active_context().await?;
    let pdf_locale = PdfLocale::from_opt(locale.as_deref());
    let signature = load_office_signature_async(&state.app_data_dir, &office).await?;

    let prepared =
        prepare_treatment_invoice_inner(&pool, user.id, office, id, pdf_locale, signature).await?;
    send_pdf_mail_draft(
        format!("treatment-invoice-{id}"),
        prepared.recipient_email,
        prepared.subject,
        prepared.body,
        prepared.pdf_bytes,
    )
    .await
}

#[tauri::command]
pub async fn prepare_treatment_invoice_message(
    id: i64,
    locale: Option<String>,
    state: State<'_, AppState>,
) -> Result<PreparedMessagePreview, AppError> {
    let (pool, user, office) = state.require_active_context().await?;
    let pdf_locale = PdfLocale::from_opt(locale.as_deref());

    prepare_treatment_invoice_message_preview_inner(&pool, user.id, office, id, pdf_locale).await
}

#[tauri::command]
pub async fn send_treatment_invoice_message(
    id: i64,
    locale: Option<String>,
    message_body: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let (pool, user, office) = state.require_active_context().await?;
    let pdf_locale = PdfLocale::from_opt(locale.as_deref());
    let signature = load_office_signature_async(&state.app_data_dir, &office).await?;

    let prepared = prepare_treatment_invoice_message_inner(
        &pool,
        user.id,
        office,
        id,
        pdf_locale,
        signature,
        message_body.as_deref(),
    )
    .await?;
    send_pdf_apple_message(
        format!("treatment-invoice-{id}"),
        prepared.attachment_name,
        prepared.recipient_phone,
        prepared.body,
        prepared.pdf_bytes,
    )
    .await
}

pub async fn list_treatments_inner(
    pool: &SqlitePool,
    user_id: i64,
    filter: TreatmentFilter,
) -> Result<PaginatedResult<MedicalTreatmentView>, AppError> {
    let (page, per_page, offset) = normalize_pagination(
        filter.page,
        filter.per_page,
        DEFAULT_TREATMENTS_PER_PAGE,
        MAX_LISTING_PER_PAGE,
    );

    let mut total_qb: QueryBuilder<Sqlite> =
        QueryBuilder::new("SELECT COUNT(*) FROM medical_treatments mt WHERE mt.user_id = ");
    total_qb.push_bind(user_id);
    if let Some(pid) = filter.patient_id {
        total_qb.push(" AND mt.patient_id = ");
        total_qb.push_bind(pid);
    }
    let total: i64 = total_qb
        .build_query_scalar()
        .fetch_one(pool)
        .await
        .map_err(|e| AppError::message(format!("Failed to count treatments: {e}")))?;

    let mut count_qb: QueryBuilder<Sqlite> =
        QueryBuilder::new("SELECT COUNT(*) FROM medical_treatments mt WHERE mt.user_id = ");
    count_qb.push_bind(user_id);
    apply_treatment_filters(&mut count_qb, &filter);

    let filtered_total: i64 = count_qb
        .build_query_scalar()
        .fetch_one(pool)
        .await
        .map_err(|e| AppError::message(format!("Failed to count filtered treatments: {e}")))?;

    let mut list_qb: QueryBuilder<Sqlite> = QueryBuilder::new(TREATMENT_SELECT_SQL);
    list_qb.push_bind(user_id);
    apply_treatment_filters(&mut list_qb, &filter);
    list_qb.push(" ORDER BY mt.date DESC, mt.id DESC LIMIT ");
    list_qb.push_bind(per_page);
    list_qb.push(" OFFSET ");
    list_qb.push_bind(offset);

    let items: Vec<MedicalTreatmentView> = list_qb
        .build_query_as()
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::message(format!("Failed to list treatments: {e}")))?;

    Ok(PaginatedResult {
        items,
        page,
        per_page,
        filtered_total,
        total,
    })
}

fn apply_treatment_filters(qb: &mut QueryBuilder<Sqlite>, filter: &TreatmentFilter) {
    if let Some(patient_id) = filter.patient_id {
        qb.push(" AND mt.patient_id = ");
        qb.push_bind(patient_id);
    }
    if let Some(type_id) = filter.medical_treatment_type_id {
        qb.push(" AND mt.medical_treatment_type_id = ");
        qb.push_bind(type_id);
    }
    if let Some(ref gteq) = filter.date_gteq {
        if let Some(norm) = normalize_rails_date(gteq) {
            qb.push(" AND SUBSTR(COALESCE(mt.date, ''), 1, 10) >= ");
            qb.push_bind(norm);
        }
    }
    if let Some(ref lteq) = filter.date_lteq {
        if let Some(norm) = normalize_rails_date(lteq) {
            qb.push(" AND SUBSTR(COALESCE(mt.date, ''), 1, 10) <= ");
            qb.push_bind(norm);
        }
    }
    if let Some(location_id) = filter.location_id {
        qb.push(" AND mt.location_id = ");
        qb.push_bind(location_id);
    }
    if let Some(status) = filter.status {
        qb.push(" AND COALESCE(mt.status, 0) = ");
        qb.push_bind(status);
    }
}

pub async fn get_treatment_view_inner(
    pool: &SqlitePool,
    user_id: i64,
    id: i64,
) -> Result<MedicalTreatmentView, AppError> {
    let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(TREATMENT_SELECT_SQL);
    qb.push_bind(user_id);
    qb.push(" AND mt.id = ");
    qb.push_bind(id);

    qb.build_query_as::<MedicalTreatmentView>()
        .fetch_optional(pool)
        .await
        .map_err(|e| AppError::message(format!("Failed to load treatment {id}: {e}")))?
        .ok_or_else(|| AppError::not_found(format!("Medical treatment {id} not found.")))
}

pub async fn get_treatment_detail_inner(
    pool: &SqlitePool,
    user_id: i64,
    id: i64,
) -> Result<MedicalTreatmentDetail, AppError> {
    let treatment = get_treatment_view_inner(pool, user_id, id).await?;
    let payments = sqlx::query_as::<_, Payment>(
        "SELECT id, medical_treatment_id, paid_at, payment_type, amount, user_id, bank_deposit_id, created_at, updated_at FROM payments WHERE medical_treatment_id = ? ORDER BY paid_at DESC, id DESC",
    )
    .bind(id)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::message(format!("Failed to load payments for treatment {id}: {e}")))?;

    Ok(MedicalTreatmentDetail {
        treatment,
        payments,
    })
}

pub async fn price_finder_inner(
    pool: &SqlitePool,
    user_id: i64,
    medical_treatment_type_id: i64,
) -> Result<Option<f64>, AppError> {
    let tt = get_treatment_type_inner(pool, user_id, medical_treatment_type_id).await?;
    Ok(tt.price.map(|p| p.0))
}

pub async fn list_treatment_type_options_inner(
    pool: &SqlitePool,
    user_id: i64,
) -> Result<Vec<MedicalTreatmentType>, AppError> {
    sqlx::query_as::<_, MedicalTreatmentType>(
        "SELECT id, name, price, user_id, created_at, updated_at FROM medical_treatment_types WHERE user_id = ? ORDER BY LOWER(COALESCE(name, '')) ASC",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::message(format!("Failed to list treatment type options: {e}")))
}

/// Computes `sum(payments.amount)` in integer cents, enforces `sum <= price`, and returns `status` (`1: paid` when `sum == price`, `0: unpaid` otherwise).
pub async fn compute_treatment_status_from_payments(
    conn: &mut SqliteConnection,
    treatment_id: Option<i64>,
    price_cents: i64,
    v: &mut ValidationBuilder,
) -> Result<i64, AppError> {
    let total_payments_cents: i64 = if let Some(tid) = treatment_id {
        let amounts: Vec<RailsDecimal> =
            sqlx::query_scalar("SELECT amount FROM payments WHERE medical_treatment_id = ?")
                .bind(tid)
                .fetch_all(&mut *conn)
                .await
                .map_err(|e| AppError::message(format!("Failed to sum payments: {e}")))?;
        amounts.iter().map(|a| to_cents(a.0)).sum()
    } else {
        0
    };

    if total_payments_cents > price_cents {
        v.push(
            "price",
            "payments_exceed_price",
            "Total payments cannot exceed treatment price.",
        );
    }

    Ok(i64::from(total_payments_cents == price_cents))
}

struct ValidatedTreatment {
    patient_id: i64,
    date: String,
    location_id: i64,
    medical_treatment_type_id: i64,
    price: f64,
    note: Option<String>,
    status: i64,
}

struct OwnedFkSpec<'a> {
    query: &'static str,
    id: Option<i64>,
    field: &'a str,
    invalid_code: &'a str,
    invalid_msg: &'a str,
}

async fn verify_owned_fk(
    conn: &mut SqliteConnection,
    user_id: i64,
    spec: OwnedFkSpec<'_>,
    v: &mut ValidationBuilder,
) -> Result<i64, AppError> {
    match spec.id {
        Some(target_id) if target_id > 0 => {
            let exists: Option<i64> = sqlx::query_scalar(spec.query)
                .bind(target_id)
                .bind(user_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(|e| AppError::message(format!("Failed to verify {}: {e}", spec.field)))?;
            if exists.is_none() {
                v.push(spec.field, spec.invalid_code, spec.invalid_msg);
                Ok(0)
            } else {
                Ok(target_id)
            }
        }
        _ => {
            v.push(
                spec.field,
                "required",
                format!("{} is required.", spec.field),
            );
            Ok(0)
        }
    }
}

async fn validate_treatment_input(
    conn: &mut SqliteConnection,
    user_id: i64,
    existing_treatment_id: Option<i64>,
    input: &MedicalTreatmentInput,
) -> Result<ValidatedTreatment, AppError> {
    let mut v = ValidationBuilder::new();

    let patient_id = verify_owned_fk(
        conn,
        user_id,
        OwnedFkSpec {
            query: "SELECT id FROM patients WHERE id = ? AND user_id = ?",
            id: input.patient_id,
            field: "patient_id",
            invalid_code: "invalid_patient",
            invalid_msg: "Selected patient is invalid.",
        },
        &mut v,
    )
    .await?;

    let date = if input.date.trim().is_empty() {
        v.push("date", "required", "date is required.");
        String::new()
    } else if let Some(norm) = normalize_rails_date(&input.date) {
        norm
    } else {
        v.push(
            "date",
            "invalid_date",
            "date must be a valid YYYY-MM-DD date.",
        );
        String::new()
    };

    let location_id = match input.location_id {
        Some(loc) if VALID_LOCATION_IDS.contains(&loc) => loc,
        Some(_) => {
            v.push(
                "location_id",
                "invalid_location",
                "location_id must be 1 (Office) or 2 (Home).",
            );
            0
        }
        None => {
            v.push("location_id", "required", "location_id is required.");
            0
        }
    };

    let medical_treatment_type_id = verify_owned_fk(
        conn,
        user_id,
        OwnedFkSpec {
            query: "SELECT id FROM medical_treatment_types WHERE id = ? AND user_id = ?",
            id: input.medical_treatment_type_id,
            field: "medical_treatment_type_id",
            invalid_code: "invalid_treatment_type",
            invalid_msg: "Selected medical treatment type is invalid.",
        },
        &mut v,
    )
    .await?;

    let (price, price_cents) = match input.price {
        Some(p) if p.is_finite() && p >= 0.0 => {
            let cents = to_cents(p);
            (from_cents(cents), cents)
        }
        Some(_) => {
            v.push(
                "price",
                "invalid_price",
                "price must be a valid non-negative number.",
            );
            (0.0, 0)
        }
        None => {
            v.push("price", "required", "price is required.");
            (0.0, 0)
        }
    };

    let note = v.optional_max_len("note", input.note.as_deref(), 5000);

    let status =
        compute_treatment_status_from_payments(conn, existing_treatment_id, price_cents, &mut v)
            .await?;

    v.finish()?;

    Ok(ValidatedTreatment {
        patient_id,
        date,
        location_id,
        medical_treatment_type_id,
        price,
        note,
        status,
    })
}

pub async fn create_treatment_inner(
    pool: &SqlitePool,
    user_id: i64,
    input: MedicalTreatmentInput,
) -> Result<MedicalTreatmentView, AppError> {
    let mut tx = pool.begin().await.map_err(|e| {
        AppError::message(format!("Failed to begin treatment create transaction: {e}"))
    })?;
    let data = validate_treatment_input(&mut tx, user_id, None, &input).await?;
    let now = now_rails_timestamp();

    let res = sqlx::query(
        "INSERT INTO medical_treatments (user_id, patient_id, date, location_id, medical_treatment_type_id, price, note, status, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(user_id)
    .bind(data.patient_id)
    .bind(&data.date)
    .bind(data.location_id)
    .bind(data.medical_treatment_type_id)
    .bind(data.price)
    .bind(&data.note)
    .bind(data.status)
    .bind(&now)
    .bind(&now)
    .execute(&mut *tx)
    .await
    .map_err(|e| AppError::message(format!("Failed to create medical treatment: {e}")))?;

    let new_id = res.last_insert_rowid();
    tx.commit().await.map_err(|e| {
        AppError::message(format!(
            "Failed to commit treatment create transaction: {e}"
        ))
    })?;

    get_treatment_view_inner(pool, user_id, new_id).await
}

pub async fn update_treatment_inner(
    pool: &SqlitePool,
    user_id: i64,
    id: i64,
    input: MedicalTreatmentInput,
) -> Result<MedicalTreatmentView, AppError> {
    let mut tx = pool.begin().await.map_err(|e| {
        AppError::message(format!("Failed to begin treatment update transaction: {e}"))
    })?;

    let exists: Option<i64> =
        sqlx::query_scalar("SELECT id FROM medical_treatments WHERE id = ? AND user_id = ?")
            .bind(id)
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| AppError::message(format!("Failed to load treatment {id}: {e}")))?;

    if exists.is_none() {
        return Err(AppError::not_found(format!(
            "Medical treatment {id} not found."
        )));
    }

    let data = validate_treatment_input(&mut tx, user_id, Some(id), &input).await?;
    let now = now_rails_timestamp();

    sqlx::query(
        "UPDATE medical_treatments SET patient_id = ?, date = ?, location_id = ?, medical_treatment_type_id = ?, price = ?, note = ?, status = ?, updated_at = ? WHERE id = ? AND user_id = ?",
    )
    .bind(data.patient_id)
    .bind(&data.date)
    .bind(data.location_id)
    .bind(data.medical_treatment_type_id)
    .bind(data.price)
    .bind(&data.note)
    .bind(data.status)
    .bind(&now)
    .bind(id)
    .bind(user_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| AppError::message(format!("Failed to update medical treatment {id}: {e}")))?;

    tx.commit().await.map_err(|e| {
        AppError::message(format!(
            "Failed to commit treatment update transaction: {e}"
        ))
    })?;

    get_treatment_view_inner(pool, user_id, id).await
}

pub async fn delete_treatment_inner(
    pool: &SqlitePool,
    user_id: i64,
    id: i64,
) -> Result<(), AppError> {
    let _existing = get_treatment_view_inner(pool, user_id, id).await?;

    let payments_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM payments WHERE medical_treatment_id = ?")
            .bind(id)
            .fetch_one(pool)
            .await
            .map_err(|e| AppError::message(format!("Failed to verify payments: {e}")))?;

    if payments_count > 0 {
        return Err(AppError::blocked(
            "treatment_has_payments",
            "Cannot delete medical treatment because it has existing payments.",
        ));
    }

    sqlx::query("DELETE FROM medical_treatments WHERE id = ? AND user_id = ?")
        .bind(id)
        .bind(user_id)
        .execute(pool)
        .await
        .map_err(|e| AppError::message(format!("Failed to delete medical treatment {id}: {e}")))?;

    Ok(())
}
