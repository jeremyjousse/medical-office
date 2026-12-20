mod listing;
mod mutations;
#[cfg(test)]
mod tests;

pub use crate::models::{
    PaymentListingDayGroup, PaymentListingFilter, PaymentListingResult, PaymentTypeTotal,
    PaymentView,
};
pub use listing::list_payment_listing_inner;
pub use mutations::{create_payment_inner, delete_payment_inner, update_payment_inner};

use crate::db::AppState;
use crate::error::AppError;
use crate::models::{
    normalize_pagination, normalize_rails_date, PaginatedResult, PaymentBankCheck, RailsDecimal,
    MAX_LISTING_PER_PAGE,
};
use crate::platform::open_temp_pdf_in_viewer;
use serde::{Deserialize, Serialize};
use sqlx::{QueryBuilder, Sqlite, SqlitePool};
use tauri::State;

pub const DEFAULT_PAYMENTS_PER_PAGE: i64 = 10;
pub const VALID_PAYMENT_TYPES: &[i64] = &[1, 2, 3, 4];

#[derive(Debug, Clone, sqlx::FromRow)]
pub(super) struct PaymentJoinedRow {
    pub id: i64,
    pub medical_treatment_id: Option<i64>,
    pub paid_at: Option<String>,
    pub payment_type: Option<i64>,
    pub amount: Option<RailsDecimal>,
    pub user_id: Option<i64>,
    pub bank_deposit_id: Option<i64>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub patient_id: Option<i64>,
    pub patient_first_name: Option<String>,
    pub patient_last_name: Option<String>,
    pub treatment_type_name: Option<String>,
    pub treatment_date: Option<String>,
    pub treatment_price: Option<RailsDecimal>,
    pub check_id: Option<i64>,
    pub check_account_owner: Option<String>,
    pub check_bank_name: Option<String>,
    pub check_number: Option<String>,
    pub check_amount: Option<RailsDecimal>,
    pub check_status: Option<i64>,
    pub check_bank_deposit_id: Option<i64>,
    pub check_payment_id: Option<i64>,
    pub check_user_id: Option<i64>,
    pub check_created_at: Option<String>,
    pub check_updated_at: Option<String>,
}

