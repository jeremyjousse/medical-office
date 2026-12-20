#[cfg(test)]
mod tests;

pub use crate::models::{BankCheckDepositRow, BankDepositDetail, BankDepositView};

use crate::db::AppState;
use crate::error::{AppError, ValidationBuilder};
use crate::models::{
    from_cents, normalize_pagination, now_rails_timestamp, to_cents, today_date_str, BankAccount,
    Office, PaginatedResult, RailsDecimal, MAX_LISTING_PER_PAGE,
};
use crate::platform::open_temp_pdf_in_viewer;
use serde::Deserialize;
use sqlx::{QueryBuilder, Sqlite, SqliteConnection, SqlitePool};
use std::collections::HashSet;
use tauri::State;

pub const DEFAULT_BANK_DEPOSITS_PER_PAGE: i64 = 10;
pub const VALID_DEPOSIT_TYPES: &[i64] = &[1, 2];

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct BankDepositFilter {
    pub page: Option<i64>,
    pub per_page: Option<i64>,
    pub deposit_type: Option<i64>,
    pub number: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BankDepositInput {
    pub deposit_type: Option<i64>,
    pub bank_account_id: Option<i64>,
    pub payment_bank_check_ids: Vec<i64>,
}

const DEPOSIT_SELECT_SQL: &str = "
SELECT
    bd.id,
    bd.deposit_type,
    bd.number,
    bd.amount,
    bd.user_id,
    bd.deposit_date,
    bd.bank_account_id,
    ba.bank_name AS bank_account_name,
    ba.account_number AS bank_account_number,
    COALESCE(chk.cnt, 0) AS checks_count,
    bd.created_at,
    bd.updated_at
FROM bank_deposits bd
LEFT JOIN bank_accounts ba ON ba.id = bd.bank_account_id
LEFT JOIN (
    SELECT bank_deposit_id, COUNT(*) AS cnt
    FROM payment_bank_checks
    GROUP BY bank_deposit_id
) chk ON chk.bank_deposit_id = bd.id
WHERE bd.user_id = ";

#[tauri::command]
pub async fn list_bank_deposits(
    filter: BankDepositFilter,
    state: State<'_, AppState>,
) -> Result<PaginatedResult<BankDepositView>, AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    list_bank_deposits_inner(&pool, user.id, filter).await
}

#[tauri::command]
pub async fn get_bank_deposit(
    id: i64,
    state: State<'_, AppState>,
) -> Result<BankDepositDetail, AppError> {
    let (pool, user, office) = state.require_active_context().await?;
    get_bank_deposit_inner(&pool, user.id, office, id).await
}

#[tauri::command]
pub async fn list_pending_bank_checks(
    state: State<'_, AppState>,
) -> Result<Vec<BankCheckDepositRow>, AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    list_pending_bank_checks_inner(&pool, user.id, &today_date_str()).await
}

#[tauri::command]
pub async fn list_bank_account_options(
    state: State<'_, AppState>,
) -> Result<Vec<BankAccount>, AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    list_bank_account_options_inner(&pool, user.id).await
}

#[tauri::command]
pub async fn create_bank_deposit(
    input: BankDepositInput,
    state: State<'_, AppState>,
) -> Result<BankDepositDetail, AppError> {
    let (pool, user, office) = state.require_active_context().await?;
    create_bank_deposit_inner(&pool, user.id, office, input).await
}

#[tauri::command]
pub async fn delete_bank_deposit(id: i64, state: State<'_, AppState>) -> Result<(), AppError> {
    let (pool, user, _) = state.require_active_context().await?;
    delete_bank_deposit_inner(&pool, user.id, id).await
}

#[tauri::command]
pub async fn open_bank_deposit_pdf(
    id: i64,
    locale: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let (pool, user, office) = state.require_active_context().await?;
    let detail = get_bank_deposit_inner(&pool, user.id, office, id).await?;
    let bytes = crate::pdf::build_bank_deposit_pdf(
        &detail,
        crate::pdf::PdfLocale::from_opt(locale.as_deref()),
    );
    open_temp_pdf_in_viewer(format!("bank-deposit-{id}"), bytes).await
}

