use super::{PaymentJoinedRow, PAYMENT_SELECT_SQL};
use crate::error::AppError;
use crate::models::{
    from_cents, normalize_rails_date, to_cents, PaymentListingDayGroup, PaymentListingFilter,
    PaymentListingResult, PaymentTypeTotal, PaymentView,
};
use sqlx::{QueryBuilder, Sqlite, SqlitePool};
use std::collections::BTreeMap;

pub async fn list_payment_listing_inner(
    pool: &SqlitePool,
    user_id: i64,
    filter: PaymentListingFilter,
) -> Result<PaymentListingResult, AppError> {
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM payments pay WHERE pay.user_id = ?")
        .bind(user_id)
        .fetch_one(pool)
        .await
        .map_err(|e| AppError::message(format!("Failed to count payments: {e}")))?;

    let mut list_qb: QueryBuilder<Sqlite> = QueryBuilder::new(PAYMENT_SELECT_SQL);
    list_qb.push_bind(user_id);
    if let Some(ref gteq) = filter.paid_at_gteq {
        if let Some(norm) = normalize_rails_date(gteq) {
            list_qb.push(" AND SUBSTR(COALESCE(pay.paid_at, ''), 1, 10) >= ");
            list_qb.push_bind(norm);
        }
    }
    if let Some(ref lteq) = filter.paid_at_lteq {
        if let Some(norm) = normalize_rails_date(lteq) {
            list_qb.push(" AND SUBSTR(COALESCE(pay.paid_at, ''), 1, 10) <= ");
            list_qb.push_bind(norm);
        }
    }
    if let Some(payment_type) = filter.payment_type {
        list_qb.push(" AND pay.payment_type = ");
        list_qb.push_bind(payment_type);
    }
    list_qb.push(
        " ORDER BY SUBSTR(COALESCE(pay.paid_at, ''), 1, 10) ASC, COALESCE(pay.payment_type, 0) ASC, pay.id ASC",
    );

    let rows: Vec<PaymentJoinedRow> = list_qb
        .build_query_as()
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::message(format!("Failed to load payment listing: {e}")))?;

    let items: Vec<PaymentView> = rows.into_iter().map(PaymentView::from).collect();
    Ok(group_payment_listing(items, total))
}

fn group_payment_listing(items: Vec<PaymentView>, total: i64) -> PaymentListingResult {
    let filtered_total = i64::try_from(items.len()).unwrap_or(i64::MAX);
    let mut days: Vec<PaymentListingDayGroup> = Vec::new();
    let mut grand_total_cents: i64 = 0;
    let mut grand_by_type_cents: BTreeMap<i64, i64> = BTreeMap::new();

    let mut current_date: Option<String> = None;
    let mut current_payments: Vec<PaymentView> = Vec::new();
    let mut day_total_cents: i64 = 0;
    let mut day_by_type_cents: BTreeMap<i64, i64> = BTreeMap::new();

    let flush_day = |days: &mut Vec<PaymentListingDayGroup>,
                     date: String,
                     payments: Vec<PaymentView>,
                     day_total_cents: i64,
                     day_by_type_cents: BTreeMap<i64, i64>| {
        let totals_by_type = day_by_type_cents
            .into_iter()
            .map(|(payment_type, cents)| PaymentTypeTotal {
                payment_type,
                amount: from_cents(cents),
            })
            .collect();
        days.push(PaymentListingDayGroup {
            date,
            payments,
            total_amount: from_cents(day_total_cents),
            totals_by_type,
        });
    };

    for item in items {
        let day_key = item
            .paid_at
            .as_deref()
            .and_then(normalize_rails_date)
            .unwrap_or_else(|| item.paid_at.clone().unwrap_or_default());

        if current_date.as_ref() != Some(&day_key) {
            if let Some(prev_date) = current_date.take() {
                flush_day(
                    &mut days,
                    prev_date,
                    std::mem::take(&mut current_payments),
                    day_total_cents,
                    std::mem::take(&mut day_by_type_cents),
                );
                day_total_cents = 0;
            }
            current_date = Some(day_key);
        }

        let amount_cents = item.amount.map_or(0, |a| to_cents(a.0));
        let ptype = item.payment_type.unwrap_or(0);

        day_total_cents += amount_cents;
        *day_by_type_cents.entry(ptype).or_insert(0) += amount_cents;

        grand_total_cents += amount_cents;
        *grand_by_type_cents.entry(ptype).or_insert(0) += amount_cents;

        current_payments.push(item);
    }

    if let Some(last_date) = current_date {
        flush_day(
            &mut days,
            last_date,
            current_payments,
            day_total_cents,
            day_by_type_cents,
        );
    }

    let grand_totals_by_type = grand_by_type_cents
        .into_iter()
        .map(|(payment_type, cents)| PaymentTypeTotal {
            payment_type,
            amount: from_cents(cents),
        })
        .collect();

    PaymentListingResult {
        days,
        grand_total_amount: from_cents(grand_total_cents),
        grand_totals_by_type,
        filtered_total,
        total,
    }
}