impl From<PaymentJoinedRow> for PaymentView {
    fn from(r: PaymentJoinedRow) -> Self {
        let payment_bank_check = r.check_id.map(|cid| PaymentBankCheck {
            id: cid,
            account_owner: r.check_account_owner,
            bank_name: r.check_bank_name,
            check_number: r.check_number,
            amount: r.check_amount,
            status: r.check_status,
            bank_deposit_id: r.check_bank_deposit_id,
            payment_id: r.check_payment_id,
            user_id: r.check_user_id,
            created_at: r.check_created_at,
            updated_at: r.check_updated_at,
        });

        Self {
            id: r.id,
            medical_treatment_id: r.medical_treatment_id,
            paid_at: r.paid_at,
            payment_type: r.payment_type,
            amount: r.amount,
            user_id: r.user_id,
            bank_deposit_id: r.bank_deposit_id,
            created_at: r.created_at,
            updated_at: r.updated_at,
            patient_id: r.patient_id,
            patient_first_name: r.patient_first_name,
            patient_last_name: r.patient_last_name,
            treatment_type_name: r.treatment_type_name,
            treatment_date: r.treatment_date,
            treatment_price: r.treatment_price,
            payment_bank_check,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct PaymentFilter {
    pub page: Option<i64>,
    pub per_page: Option<i64>,
    pub paid_at_gteq: Option<String>,
    pub paid_at_lteq: Option<String>,
    pub payment_type: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PaymentBankCheckInput {
    pub account_owner: String,
    pub bank_name: String,
    pub check_number: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PaymentInput {
    pub medical_treatment_id: Option<i64>,
    pub paid_at: String,
    pub payment_type: Option<i64>,
    pub amount: Option<f64>,
    pub payment_bank_check: Option<PaymentBankCheckInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct MedicalTreatmentOption {
    pub id: i64,
    pub patient_id: Option<i64>,
    pub patient_first_name: Option<String>,
    pub patient_last_name: Option<String>,
    pub treatment_type_name: Option<String>,
    pub date: Option<String>,
    pub price: Option<RailsDecimal>,
    pub status: Option<i64>,
}

pub(super) const PAYMENT_SELECT_SQL: &str = "
SELECT
    pay.id,
    pay.medical_treatment_id,
    pay.paid_at,
    pay.payment_type,
    pay.amount,
    pay.user_id,
    pay.bank_deposit_id,
    pay.created_at,
    pay.updated_at,
    mt.patient_id,
    p.first_name AS patient_first_name,
    p.last_name AS patient_last_name,
    mtt.name AS treatment_type_name,
    mt.date AS treatment_date,
    mt.price AS treatment_price,
    pbc.id AS check_id,
    pbc.account_owner AS check_account_owner,
    pbc.bank_name AS check_bank_name,
    pbc.check_number AS check_number,
    pbc.amount AS check_amount,
    pbc.status AS check_status,
    pbc.bank_deposit_id AS check_bank_deposit_id,
    pbc.payment_id AS check_payment_id,
    pbc.user_id AS check_user_id,
    pbc.created_at AS check_created_at,
    pbc.updated_at AS check_updated_at
FROM payments pay
LEFT JOIN medical_treatments mt ON mt.id = pay.medical_treatment_id
LEFT JOIN patients p ON p.id = mt.patient_id
LEFT JOIN medical_treatment_types mtt ON mtt.id = mt.medical_treatment_type_id
LEFT JOIN payment_bank_checks pbc ON pbc.payment_id = pay.id
WHERE pay.user_id = ";

#[tauri::command]
pub async fn list_payments(
    filter: PaymentFilter,
    state: State<'_, AppState>,
) -> Result<PaginatedResult<PaymentView>, AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    list_payments_inner(&pool, user.id, filter).await
}

#[tauri::command]
pub async fn list_payment_listing(
    filter: PaymentListingFilter,
    state: State<'_, AppState>,
) -> Result<PaymentListingResult, AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    list_payment_listing_inner(&pool, user.id, filter).await
}

#[tauri::command]
pub async fn open_payment_listing_pdf(
    filter: PaymentListingFilter,
    locale: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    let listing = list_payment_listing_inner(&pool, user.id, filter.clone()).await?;
    let bytes = crate::pdf::build_payment_listing_pdf(
        &listing,
        &filter,
        crate::pdf::PdfLocale::from_opt(locale.as_deref()),
    );
    open_temp_pdf_in_viewer("payment-listing".to_string(), bytes).await
}

#[tauri::command]
pub async fn get_payment(id: i64, state: State<'_, AppState>) -> Result<PaymentView, AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    get_payment_inner(&pool, user.id, id).await
}

#[tauri::command]
pub async fn create_payment(
    input: PaymentInput,
    state: State<'_, AppState>,
) -> Result<PaymentView, AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    create_payment_inner(&pool, user.id, input).await
}

#[tauri::command]
pub async fn update_payment(
    id: i64,
    input: PaymentInput,
    state: State<'_, AppState>,
) -> Result<PaymentView, AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    update_payment_inner(&pool, user.id, id, input).await
}

#[tauri::command]
pub async fn delete_payment(id: i64, state: State<'_, AppState>) -> Result<(), AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    delete_payment_inner(&pool, user.id, id).await
}

#[tauri::command]
pub async fn list_treatment_options_for_payment(
    state: State<'_, AppState>,
) -> Result<Vec<MedicalTreatmentOption>, AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    list_treatment_options_for_payment_inner(&pool, user.id).await
}

pub async fn list_payments_inner(
    pool: &SqlitePool,
    user_id: i64,
    filter: PaymentFilter,
) -> Result<PaginatedResult<PaymentView>, AppError> {
    let (page, per_page, offset) = normalize_pagination(
        filter.page,
        filter.per_page,
        DEFAULT_PAYMENTS_PER_PAGE,
        MAX_LISTING_PER_PAGE,
    );

    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM payments pay WHERE pay.user_id = ?")
        .bind(user_id)
        .fetch_one(pool)
        .await
        .map_err(|e| AppError::message(format!("Failed to count payments: {e}")))?;

    let mut count_qb: QueryBuilder<Sqlite> =
        QueryBuilder::new("SELECT COUNT(*) FROM payments pay WHERE pay.user_id = ");
    count_qb.push_bind(user_id);
    apply_payment_filters(&mut count_qb, &filter);

    let filtered_total: i64 = count_qb
        .build_query_scalar()
        .fetch_one(pool)
        .await
        .map_err(|e| AppError::message(format!("Failed to count filtered payments: {e}")))?;

    let mut list_qb: QueryBuilder<Sqlite> = QueryBuilder::new(PAYMENT_SELECT_SQL);
    list_qb.push_bind(user_id);
    apply_payment_filters(&mut list_qb, &filter);
    list_qb.push(" ORDER BY SUBSTR(COALESCE(pay.paid_at, ''), 1, 10) DESC, pay.id DESC LIMIT ");
    list_qb.push_bind(per_page);
    list_qb.push(" OFFSET ");
    list_qb.push_bind(offset);

    let rows: Vec<PaymentJoinedRow> = list_qb
        .build_query_as()
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::message(format!("Failed to list payments: {e}")))?;