pub async fn list_bank_deposits_inner(
    pool: &SqlitePool,
    user_id: i64,
    filter: BankDepositFilter,
) -> Result<PaginatedResult<BankDepositView>, AppError> {
    let (page, per_page, offset) = normalize_pagination(
        filter.page,
        filter.per_page,
        DEFAULT_BANK_DEPOSITS_PER_PAGE,
        MAX_LISTING_PER_PAGE,
    );

    let total: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM bank_deposits bd WHERE bd.user_id = ?")
            .bind(user_id)
            .fetch_one(pool)
            .await
            .map_err(|e| AppError::message(format!("Failed to count bank deposits: {e}")))?;

    let mut count_qb: QueryBuilder<Sqlite> =
        QueryBuilder::new("SELECT COUNT(*) FROM bank_deposits bd WHERE bd.user_id = ");
    count_qb.push_bind(user_id);
    apply_bank_deposit_filters(&mut count_qb, &filter);

    let filtered_total: i64 = count_qb
        .build_query_scalar()
        .fetch_one(pool)
        .await
        .map_err(|e| AppError::message(format!("Failed to count filtered bank deposits: {e}")))?;

    let mut list_qb: QueryBuilder<Sqlite> = QueryBuilder::new(DEPOSIT_SELECT_SQL);
    list_qb.push_bind(user_id);
    apply_bank_deposit_filters(&mut list_qb, &filter);
    list_qb.push(" ORDER BY bd.created_at DESC, bd.id DESC LIMIT ");
    list_qb.push_bind(per_page);
    list_qb.push(" OFFSET ");
    list_qb.push_bind(offset);

    let items: Vec<BankDepositView> = list_qb
        .build_query_as()
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::message(format!("Failed to list bank deposits: {e}")))?;

    Ok(PaginatedResult {
        items,
        page,
        per_page,
        filtered_total,
        total,
    })
}

fn apply_bank_deposit_filters(qb: &mut QueryBuilder<Sqlite>, filter: &BankDepositFilter) {
    if let Some(deposit_type) = filter.deposit_type {
        qb.push(" AND bd.deposit_type = ");
        qb.push_bind(deposit_type);
    }
    if let Some(number) = filter.number {
        qb.push(" AND bd.number = ");
        qb.push_bind(number);
    }
}

pub async fn get_bank_deposit_view_inner(
    pool: &SqlitePool,
    user_id: i64,
    id: i64,
) -> Result<BankDepositView, AppError> {
    let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(DEPOSIT_SELECT_SQL);
    qb.push_bind(user_id);
    qb.push(" AND bd.id = ");
    qb.push_bind(id);

    qb.build_query_as::<BankDepositView>()
        .fetch_optional(pool)
        .await
        .map_err(|e| AppError::message(format!("Failed to load bank deposit {id}: {e}")))?
        .ok_or_else(|| AppError::not_found(format!("Bank deposit {id} not found.")))
}

pub async fn get_bank_deposit_inner(
    pool: &SqlitePool,
    user_id: i64,
    office: Office,
    id: i64,
) -> Result<BankDepositDetail, AppError> {
    let deposit = get_bank_deposit_view_inner(pool, user_id, id).await?;

    let checks = sqlx::query_as::<_, BankCheckDepositRow>(
        "SELECT
            pbc.id,
            pbc.account_owner,
            pbc.bank_name,
            pbc.check_number,
            pbc.amount,
            pbc.status,
            pbc.bank_deposit_id,
            pbc.payment_id,
            SUBSTR(COALESCE(pay.paid_at, ''), 1, 10) AS paid_at,
            pat.first_name AS patient_first_name,
            pat.last_name AS patient_last_name
         FROM payment_bank_checks pbc
         INNER JOIN payments pay ON pay.id = pbc.payment_id
         LEFT JOIN medical_treatments mt ON mt.id = pay.medical_treatment_id
         LEFT JOIN patients pat ON pat.id = mt.patient_id
         WHERE pbc.bank_deposit_id = ? AND pbc.user_id = ?
         ORDER BY SUBSTR(COALESCE(pay.paid_at, ''), 1, 10) ASC, pbc.id ASC",
    )
    .bind(id)
    .bind(user_id)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::message(format!("Failed to load deposit checks: {e}")))?;

    Ok(BankDepositDetail {
        deposit,
        office,
        checks,
    })
}

pub async fn list_pending_bank_checks_inner(
    pool: &SqlitePool,
    user_id: i64,
    as_of_date: &str,
) -> Result<Vec<BankCheckDepositRow>, AppError> {
    sqlx::query_as::<_, BankCheckDepositRow>(
        "SELECT
            pbc.id,
            pbc.account_owner,
            pbc.bank_name,
            pbc.check_number,
            pbc.amount,
            pbc.status,
            pbc.bank_deposit_id,
            pbc.payment_id,
            SUBSTR(COALESCE(pay.paid_at, ''), 1, 10) AS paid_at,
            pat.first_name AS patient_first_name,
            pat.last_name AS patient_last_name
         FROM payment_bank_checks pbc
         INNER JOIN payments pay ON pay.id = pbc.payment_id
         LEFT JOIN medical_treatments mt ON mt.id = pay.medical_treatment_id
         LEFT JOIN patients pat ON pat.id = mt.patient_id
         WHERE pbc.user_id = ?
           AND COALESCE(pbc.status, 0) = 0
           AND pbc.bank_deposit_id IS NULL
           AND SUBSTR(COALESCE(pay.paid_at, ''), 1, 10) <= ?
         ORDER BY SUBSTR(COALESCE(pay.paid_at, ''), 1, 10) ASC, pbc.id ASC",
    )
    .bind(user_id)
    .bind(as_of_date)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::message(format!("Failed to list pending bank checks: {e}")))
}

