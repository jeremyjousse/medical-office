use super::*;
use crate::commands::patients::create_patient_inner;
use crate::commands::treatment_types::{create_treatment_type_inner, TreatmentTypeInput};
use crate::commands::treatments::{
    create_treatment_inner, get_treatment_view_inner, MedicalTreatmentInput,
};
use crate::test_support::{sample_patient_input, setup_test_db};
use sqlx::SqlitePool;

async fn setup_fixture() -> (SqlitePool, i64, i64, i64) {
    let (pool, user, _) = setup_test_db().await;

    let patient = create_patient_inner(
        &pool,
        user.id,
        sample_patient_input(Some("Claire"), "Dupont"),
    )
    .await
    .unwrap();

    let tt = create_treatment_type_inner(
        &pool,
        user.id,
        TreatmentTypeInput {
            name: "Bilan".to_string(),
            price: Some(60.0),
        },
    )
    .await
    .unwrap();

    let treatment = create_treatment_inner(
        &pool,
        user.id,
        MedicalTreatmentInput {
            patient_id: Some(patient.id),
            date: "2026-04-01".to_string(),
            location_id: Some(1),
            medical_treatment_type_id: Some(tt.id),
            price: Some(60.0),
            note: None,
        },
    )
    .await
    .unwrap();

    (pool, user.id, patient.id, treatment.id)
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "End-to-end test covering payment totals, treatment status sync, and bank check rules"
)]
async fn validates_payment_totals_updates_status_and_handles_bank_checks() {
    let (pool, user_id, _patient_id, tid) = setup_fixture().await;

    // 1. Check payment requires check fields
    let err = create_payment_inner(
        &pool,
        user_id,
        PaymentInput {
            medical_treatment_id: Some(tid),
            paid_at: "2026-04-01".to_string(),
            payment_type: Some(1),
            amount: Some(25.0),
            payment_bank_check: Some(PaymentBankCheckInput {
                account_owner: String::new(),
                bank_name: String::new(),
                check_number: String::new(),
            }),
        },
    )
    .await
    .unwrap_err();
    let fields = err.validation_errors().unwrap();
    assert!(fields.iter().any(|f| f.field == "account_owner"));
    assert!(fields.iter().any(|f| f.field == "bank_name"));
    assert!(fields.iter().any(|f| f.field == "check_number"));

    // 2. Partial check payment (25.00 of 60.00) -> check status 0, treatment status 0
    let p1 = create_payment_inner(
        &pool,
        user_id,
        PaymentInput {
            medical_treatment_id: Some(tid),
            paid_at: "2026-04-01".to_string(),
            payment_type: Some(1),
            amount: Some(25.0),
            payment_bank_check: Some(PaymentBankCheckInput {
                account_owner: "Dupont".to_string(),
                bank_name: "Credit Agricole".to_string(),
                check_number: "CHK-001".to_string(),
            }),
        },
    )
    .await
    .unwrap();
    assert_eq!(p1.amount.unwrap().0, 25.0);
    let chk = p1.payment_bank_check.as_ref().unwrap();
    assert_eq!(chk.status, Some(0));
    assert_eq!(chk.amount.unwrap().0, 25.0);
    assert_eq!(
        get_treatment_view_inner(&pool, user_id, tid)
            .await
            .unwrap()
            .status,
        Some(0)
    );

    // 3. Exceeding treatment price (25 + 40 > 60) is rejected atomically
    let exceed_err = create_payment_inner(
        &pool,
        user_id,
        PaymentInput {
            medical_treatment_id: Some(tid),
            paid_at: "2026-04-02".to_string(),
            payment_type: Some(1),
            amount: Some(40.0),
            payment_bank_check: Some(PaymentBankCheckInput {
                account_owner: "Dupont".to_string(),
                bank_name: "BNP".to_string(),
                check_number: "CHK-002".to_string(),
            }),
        },
    )
    .await
    .unwrap_err();
    assert!(exceed_err
        .validation_errors()
        .unwrap()
        .iter()
        .any(|f| f.field == "amount" && f.code == "payments_exceed_price"));
    // Verify no orphan check or payment created
    let chk_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM payment_bank_checks")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(chk_count, 1);

    // 4. Exact remaining payment (35.00 cash) -> treatment status becomes 1 (paid)
    let p2 = create_payment_inner(
        &pool,
        user_id,
        PaymentInput {
            medical_treatment_id: Some(tid),
            paid_at: "2026-04-02".to_string(),
            payment_type: Some(3),
            amount: Some(35.0),
            payment_bank_check: None,
        },
    )
    .await
    .unwrap();
    assert!(p2.payment_bank_check.is_none());
    assert_eq!(
        get_treatment_view_inner(&pool, user_id, tid)
            .await
            .unwrap()
            .status,
        Some(1)
    );

    // 5. Updating p2 amount down to 30.00 reverts treatment status to 0
    let p2_updated = update_payment_inner(
        &pool,
        user_id,
        p2.id,
        PaymentInput {
            medical_treatment_id: Some(tid),
            paid_at: "2026-04-02".to_string(),
            payment_type: Some(2),
            amount: Some(30.0),
            payment_bank_check: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(p2_updated.payment_type, Some(2));
    assert_eq!(
        get_treatment_view_inner(&pool, user_id, tid)
            .await
            .unwrap()
            .status,
        Some(0)
    );

    // Restore p2 to 35.00 (paid)
    update_payment_inner(
        &pool,
        user_id,
        p2.id,
        PaymentInput {
            medical_treatment_id: Some(tid),
            paid_at: "2026-04-02".to_string(),
            payment_type: Some(2),
            amount: Some(35.0),
            payment_bank_check: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        get_treatment_view_inner(&pool, user_id, tid)
            .await
            .unwrap()
            .status,
        Some(1)
    );

    // 6. safe_destroy deletes p2 and reverts treatment status to 0
    delete_payment_inner(&pool, user_id, p2.id).await.unwrap();
    assert_eq!(
        get_treatment_view_inner(&pool, user_id, tid)
            .await
            .unwrap()
            .status,
        Some(0)
    );

    // 7. safe_destroy is blocked when payment is linked to a bank deposit
    sqlx::query("UPDATE payments SET bank_deposit_id = 99 WHERE id = ?")
        .bind(p1.id)
        .execute(&pool)
        .await
        .unwrap();
    let blocked = delete_payment_inner(&pool, user_id, p1.id)
        .await
        .unwrap_err();
    assert!(matches!(
        blocked,
        AppError::Blocked { ref code, .. } if code == "payment_in_bank_deposit"
    ));
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "End-to-end test covering payment listing day subtotals, grand totals, and date filters"
)]
async fn computes_payment_listing_day_subtotals_and_grand_totals() {
    let (pool, user_id, patient_id, tid1) = setup_fixture().await;

    let tt2 = create_treatment_type_inner(
        &pool,
        user_id,
        TreatmentTypeInput {
            name: "Semelles".to_string(),
            price: Some(120.0),
        },
    )
    .await
    .unwrap();
    let tid2 = create_treatment_inner(
        &pool,
        user_id,
        MedicalTreatmentInput {
            patient_id: Some(patient_id),
            date: "2026-04-02".to_string(),
            location_id: Some(1),
            medical_treatment_type_id: Some(tt2.id),
            price: Some(120.0),
            note: None,
        },
    )
    .await
    .unwrap()
    .id;

    // Day 1: 2026-04-01 -> Check 20.10 + Cash 10.20 + Check 15.05 = 45.35
    create_payment_inner(
        &pool,
        user_id,
        PaymentInput {
            medical_treatment_id: Some(tid1),
            paid_at: "2026-04-01".to_string(),
            payment_type: Some(3),
            amount: Some(10.20),
            payment_bank_check: None,
        },
    )
    .await
    .unwrap();
    create_payment_inner(
        &pool,
        user_id,
        PaymentInput {
            medical_treatment_id: Some(tid1),
            paid_at: "2026-04-01".to_string(),
            payment_type: Some(1),
            amount: Some(20.10),
            payment_bank_check: Some(PaymentBankCheckInput {
                account_owner: "Dupont".to_string(),
                bank_name: "LCL".to_string(),
                check_number: "101".to_string(),
            }),
        },
    )
    .await
    .unwrap();
    create_payment_inner(
        &pool,
        user_id,
        PaymentInput {
            medical_treatment_id: Some(tid1),
            paid_at: "2026-04-01".to_string(),
            payment_type: Some(1),
            amount: Some(15.05),
            payment_bank_check: Some(PaymentBankCheckInput {
                account_owner: "Dupont".to_string(),
                bank_name: "LCL".to_string(),
                check_number: "102".to_string(),
            }),
        },
    )
    .await
    .unwrap();

    // Day 2: 2026-04-03 -> Credit card 50.00
    create_payment_inner(
        &pool,
        user_id,
        PaymentInput {
            medical_treatment_id: Some(tid2),
            paid_at: "2026-04-03".to_string(),
            payment_type: Some(2),
            amount: Some(50.00),
            payment_bank_check: None,
        },
    )
    .await
    .unwrap();

    let res = list_payment_listing_inner(&pool, user_id, PaymentListingFilter::default())
        .await
        .unwrap();
    assert_eq!(res.total, 4);
    assert_eq!(res.filtered_total, 4);
    assert_eq!(res.days.len(), 2);

    // Day 1 sorted by paid_at ASC, payment_type ASC
    assert_eq!(res.days[0].date, "2026-04-01");
    assert_eq!(res.days[0].payments.len(), 3);
    assert_eq!(res.days[0].payments[0].payment_type, Some(1));
    assert_eq!(res.days[0].payments[1].payment_type, Some(1));
    assert_eq!(res.days[0].payments[2].payment_type, Some(3));
    assert_eq!(res.days[0].total_amount, 45.35);
    assert_eq!(
        res.days[0].totals_by_type,
        vec![
            PaymentTypeTotal {
                payment_type: 1,
                amount: 35.15,
            },
            PaymentTypeTotal {
                payment_type: 3,
                amount: 10.20,
            },
        ]
    );

    assert_eq!(res.days[1].date, "2026-04-03");
    assert_eq!(res.days[1].total_amount, 50.00);

    assert_eq!(res.grand_total_amount, 95.35);
    assert_eq!(
        res.grand_totals_by_type,
        vec![
            PaymentTypeTotal {
                payment_type: 1,
                amount: 35.15,
            },
            PaymentTypeTotal {
                payment_type: 2,
                amount: 50.00,
            },
            PaymentTypeTotal {
                payment_type: 3,
                amount: 10.20,
            },
        ]
    );

    // Filter by date range and payment_type
    let filtered = list_payment_listing_inner(
        &pool,
        user_id,
        PaymentListingFilter {
            paid_at_gteq: Some("2026-04-01".to_string()),
            paid_at_lteq: Some("2026-04-01".to_string()),
            payment_type: Some(1),
        },
    )
    .await
    .unwrap();
    assert_eq!(filtered.total, 4);
    assert_eq!(filtered.filtered_total, 2);
    assert_eq!(filtered.grand_total_amount, 35.15);

    // Paginated payments index & filters (paid_at range + payment_type)
    let page1 = list_payments_inner(
        &pool,
        user_id,
        PaymentFilter {
            page: Some(1),
            per_page: Some(2),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(page1.total, 4);
    assert_eq!(page1.filtered_total, 4);
    assert_eq!(page1.items.len(), 2);
    assert_eq!(page1.items[0].paid_at.as_deref(), Some("2026-04-03"));

    let gteq_only = list_payments_inner(
        &pool,
        user_id,
        PaymentFilter {
            paid_at_gteq: Some("2026-04-02".to_string()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(gteq_only.filtered_total, 1);
    assert_eq!(gteq_only.items[0].paid_at.as_deref(), Some("2026-04-03"));

    let lteq_only = list_payments_inner(
        &pool,
        user_id,
        PaymentFilter {
            paid_at_lteq: Some("2026-04-01 23:59:59".to_string()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(lteq_only.filtered_total, 3);

    let by_filter = list_payments_inner(
        &pool,
        user_id,
        PaymentFilter {
            paid_at_gteq: Some("2026-04-01 09:00:00".to_string()),
            paid_at_lteq: Some("2026-04-01".to_string()),
            payment_type: Some(1),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(by_filter.total, 4);
    assert_eq!(by_filter.filtered_total, 2);
    assert!(by_filter
        .items
        .iter()
        .all(|p| p.payment_bank_check.is_some()));

    let two_bounds = list_payments_inner(
        &pool,
        user_id,
        PaymentFilter {
            paid_at_gteq: Some("2026-04-01".to_string()),
            paid_at_lteq: Some("2026-04-03".to_string()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(two_bounds.filtered_total, 4);

    let inverted = list_payments_inner(
        &pool,
        user_id,
        PaymentFilter {
            paid_at_gteq: Some("2026-04-05".to_string()),
            paid_at_lteq: Some("2026-04-01".to_string()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(inverted.total, 4);
    assert_eq!(inverted.filtered_total, 0);
    assert!(inverted.items.is_empty());
}
