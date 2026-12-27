use super::*;
use crate::commands::patients::create_patient_inner;
use crate::commands::treatment_types::{create_treatment_type_inner, TreatmentTypeInput};
use crate::db::resolve_active_user;
use crate::models::Office;
use crate::test_support::{sample_patient_input, setup_test_db};

async fn setup_fixture() -> (SqlitePool, i64, i64, i64) {
    let (pool, user, _) = setup_test_db().await;

    let patient = create_patient_inner(
        &pool,
        user.id,
        sample_patient_input(Some("Alice"), "Martin"),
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
#[expect(
    clippy::too_many_lines,
    reason = "End-to-end test covering payment-sum invariant, status transitions, and delete guard"
)]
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
#[expect(
    clippy::too_many_lines,
    reason = "End-to-end test covering invoice PDF/mail preparation and valid-email guard"
)]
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
    let mut claire_input = sample_patient_input(Some("Claire"), "Bernard");
    claire_input.email = Some("claire.bernard@example.fr".to_string());
    claire_input.address = Some("8 Rue Garibaldi".to_string());
    claire_input.postal_code = Some("69006".to_string());
    let patient_with_email = create_patient_inner(&pool, user_id, claire_input)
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

    let prepared_en =
        prepare_treatment_invoice_inner(&pool, user_id, named_office, t_ok.id, PdfLocale::En, None)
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

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "End-to-end test covering mobile phone guard, preview, custom body, and validation"
)]
async fn prepares_treatment_invoice_message_with_sanitized_mobile_phone_only() {
    let (pool, user_id, patient_landline_only, tt_id) = setup_fixture().await;
    let (_, mut office) = resolve_active_user(&pool, Some(user_id)).await.unwrap();
    office.name = Some("Cabinet Lyon".to_string());

    // Landline in `phone` must not be used when `mobile_phone` is absent
    sqlx::query("UPDATE patients SET phone = ? WHERE id = ?")
        .bind("04 72 11 22 33")
        .bind(patient_landline_only)
        .execute(&pool)
        .await
        .unwrap();

    let t_no_mobile = create_treatment_inner(
        &pool,
        user_id,
        MedicalTreatmentInput {
            patient_id: Some(patient_landline_only),
            date: "2026-04-06".to_string(),
            location_id: Some(1),
            medical_treatment_type_id: Some(tt_id),
            price: Some(50.0),
            note: None,
        },
    )
    .await
    .unwrap();

    let err = prepare_treatment_invoice_message_preview_inner(
        &pool,
        user_id,
        office.clone(),
        t_no_mobile.id,
        PdfLocale::Fr,
    )
    .await
    .unwrap_err();
    assert!(matches!(
        err,
        AppError::Blocked { ref code, .. } if code == "patient_mobile_phone_required"
    ));

    // Patient with mobile_phone and no email succeeds
    let mut mobile_patient = sample_patient_input(Some("Lucas"), "Moreau");
    mobile_patient.email = None;
    mobile_patient.mobile_phone = Some("+33 (0)6 98 76 54 32".to_string());
    let pat_ok = create_patient_inner(&pool, user_id, mobile_patient)
        .await
        .unwrap();

    let t_ok = create_treatment_inner(
        &pool,
        user_id,
        MedicalTreatmentInput {
            patient_id: Some(pat_ok.id),
            date: "2026-04-06".to_string(),
            location_id: Some(2),
            medical_treatment_type_id: Some(tt_id),
            price: Some(50.0),
            note: None,
        },
    )
    .await
    .unwrap();

    let preview = prepare_treatment_invoice_message_preview_inner(
        &pool,
        user_id,
        office.clone(),
        t_ok.id,
        PdfLocale::Fr,
    )
    .await
    .unwrap();
    assert_eq!(preview.recipient_phone, "+33698765432");
    assert_eq!(preview.patient_name, "Lucas Moreau");
    assert_eq!(preview.attachment_name, format!("facture-{}.pdf", t_ok.id));
    assert!(preview.message_body.contains("Bonjour Lucas Moreau,"));

    let msg = prepare_treatment_invoice_message_inner(
        &pool,
        user_id,
        office.clone(),
        t_ok.id,
        PdfLocale::En,
        None,
        None,
    )
    .await
    .unwrap();
    assert_eq!(msg.recipient_phone.as_str(), "+33698765432");
    assert_eq!(msg.attachment_name, format!("invoice-{}.pdf", t_ok.id));
    assert!(msg.body.contains("Hello Lucas Moreau,"));
    assert!(msg.pdf_bytes.starts_with(b"%PDF-1.4\n"));

    let custom_msg = prepare_treatment_invoice_message_inner(
        &pool,
        user_id,
        office.clone(),
        t_ok.id,
        PdfLocale::Fr,
        None,
        Some("  Bonjour Lucas, voici votre facture.  "),
    )
    .await
    .unwrap();
    assert_eq!(custom_msg.body, "Bonjour Lucas, voici votre facture.");

    let empty_msg_err = prepare_treatment_invoice_message_inner(
        &pool,
        user_id,
        office.clone(),
        t_ok.id,
        PdfLocale::Fr,
        None,
        Some("   "),
    )
    .await
    .unwrap_err();
    assert!(empty_msg_err
        .validation_errors()
        .unwrap()
        .iter()
        .any(|f| f.field == "message_body" && f.code == "required"));

    let other_err = prepare_treatment_invoice_message_preview_inner(
        &pool,
        user_id + 999,
        office,
        t_ok.id,
        PdfLocale::Fr,
    )
    .await
    .unwrap_err();
    assert!(matches!(other_err, AppError::NotFound { .. }));
}
