use crate::commands::office::load_office_signature_for_pdf;
use crate::commands::patients::get_patient_inner;
use crate::commands::treatment_types::get_treatment_type_inner;
use crate::db::AppState;
use crate::error::{is_valid_email, AppError, ValidationBuilder};
use crate::models::{
    from_cents, normalize_listing_pagination, normalize_rails_date, now_rails_timestamp, to_cents,
    MedicalTreatmentType, Office, PaginatedResult, Payment, RailsDecimal,
};
use crate::pdf::{
    build_treatment_invoice_pdf, format_slip_date, write_temp_pdf, PdfLocale, PdfSignatureImage,
    TreatmentInvoiceData,
};
use serde::{Deserialize, Serialize};
use sqlx::{QueryBuilder, Sqlite, SqlitePool};
use std::path::Path;
use tauri::State;

pub const DEFAULT_TREATMENTS_PER_PAGE: i64 = 10;
pub const VALID_LOCATION_IDS: &[i64] = &[1, 2];

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct MedicalTreatmentView {
    pub id: i64,
    pub user_id: Option<i64>,
    pub patient_id: Option<i64>,
    pub patient_first_name: Option<String>,
    pub patient_last_name: Option<String>,
    pub patient_city: Option<String>,
    pub date: Option<String>,
    pub location_id: Option<i64>,
    pub medical_treatment_type_id: Option<i64>,
    pub treatment_type_name: Option<String>,
    pub treatment_type_price: Option<RailsDecimal>,
    pub price: Option<RailsDecimal>,
    pub note: Option<String>,
    pub status: Option<i64>,
    pub payments_count: i64,
    pub payments_total: RailsDecimal,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MedicalTreatmentDetail {
    pub treatment: MedicalTreatmentView,
    pub payments: Vec<Payment>,
}

#[derive(Debug, Clone, Deserialize, Default)]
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
    let app_data_dir = state.app_data_dir.clone();
    let office_for_sig = office.clone();
    let signature = tauri::async_runtime::spawn_blocking(move || {
        load_office_signature_for_pdf(&app_data_dir, &office_for_sig)
    })
    .await
    .map_err(|e| AppError::message(format!("Failed to load office signature: {e}")))?;

    let prepared =
        prepare_treatment_invoice_inner(&pool, user.id, office, id, pdf_locale, signature).await?;
    tauri::async_runtime::spawn_blocking(move || {
        let path = write_temp_pdf(&format!("treatment-invoice-{id}"), &prepared.pdf_bytes)?;
        open_apple_mail_draft(
            &prepared.recipient_email,
            &prepared.subject,
            &prepared.body,
            &path,
        )
    })
    .await
    .map_err(|e| AppError::message(format!("Failed to launch Apple Mail task: {e}")))?
}

