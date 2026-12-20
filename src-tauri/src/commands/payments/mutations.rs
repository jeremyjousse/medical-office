use super::{get_payment_inner, PaymentInput, PaymentView, VALID_PAYMENT_TYPES};
use crate::error::{AppError, ValidationBuilder};
use crate::models::{
    from_cents, normalize_rails_date, now_rails_timestamp, to_cents, RailsDecimal,
};
use sqlx::{SqliteConnection, SqlitePool};

struct ValidatedPayment {
    medical_treatment_id: i64,
    paid_at: String,
    payment_type: i64,
    amount: f64,
    amount_cents: i64,
    check: Option<ValidatedBankCheck>,
}

struct ValidatedBankCheck {
    account_owner: String,
    bank_name: String,
    check_number: String,
}

fn validate_payment_fields(input: PaymentInput) -> Result<ValidatedPayment, AppError> {
    let mut v = ValidationBuilder::new();

    let medical_treatment_id = match input.medical_treatment_id {
        Some(tid) if tid > 0 => tid,
        _ => {
            v.push(
                "medical_treatment_id",
                "required",
                "medical_treatment_id is required.",
            );
            0
        }
    };

    let paid_at = if input.paid_at.trim().is_empty() {
        v.push("paid_at", "required", "paid_at is required.");
        String::new()
    } else if let Some(norm) = normalize_rails_date(&input.paid_at) {
        norm
    } else {
        v.push(
            "paid_at",
            "invalid_date",
            "paid_at must be a valid YYYY-MM-DD date.",
        );
        String::new()
    };

    let payment_type = match input.payment_type {
        Some(pt) if VALID_PAYMENT_TYPES.contains(&pt) => pt,
        Some(_) => {
            v.push(
                "payment_type",
                "invalid_payment_type",
                "payment_type must be 1 (Check), 2 (Credit card), 3 (Cash), or 4 (Bank account transfer).",
            );
            0
        }
        None => {
            v.push("payment_type", "required", "payment_type is required.");
            0
        }
    };

    let (amount, amount_cents) = match input.amount {
        Some(a) if a.is_finite() && to_cents(a) > 0 => {
            let cents = to_cents(a);
            (from_cents(cents), cents)
        }
        Some(_) => {
            v.push(
                "amount",
                "invalid_amount",
                "amount must be a valid positive number.",
            );
            (0.0, 0)
        }
        None => {
            v.push("amount", "required", "amount is required.");
            (0.0, 0)
        }
    };

    let check = if payment_type == 1 {
        if let Some(c) = input.payment_bank_check {
            let account_owner = v.required_len("account_owner", &c.account_owner, 1, 255);
            let bank_name = v.required_len("bank_name", &c.bank_name, 1, 255);
            let check_number = v.required_len("check_number", &c.check_number, 1, 255);
            Some(ValidatedBankCheck {
                account_owner,
                bank_name,
                check_number,
            })
        } else {
            v.push(
                "account_owner",
                "required",
                "Check details are required for check payments.",
            );
            None
        }
    } else {
        None
    };

    v.finish()?;

    Ok(ValidatedPayment {
        medical_treatment_id,
        paid_at,
        payment_type,
        amount,
        amount_cents,
        check,
    })
}