pub async fn list_bank_account_options_inner(
    pool: &SqlitePool,
    user_id: i64,
) -> Result<Vec<BankAccount>, AppError> {
    sqlx::query_as::<_, BankAccount>(
        "SELECT id, bank_name, bank_check_deposit_number, account_number, user_id, created_at, updated_at
         FROM bank_accounts
         WHERE user_id = ?
         ORDER BY LOWER(COALESCE(bank_name, '')) ASC, id ASC",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::message(format!("Failed to list bank account options: {e}")))
}

#[derive(sqlx::FromRow)]
struct CheckTarget {
    amount: Option<RailsDecimal>,
    status: Option<i64>,
    bank_deposit_id: Option<i64>,
    payment_id: Option<i64>,
}

fn validate_deposit_input(input: BankDepositInput) -> Result<(i64, i64, Vec<i64>), AppError> {
    let mut v = ValidationBuilder::new();

    let deposit_type = match input.deposit_type {
        Some(1) => 1,
        Some(dt) if VALID_DEPOSIT_TYPES.contains(&dt) => {
            v.push(
                "deposit_type",
                "invalid_deposit_type",
                "Only check deposits (type 1) are supported.",
            );
            0
        }
        Some(_) => {
            v.push(
                "deposit_type",
                "invalid_deposit_type",
                "deposit_type must be 1 (Check).",
            );
            0
        }
        None => {
            v.push("deposit_type", "required", "deposit_type is required.");
            0
        }
    };

    let bank_account_id = match input.bank_account_id {
        Some(id) if id > 0 => id,
        _ => {
            v.push(
                "bank_account_id",
                "required",
                "bank_account_id is required.",
            );
            0
        }
    };

    let mut seen = HashSet::new();
    let check_ids: Vec<i64> = input
        .payment_bank_check_ids
        .into_iter()
        .filter(|&id| id > 0 && seen.insert(id))
        .collect();

    if check_ids.is_empty() {
        v.push(
            "payment_bank_check_ids",
            "no_checks_selected",
            "Please select at least one pending check.",
        );
    }

    v.finish()?;
    Ok((deposit_type, bank_account_id, check_ids))
}

async fn validate_checks_for_deposit_tx(
    conn: &mut SqliteConnection,
    user_id: i64,
    check_ids: &[i64],
) -> Result<(i64, Vec<i64>), AppError> {
    let mut total_cents: i64 = 0;
    let mut payment_ids: Vec<i64> = Vec::with_capacity(check_ids.len());

    for &check_id in check_ids {
        let check = sqlx::query_as::<_, CheckTarget>(
            "SELECT amount, status, bank_deposit_id, payment_id
             FROM payment_bank_checks
             WHERE id = ? AND user_id = ?",
        )
        .bind(check_id)
        .bind(user_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(|e| AppError::message(format!("Failed to load check {check_id}: {e}")))?;

        let Some(check) = check else {
            return Err(AppError::validation_single(
                "payment_bank_check_ids",
                "invalid_bank_check",
                format!("Bank check {check_id} does not exist."),
            ));
        };

        if check.status.unwrap_or(0) != 0 || check.bank_deposit_id.is_some() {
            return Err(AppError::validation_single(
                "payment_bank_check_ids",
                "invalid_bank_check",
                format!("Bank check {check_id} is already cashed or deposited."),
            ));
        }

        let Some(pid) = check.payment_id else {
            return Err(AppError::message(format!(
                "Bank check {check_id} has no linked payment."
            )));
        };

        let payment_exists: Option<i64> =
            sqlx::query_scalar("SELECT id FROM payments WHERE id = ? AND user_id = ?")
                .bind(pid)
                .bind(user_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(|e| AppError::message(format!("Failed to verify payment {pid}: {e}")))?;

        if payment_exists.is_none() {
            return Err(AppError::message(format!(
                "Linked payment {pid} for bank check {check_id} was not found."
            )));
        }

        total_cents += check.amount.map_or(0, |a| to_cents(a.0));
        payment_ids.push(pid);
    }

    Ok((total_cents, payment_ids))
}

pub async fn create_bank_deposit_inner(
    pool: &SqlitePool,
    user_id: i64,
    office: Office,
    input: BankDepositInput,
) -> Result<BankDepositDetail, AppError> {
    let (deposit_type, bank_account_id, check_ids) = validate_deposit_input(input)?;
    let now = now_rails_timestamp();
    let deposit_date = today_date_str();

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::message(format!("Failed to begin bank deposit transaction: {e}")))?;

    let bank_account = sqlx::query_as::<_, BankAccount>(
        "SELECT id, bank_name, bank_check_deposit_number, account_number, user_id, created_at, updated_at
         FROM bank_accounts
         WHERE id = ? AND user_id = ?",
    )
    .bind(bank_account_id)
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| AppError::message(format!("Failed to load bank account: {e}")))?;

    let Some(bank_account) = bank_account else {
        return Err(AppError::validation_single(
            "bank_account_id",
            "invalid_bank_account",
            "Selected bank account is invalid.",
        ));
    };

    let next_number = bank_account.bank_check_deposit_number.unwrap_or(0) + 1;
    let (total_cents, payment_ids) =
        validate_checks_for_deposit_tx(&mut tx, user_id, &check_ids).await?;
    let total_amount = from_cents(total_cents);

    let deposit_res = sqlx::query(
        "INSERT INTO bank_deposits (deposit_type, number, amount, user_id, deposit_date, bank_account_id, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(deposit_type)
    .bind(next_number)
    .bind(total_amount)
    .bind(user_id)
    .bind(&deposit_date)
    .bind(bank_account.id)
    .bind(&now)
    .bind(&now)
    .execute(&mut *tx)
    .await
    .map_err(|e| AppError::message(format!("Failed to create bank deposit: {e}")))?;

    let deposit_id = deposit_res.last_insert_rowid();

    for (&check_id, &pid) in check_ids.iter().zip(payment_ids.iter()) {
        sqlx::query(
            "UPDATE payment_bank_checks SET status = 1, bank_deposit_id = ?, updated_at = ? WHERE id = ? AND user_id = ?",
        )
        .bind(deposit_id)
        .bind(&now)
        .bind(check_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::message(format!("Failed to update bank check {check_id}: {e}")))?;

        sqlx::query(
            "UPDATE payments SET bank_deposit_id = ?, updated_at = ? WHERE id = ? AND user_id = ?",
        )
        .bind(deposit_id)
        .bind(&now)
        .bind(pid)
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::message(format!("Failed to update payment {pid}: {e}")))?;
    }

    sqlx::query(
        "UPDATE bank_accounts SET bank_check_deposit_number = ?, updated_at = ? WHERE id = ? AND user_id = ?",
    )
    .bind(next_number)
    .bind(&now)
    .bind(bank_account.id)
    .bind(user_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| AppError::message(format!("Failed to increment bank deposit number: {e}")))?;

    tx.commit().await.map_err(|e| {
        AppError::message(format!("Failed to commit bank deposit transaction: {e}"))
    })?;

    get_bank_deposit_inner(pool, user_id, office, deposit_id).await
}

pub async fn delete_bank_deposit_inner(
    pool: &SqlitePool,
    user_id: i64,
    id: i64,
) -> Result<(), AppError> {
    let _existing = get_bank_deposit_view_inner(pool, user_id, id).await?;
    let now = now_rails_timestamp();

    let mut tx = pool.begin().await.map_err(|e| {
        AppError::message(format!(
            "Failed to begin bank deposit delete transaction: {e}"
        ))
    })?;

    sqlx::query(
        "UPDATE payment_bank_checks SET status = 0, bank_deposit_id = NULL, updated_at = ? WHERE bank_deposit_id = ? AND user_id = ?",
    )
    .bind(&now)
    .bind(id)
    .bind(user_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| AppError::message(format!("Failed to reset bank checks: {e}")))?;

    sqlx::query(
        "UPDATE payments SET bank_deposit_id = NULL, updated_at = ? WHERE bank_deposit_id = ? AND user_id = ?",
    )
    .bind(&now)
    .bind(id)
    .bind(user_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| AppError::message(format!("Failed to reset payments: {e}")))?;

    sqlx::query("DELETE FROM bank_deposits WHERE id = ? AND user_id = ?")
        .bind(id)
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::message(format!("Failed to delete bank deposit {id}: {e}")))?;

    tx.commit()
        .await
        .map_err(|e| AppError::message(format!("Failed to commit bank deposit delete: {e}")))?;

    Ok(())
}