pub async fn list_treatments_inner(
    pool: &SqlitePool,
    user_id: i64,
    filter: TreatmentFilter,
) -> Result<PaginatedResult<MedicalTreatmentView>, AppError> {
    let (page, per_page, offset) =
        normalize_listing_pagination(filter.page, filter.per_page, DEFAULT_TREATMENTS_PER_PAGE);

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

/// Computes `sum(payments.amount)` in integer cents, enforces `sum <= price`, and returns `(status)` (`1: paid` when `sum == price`, `0: unpaid` otherwise).
pub async fn compute_treatment_status_from_payments(
    pool: &SqlitePool,
    treatment_id: Option<i64>,
    price_cents: i64,
    v: &mut ValidationBuilder,
) -> Result<i64, AppError> {
    let total_payments_cents: i64 = if let Some(tid) = treatment_id {
        let amounts: Vec<RailsDecimal> =
            sqlx::query_scalar("SELECT amount FROM payments WHERE medical_treatment_id = ?")
                .bind(tid)
                .fetch_all(pool)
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

    Ok(if total_payments_cents == price_cents {
        1
    } else {
        0
    })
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

async fn validate_treatment_input(
    pool: &SqlitePool,
    user_id: i64,
    existing_treatment_id: Option<i64>,
    input: MedicalTreatmentInput,
) -> Result<ValidatedTreatment, AppError> {
    let mut v = ValidationBuilder::new();

    let patient_id = match input.patient_id {
        Some(pid) if pid > 0 => {
            let exists: Option<i64> =
                sqlx::query_scalar("SELECT id FROM patients WHERE id = ? AND user_id = ?")
                    .bind(pid)
                    .bind(user_id)
                    .fetch_optional(pool)
                    .await
                    .map_err(|e| AppError::message(format!("Failed to verify patient: {e}")))?;
            if exists.is_none() {
                v.push(
                    "patient_id",
                    "invalid_patient",
                    "Selected patient is invalid.",
                );
                0
            } else {
                pid
            }
        }
        _ => {
            v.push("patient_id", "required", "patient_id is required.");
            0
        }
    };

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

    let medical_treatment_type_id = match input.medical_treatment_type_id {
        Some(tid) if tid > 0 => {
            let exists: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM medical_treatment_types WHERE id = ? AND user_id = ?",
            )
            .bind(tid)
            .bind(user_id)
            .fetch_optional(pool)
            .await
            .map_err(|e| AppError::message(format!("Failed to verify treatment type: {e}")))?;
            if exists.is_none() {
                v.push(
                    "medical_treatment_type_id",
                    "invalid_treatment_type",
                    "Selected medical treatment type is invalid.",
                );
                0
            } else {
                tid
            }
        }
        _ => {
            v.push(
                "medical_treatment_type_id",
                "required",
                "medical_treatment_type_id is required.",
            );
            0
        }
    };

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
        compute_treatment_status_from_payments(pool, existing_treatment_id, price_cents, &mut v)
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
    let data = validate_treatment_input(pool, user_id, None, input).await?;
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
    .execute(pool)
    .await
    .map_err(|e| AppError::message(format!("Failed to create medical treatment: {e}")))?;

    get_treatment_view_inner(pool, user_id, res.last_insert_rowid()).await
}

pub async fn update_treatment_inner(
    pool: &SqlitePool,
    user_id: i64,
    id: i64,
    input: MedicalTreatmentInput,
) -> Result<MedicalTreatmentView, AppError> {
    let _existing = get_treatment_view_inner(pool, user_id, id).await?;
    let data = validate_treatment_input(pool, user_id, Some(id), input).await?;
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
    .execute(pool)
    .await
    .map_err(|e| AppError::message(format!("Failed to update medical treatment {id}: {e}")))?;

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

#[derive(Debug, Clone)]
pub struct PreparedTreatmentInvoice {
    pub recipient_email: String,
    pub subject: String,
    pub body: String,
    pub pdf_bytes: Vec<u8>,
}

pub async fn prepare_treatment_invoice_inner(
    pool: &SqlitePool,
    user_id: i64,
    office: Office,
    id: i64,
    locale: PdfLocale,
    signature: Option<PdfSignatureImage>,
) -> Result<PreparedTreatmentInvoice, AppError> {
    let detail = get_treatment_detail_inner(pool, user_id, id).await?;
    let patient_id = detail
        .treatment
        .patient_id
        .ok_or_else(|| AppError::not_found("Patient for medical treatment not found."))?;
    let patient = get_patient_inner(pool, user_id, patient_id).await?;

    let recipient_email = patient
        .email
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    if recipient_email.is_empty() || !is_valid_email(&recipient_email) {
        return Err(AppError::blocked(
            "patient_email_required",
            "Cannot send invoice because the patient does not have a valid email address.",
        ));
    }

    let patient_name = [
        patient.first_name.as_deref().unwrap_or("").trim(),
        patient.last_name.as_deref().unwrap_or("").trim(),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" ");

    let treatment_name = detail
        .treatment
        .treatment_type_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(match locale {
            PdfLocale::Fr => "Soin médical",
            PdfLocale::En => "Medical treatment",
        });

    let formatted_date = format_slip_date(detail.treatment.date.as_deref(), locale);
    let subject = match (locale, formatted_date.is_empty()) {
        (PdfLocale::Fr, true) => format!("Facture n° {id} — {treatment_name}"),
        (PdfLocale::Fr, false) => format!("Facture n° {id} — {treatment_name} ({formatted_date})"),
        (PdfLocale::En, true) => format!("Invoice #{id} — {treatment_name}"),
        (PdfLocale::En, false) => format!("Invoice #{id} — {treatment_name} ({formatted_date})"),
    };

    let greeting = match (locale, patient_name.is_empty()) {
        (PdfLocale::Fr, true) => "Bonjour,".to_string(),
        (PdfLocale::Fr, false) => format!("Bonjour {patient_name},"),
        (PdfLocale::En, true) => "Hello,".to_string(),
        (PdfLocale::En, false) => format!("Hello {patient_name},"),
    };

    let intro = match (locale, formatted_date.is_empty()) {
        (PdfLocale::Fr, true) => format!(
            "Veuillez trouver ci-joint la facture correspondant à votre soin médical ({treatment_name})."
        ),
        (PdfLocale::Fr, false) => format!(
            "Veuillez trouver ci-joint la facture correspondant à votre soin médical ({treatment_name}) du {formatted_date}."
        ),
        (PdfLocale::En, true) => format!(
            "Please find attached the invoice for your medical treatment ({treatment_name})."
        ),
        (PdfLocale::En, false) => format!(
            "Please find attached the invoice for your medical treatment ({treatment_name}) on {formatted_date}."
        ),
    };

    let office_name = office.name.as_deref().map(str::trim).unwrap_or("");
    let closing = match (locale, office_name.is_empty()) {
        (PdfLocale::Fr, true) => "Cordialement,".to_string(),
        (PdfLocale::Fr, false) => format!("Cordialement,\n{office_name}"),
        (PdfLocale::En, true) => "Best regards,".to_string(),
        (PdfLocale::En, false) => format!("Best regards,\n{office_name}"),
    };

    let body = format!("{greeting}\n\n{intro}\n\n{closing}");

    let invoice_data = TreatmentInvoiceData {
        office,
        patient,
        treatment: detail.treatment,
        payments: detail.payments,
        signature,
    };
    let pdf_bytes = build_treatment_invoice_pdf(&invoice_data, locale);

    Ok(PreparedTreatmentInvoice {
        recipient_email,
        subject,
        body,
        pdf_bytes,
    })
}

#[cfg(target_os = "macos")]
pub(crate) fn open_apple_mail_draft(
    recipient: &str,
    subject: &str,
    body: &str,
    attachment_path: &Path,
) -> Result<(), AppError> {
    const MAIL_DRAFT_SCRIPT: &str = r#"on run argv
    set recipientEmail to item 1 of argv
    set mailSubject to item 2 of argv
    set mailBody to item 3 of argv
    set attachmentPath to item 4 of argv
    set attachmentFile to POSIX file attachmentPath as alias

    tell application "Mail"
        activate
        set newMessage to make new outgoing message with properties {subject:mailSubject, content:mailBody & linefeed & linefeed, visible:true}
        tell newMessage
            make new to recipient at end of to recipients with properties {address:recipientEmail}
            make new attachment with properties {file name:attachmentFile} at after the last paragraph
        end tell
    end tell
end run"#;

    let path_str = attachment_path
        .to_str()
        .ok_or_else(|| AppError::message("Temporary PDF path is not valid UTF-8."))?;

    let output = std::process::Command::new("osascript")
        .arg("-e")
        .arg(MAIL_DRAFT_SCRIPT)
        .args([recipient, subject, body, path_str])
        .output()
        .map_err(|e| AppError::message(format!("Failed to launch Apple Mail: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let detail = if stderr.is_empty() {
            format!("osascript exited with status {}", output.status)
        } else {
            stderr
        };
        return Err(AppError::message(format!(
            "Failed to prepare email draft in Apple Mail: {detail}"
        )));
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn open_apple_mail_draft(
    _recipient: &str,
    _subject: &str,
    _body: &str,
    _attachment_path: &Path,
) -> Result<(), AppError> {
    Err(AppError::message(
        "Apple Mail integration is only supported on macOS.",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::patients::{create_patient_inner, PatientInput};
    use crate::commands::treatment_types::{create_treatment_type_inner, TreatmentTypeInput};
    use crate::db::{initialize_empty_schema_and_seed, resolve_active_user};
    use sqlx::sqlite::SqlitePoolOptions;

    async fn setup_fixture() -> (SqlitePool, i64, i64, i64) {
        let pool = SqlitePoolOptions::new()
            .connect("sqlite::memory:")
            .await
            .unwrap();
        initialize_empty_schema_and_seed(&pool).await.unwrap();
        let (user, _) = resolve_active_user(&pool, None).await.unwrap();

        let patient = create_patient_inner(
            &pool,
            user.id,
            PatientInput {
                first_name: Some("Alice".to_string()),
                last_name: "Martin".to_string(),
                birthdate: None,
                profession: None,
                phone: None,
                mobile_phone: None,
                email: None,
                address: None,
                postal_code: None,
                city: "Lyon".to_string(),
                country_id: Some(75),
                national_insurance_number: None,
                family_doctor_id: None,
                physical_therapists_id: None,
                osteopath_id: None,
                legal_guardian_id: None,
                note: None,
                diabetic: false,
                universal_healthcare_coverage: false,
                long_duration_disease: false,
                diabete_network_id: None,
                pod_grade: None,
            },
        )
        .await
        .unwrap();

        let tt = create_treatment_type_inner(
            &pool,
            user.id,
            TreatmentTypeInput {
                name: "Soin podologique".to_string(),
                price: Some(50.0),
            },
        )
        .await
        .unwrap();

        (pool, user.id, patient.id, tt.id)
    }

    #[tokio::test]
    async fn enforces_payment_sum_rule_auto_status_and_delete_guard() {
        let (pool, user_id, patient_id, tt_id) = setup_fixture().await;

        assert_eq!(
            price_finder_inner(&pool, user_id, tt_id).await.unwrap(),
            Some(50.0)
        );

        let created = create_treatment_inner(
            &pool,
            user_id,
            MedicalTreatmentInput {
                patient_id: Some(patient_id),
                date: "2026-03-10".to_string(),
                location_id: Some(1),
                medical_treatment_type_id: Some(tt_id),
                price: Some(50.0),
                note: Some("First visit".to_string()),
            },
        )
        .await
        .unwrap();
        assert_eq!(created.status, Some(0)); // unpaid when payments == 0 and price == 50

        // Add partial payment of 20.00 -> still unpaid on update
        sqlx::query(
            "INSERT INTO payments (medical_treatment_id, paid_at, payment_type, amount, user_id) VALUES (?, '2026-03-10', 1, 20.0, ?)",
        )
        .bind(created.id)
        .bind(user_id)
        .execute(&pool)
        .await
        .unwrap();

        let still_unpaid = update_treatment_inner(
            &pool,
            user_id,
            created.id,
            MedicalTreatmentInput {
                patient_id: Some(patient_id),
                date: "2026-03-10".to_string(),
                location_id: Some(1),
                medical_treatment_type_id: Some(tt_id),
                price: Some(50.0),
                note: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(still_unpaid.status, Some(0));
        assert_eq!(still_unpaid.payments_count, 1);

        // Cannot delete when payments_count > 0
        let blocked = delete_treatment_inner(&pool, user_id, created.id)
            .await
            .unwrap_err();
        assert!(matches!(
            blocked,
            AppError::Blocked { ref code, .. } if code == "treatment_has_payments"
        ));

        // Add second payment of 30.00 (total 50.00) -> status auto-updates to 1 (paid)
        sqlx::query(
            "INSERT INTO payments (medical_treatment_id, paid_at, payment_type, amount, user_id) VALUES (?, '2026-03-11', 2, 30.0, ?)",
        )
        .bind(created.id)
        .bind(user_id)
        .execute(&pool)
        .await
        .unwrap();

        let now_paid = update_treatment_inner(
            &pool,
            user_id,
            created.id,
            MedicalTreatmentInput {
                patient_id: Some(patient_id),
                date: "2026-03-10".to_string(),
                location_id: Some(2),
                medical_treatment_type_id: Some(tt_id),
                price: Some(50.0),
                note: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(now_paid.status, Some(1));
        assert_eq!(now_paid.location_id, Some(2));

        // Lowering price below sum(payments.amount) (50.00 > 45.00) is rejected
        let exceed_err = update_treatment_inner(
            &pool,
            user_id,
            created.id,
            MedicalTreatmentInput {
                patient_id: Some(patient_id),
                date: "2026-03-10".to_string(),
                location_id: Some(2),
                medical_treatment_type_id: Some(tt_id),
                price: Some(45.0),
                note: None,
            },
        )
        .await
        .unwrap_err();
        assert!(exceed_err
            .validation_errors()
            .unwrap()
            .iter()
            .any(|f| f.field == "price" && f.code == "payments_exceed_price"));

        // Raising price above sum(payments.amount) reverts status to 0 (unpaid)
        let reverted = update_treatment_inner(
            &pool,
            user_id,
            created.id,
            MedicalTreatmentInput {
                patient_id: Some(patient_id),
                date: "2026-03-10".to_string(),
                location_id: Some(2),
                medical_treatment_type_id: Some(tt_id),
                price: Some(60.0),
                note: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(reverted.status, Some(0));

        // Zero-price treatment with 0 payments is immediately paid (0 == 0)
        let free_treatment = create_treatment_inner(
            &pool,
            user_id,
            MedicalTreatmentInput {
                patient_id: Some(patient_id),
                date: "2026-03-15".to_string(),
                location_id: Some(1),
                medical_treatment_type_id: Some(tt_id),
                price: Some(0.0),
                note: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(free_treatment.status, Some(1));

        // Filtering by date range and status
        let filtered = list_treatments_inner(
            &pool,
            user_id,
            TreatmentFilter {
                patient_id: Some(patient_id),
                date_gteq: Some("2026-03-12".to_string()),
                date_lteq: Some("2026-03-20".to_string()),
                status: Some(1),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(filtered.total, 2);
        assert_eq!(filtered.filtered_total, 1);
        assert_eq!(filtered.items[0].id, free_treatment.id);

        // Unpaid treatment with 0 payments deletes cleanly
        delete_treatment_inner(&pool, user_id, free_treatment.id)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn prepares_treatment_invoice_and_enforces_valid_patient_email_guard() {
        let (pool, user_id, patient_without_email, tt_id) = setup_fixture().await;
        let (_, office) = resolve_active_user(&pool, Some(user_id)).await.unwrap();

        let t_no_email = create_treatment_inner(
            &pool,
            user_id,
            MedicalTreatmentInput {
                patient_id: Some(patient_without_email),
                date: "2026-04-05".to_string(),
                location_id: Some(1),
                medical_treatment_type_id: Some(tt_id),
                price: Some(50.0),
                note: None,
            },
        )
        .await
        .unwrap();

        // Patient without email must be rejected with structured Blocked error
        let missing_err = prepare_treatment_invoice_inner(
            &pool,
            user_id,
            office.clone(),
            t_no_email.id,
            PdfLocale::Fr,
            None,
        )
        .await
        .unwrap_err();
        assert!(matches!(
            missing_err,
            AppError::Blocked { ref code, .. } if code == "patient_email_required"
        ));

        // Patient with invalid email must also be rejected
        sqlx::query("UPDATE patients SET email = ? WHERE id = ?")
            .bind("not-an-email")
            .bind(patient_without_email)
            .execute(&pool)
            .await
            .unwrap();
        let invalid_err = prepare_treatment_invoice_inner(
            &pool,
            user_id,
            office.clone(),
            t_no_email.id,
            PdfLocale::En,
            None,
        )
        .await
        .unwrap_err();
        assert!(matches!(
            invalid_err,
            AppError::Blocked { ref code, .. } if code == "patient_email_required"
        ));

        // Patient with valid email prepares localized subject/body and PDF bytes
        let patient_with_email = create_patient_inner(
            &pool,
            user_id,
            PatientInput {
                first_name: Some("Claire".to_string()),
                last_name: "Bernard".to_string(),
                birthdate: None,
                profession: None,
                phone: None,
                mobile_phone: None,
                email: Some("claire.bernard@example.fr".to_string()),
                address: Some("8 Rue Garibaldi".to_string()),
                postal_code: Some("69006".to_string()),
                city: "Lyon".to_string(),
                country_id: Some(75),
                national_insurance_number: None,
                family_doctor_id: None,
                physical_therapists_id: None,
                osteopath_id: None,
                legal_guardian_id: None,
                note: None,
                diabetic: false,
                universal_healthcare_coverage: false,
                long_duration_disease: false,
                diabete_network_id: None,
                pod_grade: None,
            },
        )
        .await
        .unwrap();

        let t_ok = create_treatment_inner(
            &pool,
            user_id,
            MedicalTreatmentInput {
                patient_id: Some(patient_with_email.id),
                date: "2026-04-05".to_string(),
                location_id: Some(1),
                medical_treatment_type_id: Some(tt_id),
                price: Some(50.0),
                note: None,
            },
        )
        .await
        .unwrap();

        let mut named_office = office;
        named_office.name = Some("Cabinet Lyon".to_string());

        let prepared_fr = prepare_treatment_invoice_inner(
            &pool,
            user_id,
            named_office.clone(),
            t_ok.id,
            PdfLocale::Fr,
            None,
        )
        .await
        .unwrap();
        assert_eq!(prepared_fr.recipient_email, "claire.bernard@example.fr");
        assert!(prepared_fr.subject.contains("Facture"));
        assert!(prepared_fr.subject.contains("Soin podologique"));
        assert!(prepared_fr.body.contains("Bonjour Claire Bernard,"));
        assert!(prepared_fr.body.contains("Cabinet Lyon"));
        assert!(prepared_fr.pdf_bytes.starts_with(b"%PDF-1.4\n"));

        let prepared_en = prepare_treatment_invoice_inner(
            &pool,
            user_id,
            named_office,
            t_ok.id,
            PdfLocale::En,
            None,
        )
        .await
        .unwrap();
        assert!(prepared_en.subject.contains("Invoice"));
        assert!(prepared_en.body.contains("Hello Claire Bernard,"));
        assert!(prepared_en.pdf_bytes.starts_with(b"%PDF-1.4\n"));

        // Non-owned user cannot prepare invoice
        let other_user_err = prepare_treatment_invoice_inner(
            &pool,
            user_id + 999,
            Office {
                id: 1,
                ..Default::default()
            },
            t_ok.id,
            PdfLocale::En,
            None,
        )
        .await
        .unwrap_err();
        assert!(matches!(other_user_err, AppError::NotFound { .. }));
    }
}