async fn load_treatment_price_cents(
    conn: &mut SqliteConnection,
    user_id: i64,
    treatment_id: i64,
) -> Result<Option<i64>, AppError> {
    let price: Option<Option<RailsDecimal>> =
        sqlx::query_scalar("SELECT price FROM medical_treatments WHERE id = ? AND user_id = ?")
            .bind(treatment_id)
            .bind(user_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(|e| {
                AppError::message(format!("Failed to load treatment {treatment_id}: {e}"))
            })?;

    Ok(price.map(|p| p.map_or(0, |d| to_cents(d.0))))
}

async fn sum_treatment_payments_cents(
    conn: &mut SqliteConnection,
    treatment_id: i64,
    exclude_payment_id: Option<i64>,
) -> Result<i64, AppError> {
    let amounts: Vec<RailsDecimal> = if let Some(pid) = exclude_payment_id {
        sqlx::query_scalar("SELECT amount FROM payments WHERE medical_treatment_id = ? AND id != ?")
            .bind(treatment_id)
            .bind(pid)
            .fetch_all(&mut *conn)
            .await
    } else {
        sqlx::query_scalar("SELECT amount FROM payments WHERE medical_treatment_id = ?")
            .bind(treatment_id)
            .fetch_all(&mut *conn)
            .await
    }
    .map_err(|e| AppError::message(format!("Failed to sum treatment payments: {e}")))?;

    Ok(amounts.iter().map(|a| to_cents(a.0)).sum())
}

async fn sync_treatment_status_tx(
    conn: &mut SqliteConnection,
    user_id: i64,
    treatment_id: i64,
    now: &str,
) -> Result<(), AppError> {
    let Some(price_cents) = load_treatment_price_cents(conn, user_id, treatment_id).await? else {
        return Ok(());
    };
    let total_cents = sum_treatment_payments_cents(conn, treatment_id, None).await?;
    let status = i64::from(total_cents == price_cents);

    sqlx::query(
        "UPDATE medical_treatments SET status = ?, updated_at = ? WHERE id = ? AND user_id = ?",
    )
    .bind(status)
    .bind(now)
    .bind(treatment_id)
    .bind(user_id)
    .execute(&mut *conn)
    .await
    .map_err(|e| AppError::message(format!("Failed to update treatment status: {e}")))?;

    Ok(())
}

async fn upsert_payment_bank_check_tx(
    conn: &mut SqliteConnection,
    user_id: i64,
    payment_id: i64,
    amount: f64,
    check: Option<ValidatedBankCheck>,
    now: &str,
) -> Result<(), AppError> {
    if let Some(check) = check {
        let existing_check_id: Option<i64> =
            sqlx::query_scalar("SELECT id FROM payment_bank_checks WHERE payment_id = ?")
                .bind(payment_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(|e| AppError::message(format!("Failed to check bank check: {e}")))?;

        if let Some(check_id) = existing_check_id {
            sqlx::query(
                "UPDATE payment_bank_checks SET account_owner = ?, bank_name = ?, check_number = ?, amount = ?, updated_at = ? WHERE id = ?",
            )
            .bind(&check.account_owner)
            .bind(&check.bank_name)
            .bind(&check.check_number)
            .bind(amount)
            .bind(now)
            .bind(check_id)
            .execute(&mut *conn)
            .await
            .map_err(|e| AppError::message(format!("Failed to update bank check: {e}")))?;
        } else {
            sqlx::query(
                "INSERT INTO payment_bank_checks (account_owner, bank_name, check_number, amount, status, payment_id, user_id, created_at, updated_at) VALUES (?, ?, ?, ?, 0, ?, ?, ?, ?)",
            )
            .bind(&check.account_owner)
            .bind(&check.bank_name)
            .bind(&check.check_number)
            .bind(amount)
            .bind(payment_id)
            .bind(user_id)
            .bind(now)
            .bind(now)
            .execute(&mut *conn)
            .await
            .map_err(|e| AppError::message(format!("Failed to create bank check: {e}")))?;
        }
    } else {
        sqlx::query("DELETE FROM payment_bank_checks WHERE payment_id = ?")
            .bind(payment_id)
            .execute(&mut *conn)
            .await
            .map_err(|e| AppError::message(format!("Failed to delete bank check: {e}")))?;
    }
    Ok(())
}

pub async fn create_payment_inner(
    pool: &SqlitePool,
    user_id: i64,
    input: PaymentInput,
) -> Result<PaymentView, AppError> {
    let data = validate_payment_fields(input)?;
    let now = now_rails_timestamp();

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::message(format!("Failed to begin payment transaction: {e}")))?;

    let Some(price_cents) =
        load_treatment_price_cents(&mut tx, user_id, data.medical_treatment_id).await?
    else {
        return Err(AppError::validation_single(
            "medical_treatment_id",
            "invalid_treatment",
            "Selected medical treatment is invalid.",
        ));
    };

    let existing_cents =
        sum_treatment_payments_cents(&mut tx, data.medical_treatment_id, None).await?;
    if existing_cents + data.amount_cents > price_cents {
        return Err(AppError::validation_single(
            "amount",
            "payments_exceed_price",
            "Total payments cannot exceed treatment price.",
        ));
    }

    let res = sqlx::query(
        "INSERT INTO payments (medical_treatment_id, paid_at, payment_type, amount, user_id, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(data.medical_treatment_id)
    .bind(&data.paid_at)
    .bind(data.payment_type)
    .bind(data.amount)
    .bind(user_id)
    .bind(&now)
    .bind(&now)
    .execute(&mut *tx)
    .await
    .map_err(|e| AppError::message(format!("Failed to create payment: {e}")))?;

    let payment_id = res.last_insert_rowid();

    if let Some(check) = data.check {
        sqlx::query(
            "INSERT INTO payment_bank_checks (account_owner, bank_name, check_number, amount, status, payment_id, user_id, created_at, updated_at) VALUES (?, ?, ?, ?, 0, ?, ?, ?, ?)",
        )
        .bind(&check.account_owner)
        .bind(&check.bank_name)
        .bind(&check.check_number)
        .bind(data.amount)
        .bind(payment_id)
        .bind(user_id)
        .bind(&now)
        .bind(&now)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::message(format!("Failed to create bank check: {e}")))?;
    }

    sync_treatment_status_tx(&mut tx, user_id, data.medical_treatment_id, &now).await?;

    tx.commit()
        .await
        .map_err(|e| AppError::message(format!("Failed to commit payment transaction: {e}")))?;

    get_payment_inner(pool, user_id, payment_id).await
}

pub async fn update_payment_inner(
    pool: &SqlitePool,
    user_id: i64,
    id: i64,
    input: PaymentInput,
) -> Result<PaymentView, AppError> {
    let existing = get_payment_inner(pool, user_id, id).await?;
    let data = validate_payment_fields(input)?;
    let now = now_rails_timestamp();

    if existing.bank_deposit_id.is_some() {
        let old_amount_cents = existing.amount.map_or(0, |a| to_cents(a.0));
        if existing.payment_type != Some(data.payment_type)
            || old_amount_cents != data.amount_cents
            || existing.medical_treatment_id != Some(data.medical_treatment_id)
        {
            return Err(AppError::blocked(
                "payment_in_bank_deposit",
                "Cannot modify payment type, amount, or treatment because payment is included in a bank deposit.",
            ));
        }
    }

    let mut tx = pool.begin().await.map_err(|e| {
        AppError::message(format!("Failed to begin payment update transaction: {e}"))
    })?;

    let Some(price_cents) =
        load_treatment_price_cents(&mut tx, user_id, data.medical_treatment_id).await?
    else {
        return Err(AppError::validation_single(
            "medical_treatment_id",
            "invalid_treatment",
            "Selected medical treatment is invalid.",
        ));
    };

    let other_cents =
        sum_treatment_payments_cents(&mut tx, data.medical_treatment_id, Some(id)).await?;
    if other_cents + data.amount_cents > price_cents {
        return Err(AppError::validation_single(
            "amount",
            "payments_exceed_price",
            "Total payments cannot exceed treatment price.",
        ));
    }

    sqlx::query(
        "UPDATE payments SET medical_treatment_id = ?, paid_at = ?, payment_type = ?, amount = ?, updated_at = ? WHERE id = ? AND user_id = ?",
    )
    .bind(data.medical_treatment_id)
    .bind(&data.paid_at)
    .bind(data.payment_type)
    .bind(data.amount)
    .bind(&now)
    .bind(id)
    .bind(user_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| AppError::message(format!("Failed to update payment {id}: {e}")))?;

    upsert_payment_bank_check_tx(&mut tx, user_id, id, data.amount, data.check, &now).await?;

    sync_treatment_status_tx(&mut tx, user_id, data.medical_treatment_id, &now).await?;
    if let Some(old_tid) = existing.medical_treatment_id {
        if old_tid != data.medical_treatment_id {
            sync_treatment_status_tx(&mut tx, user_id, old_tid, &now).await?;
        }
    }

    tx.commit()
        .await
        .map_err(|e| AppError::message(format!("Failed to commit payment update: {e}")))?;

    get_payment_inner(pool, user_id, id).await
}

pub async fn delete_payment_inner(
    pool: &SqlitePool,
    user_id: i64,
    id: i64,
) -> Result<(), AppError> {
    let existing = get_payment_inner(pool, user_id, id).await?;

    if existing.bank_deposit_id.is_some() {
        return Err(AppError::blocked(
            "payment_in_bank_deposit",
            "Cannot delete payment because it is included in a bank deposit.",
        ));
    }

    let now = now_rails_timestamp();
    let mut tx = pool.begin().await.map_err(|e| {
        AppError::message(format!("Failed to begin payment delete transaction: {e}"))
    })?;

    sqlx::query("DELETE FROM payment_bank_checks WHERE payment_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::message(format!("Failed to delete bank check: {e}")))?;

    sqlx::query("DELETE FROM payments WHERE id = ? AND user_id = ?")
        .bind(id)
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::message(format!("Failed to delete payment {id}: {e}")))?;

    if let Some(tid) = existing.medical_treatment_id {
        sync_treatment_status_tx(&mut tx, user_id, tid, &now).await?;
    }

    tx.commit()
        .await
        .map_err(|e| AppError::message(format!("Failed to commit payment delete: {e}")))?;

    Ok(())
}
