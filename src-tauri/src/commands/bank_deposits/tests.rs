use super::*;
use crate::commands::bank_accounts::{
    create_bank_account_inner, get_bank_account_inner, BankAccountInput,
};
use crate::commands::patients::create_patient_inner;
use crate::commands::payments::{
    create_payment_inner, delete_payment_inner, get_payment_inner, PaymentBankCheckInput,
    PaymentInput,
};
use crate::commands::treatment_types::{create_treatment_type_inner, TreatmentTypeInput};
use crate::commands::treatments::{create_treatment_inner, MedicalTreatmentInput};
use crate::test_support::{sample_patient_input, setup_test_db};
use sqlx::SqlitePool;

async fn setup_deposit_fixture() -> (SqlitePool, i64, Office, i64, Vec<i64>) {
    let (pool, user, office) = setup_test_db().await;

    let mut patient_input = sample_patient_input(Some("Jean"), "Moreau");
    patient_input.city = "Paris".to_string();
    let patient = create_patient_inner(&pool, user.id, patient_input)
        .await
        .unwrap();

    let tt = create_treatment_type_inner(
        &pool,
        user.id,
        TreatmentTypeInput {
            name: "Consultation".to_string(),
            price: Some(50.0),
        },
    )
    .await
    .unwrap();

    let bank_account = create_bank_account_inner(
        &pool,
        user.id,
        BankAccountInput {
            bank_name: "Societe Generale".to_string(),
            account_number: Some(123_456_789),
            bank_check_deposit_number: Some(10),
        },
    )
    .await
    .unwrap();

    let mut check_ids = Vec::new();
    for (date, amount, num) in [
        ("2026-03-05", 20.15, "C-2"),
        ("2026-03-01", 29.85, "C-1"),
        ("2099-12-31", 40.00, "C-FUTURE"),
    ] {
        let t = create_treatment_inner(
            &pool,
            user.id,
            MedicalTreatmentInput {
                patient_id: Some(patient.id),
                date: date.to_string(),
                location_id: Some(1),
                medical_treatment_type_id: Some(tt.id),
                price: Some(50.0),
                note: None,
            },
        )
        .await
        .unwrap();
        let pay = create_payment_inner(
            &pool,
            user.id,
            PaymentInput {
                medical_treatment_id: Some(t.id),
                paid_at: date.to_string(),
                payment_type: Some(1),
                amount: Some(amount),
                payment_bank_check: Some(PaymentBankCheckInput {
                    account_owner: "Moreau".to_string(),
                    bank_name: "LCL".to_string(),
                    check_number: num.to_string(),
                }),
            },
        )
        .await
        .unwrap();
        check_ids.push(pay.payment_bank_check.unwrap().id);
    }

    (pool, user.id, office, bank_account.id, check_ids)
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "End-to-end test covering atomic bank deposit creation, validation rollback, and deletion"
)]
async fn atomic_bank_deposit_create_show_and_destroy() {
    let (pool, user_id, office, ba_id, check_ids) = setup_deposit_fixture().await;

    // Pending checks as of 2026-04-01 excludes future-dated check and sorts by paid_at ASC
    let pending = list_pending_bank_checks_inner(&pool, user_id, "2026-04-01")
        .await
        .unwrap();
    assert_eq!(pending.len(), 2);
    assert_eq!(pending[0].id, check_ids[1]); // 2026-03-01 first
    assert_eq!(pending[1].id, check_ids[0]); // 2026-03-05 second

    // Reject invalid check id without mutating bank_account counter or checks
    let invalid_err = create_bank_deposit_inner(
        &pool,
        user_id,
        office.clone(),
        BankDepositInput {
            deposit_type: Some(1),
            bank_account_id: Some(ba_id),
            payment_bank_check_ids: vec![check_ids[0], 999_999],
        },
    )
    .await
    .unwrap_err();
    assert!(invalid_err
        .validation_errors()
        .unwrap()
        .iter()
        .any(|f| f.code == "invalid_bank_check"));
    assert_eq!(
        get_bank_account_inner(&pool, user_id, ba_id)
            .await
            .unwrap()
            .bank_check_deposit_number,
        Some(10)
    );

    // Create deposit atomically with both pending checks
    let detail = create_bank_deposit_inner(
        &pool,
        user_id,
        office.clone(),
        BankDepositInput {
            deposit_type: Some(1),
            bank_account_id: Some(ba_id),
            payment_bank_check_ids: vec![check_ids[0], check_ids[1]],
        },
    )
    .await
    .unwrap();

    assert_eq!(detail.deposit.number, Some(11));
    assert_eq!(detail.deposit.amount.unwrap().0, 50.0);
    assert_eq!(detail.deposit.checks_count, 2);
    // Show checks ordered by payments.paid_at ASC
    assert_eq!(detail.checks[0].check_number.as_deref(), Some("C-1"));
    assert_eq!(detail.checks[1].check_number.as_deref(), Some("C-2"));
    assert_eq!(detail.checks[0].status, Some(1));

    // Bank account counter incremented to 11
    assert_eq!(
        get_bank_account_inner(&pool, user_id, ba_id)
            .await
            .unwrap()
            .bank_check_deposit_number,
        Some(11)
    );

    // Pending list now has 0 checks as of 2026-04-01
    assert!(list_pending_bank_checks_inner(&pool, user_id, "2026-04-01")
        .await
        .unwrap()
        .is_empty());

    // Linked payment has bank_deposit_id set and cannot be deleted
    let linked_pid = detail.checks[0].payment_id.unwrap();
    assert_eq!(
        get_payment_inner(&pool, user_id, linked_pid)
            .await
            .unwrap()
            .bank_deposit_id,
        Some(detail.deposit.id)
    );
    assert!(delete_payment_inner(&pool, user_id, linked_pid)
        .await
        .is_err());

    // Double-depositing already cashed check is rejected
    let dup_err = create_bank_deposit_inner(
        &pool,
        user_id,
        office.clone(),
        BankDepositInput {
            deposit_type: Some(1),
            bank_account_id: Some(ba_id),
            payment_bank_check_ids: vec![check_ids[0]],
        },
    )
    .await
    .unwrap_err();
    assert!(dup_err
        .validation_errors()
        .unwrap()
        .iter()
        .any(|f| f.code == "invalid_bank_check"));

    // Filter index by deposit_type and number
    let filtered = list_bank_deposits_inner(
        &pool,
        user_id,
        BankDepositFilter {
            deposit_type: Some(1),
            number: Some(11),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(filtered.filtered_total, 1);

    // Atomic delete resets checks (status = 0, bank_deposit_id = NULL) & payments (bank_deposit_id = NULL)
    delete_bank_deposit_inner(&pool, user_id, detail.deposit.id)
        .await
        .unwrap();
    assert!(
        get_bank_deposit_view_inner(&pool, user_id, detail.deposit.id)
            .await
            .is_err()
    );
    assert_eq!(
        get_payment_inner(&pool, user_id, linked_pid)
            .await
            .unwrap()
            .bank_deposit_id,
        None
    );
    let pending_after_delete = list_pending_bank_checks_inner(&pool, user_id, "2026-04-01")
        .await
        .unwrap();
    assert_eq!(pending_after_delete.len(), 2);
}