    Ok(PaginatedResult {
        items: rows.into_iter().map(PaymentView::from).collect(),
        page,
        per_page,
        filtered_total,
        total,
    })
}

fn apply_payment_filters(qb: &mut QueryBuilder<Sqlite>, filter: &PaymentFilter) {
    if let Some(ref gteq) = filter.paid_at_gteq {
        if let Some(norm) = normalize_rails_date(gteq) {
            qb.push(" AND SUBSTR(COALESCE(pay.paid_at, ''), 1, 10) >= ");
            qb.push_bind(norm);
        }
    }
    if let Some(ref lteq) = filter.paid_at_lteq {
        if let Some(norm) = normalize_rails_date(lteq) {
            qb.push(" AND SUBSTR(COALESCE(pay.paid_at, ''), 1, 10) <= ");
            qb.push_bind(norm);
        }
    }
    if let Some(payment_type) = filter.payment_type {
        qb.push(" AND pay.payment_type = ");
        qb.push_bind(payment_type);
    }
}

pub async fn get_payment_inner(
    pool: &SqlitePool,
    user_id: i64,
    id: i64,
) -> Result<PaymentView, AppError> {
    let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(PAYMENT_SELECT_SQL);
    qb.push_bind(user_id);
    qb.push(" AND pay.id = ");
    qb.push_bind(id);

    qb.build_query_as::<PaymentJoinedRow>()
        .fetch_optional(pool)
        .await
        .map_err(|e| AppError::message(format!("Failed to load payment {id}: {e}")))?
        .map(PaymentView::from)
        .ok_or_else(|| AppError::not_found(format!("Payment {id} not found.")))
}

pub async fn list_treatment_options_for_payment_inner(
    pool: &SqlitePool,
    user_id: i64,
) -> Result<Vec<MedicalTreatmentOption>, AppError> {
    sqlx::query_as::<_, MedicalTreatmentOption>(
        "SELECT
            mt.id,
            mt.patient_id,
            p.first_name AS patient_first_name,
            p.last_name AS patient_last_name,
            mtt.name AS treatment_type_name,
            mt.date,
            mt.price,
            mt.status
         FROM medical_treatments mt
         LEFT JOIN patients p ON p.id = mt.patient_id
         LEFT JOIN medical_treatment_types mtt ON mtt.id = mt.medical_treatment_type_id
         WHERE mt.user_id = ?
         ORDER BY SUBSTR(COALESCE(mt.date, ''), 1, 10) DESC, mt.id DESC",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::message(format!("Failed to list treatments for payment: {e}")))
}
