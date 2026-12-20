use super::*;
use crate::commands::practitioners::{create_practitioner_inner, PractitionerInput};
use crate::test_support::{sample_patient_input, setup_test_db};
use std::fs;
use tempfile::NamedTempFile;

fn sample_patient(first_name: Option<&str>, last_name: &str) -> PatientInput {
    let mut input = sample_patient_input(first_name, last_name);
    input.birthdate = Some("1985-04-12".to_string());
    input.profession = Some("Architect".to_string());
    input.phone = Some("0142000001".to_string());
    input.mobile_phone = Some("0600000001".to_string());
    input.email = Some("patient@example.fr".to_string());
    input.address = Some("12 rue de la paix".to_string());
    input.postal_code = Some("75002".to_string());
    input.city = "paris".to_string();
    input.national_insurance_number = Some("1850475123456".to_string());
    input.note = Some("Allergy check".to_string());
    input
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "End-to-end test covering patient validation, filtering, pagination, and delete guard"
)]
async fn crud_titlecase_filters_pagination_and_delete_guard_for_patients() {
    let (pool, user, _) = setup_test_db().await;

    // Validation rejects short last_name/city, missing country, and invalid pod_grade
    let mut bad = sample_patient(Some("jean"), "A");
    bad.city = "P".to_string();
    bad.country_id = None;
    bad.pod_grade = Some(4);
    let err = create_patient_inner(&pool, user.id, bad).await.unwrap_err();
    let fields = err.validation_errors().unwrap();
    assert!(fields
        .iter()
        .any(|f| f.field == "last_name" && f.code == "too_short"));
    assert!(fields
        .iter()
        .any(|f| f.field == "city" && f.code == "too_short"));
    assert!(fields
        .iter()
        .any(|f| f.field == "country_id" && f.code == "required"));
    assert!(fields
        .iter()
        .any(|f| f.field == "pod_grade" && f.code == "invalid_pod_grade"));

    // Create practitioner for family_doctor_id
    let doc = create_practitioner_inner(
        &pool,
        user.id,
        PractitionerInput {
            speciality_id: Some(1),
            first_name: "Marc".to_string(),
            last_name: "House".to_string(),
            phone: None,
            mobile_phone: None,
            email: None,
            address: "1 Rue Santé".to_string(),
            postal_code: "69001".to_string(),
            city: "Lyon".to_string(),
            country_id: Some(75),
            note: None,
        },
    )
    .await
    .unwrap();

    let mut p1 = sample_patient(Some("jean-luc"), "picard");
    p1.diabetic = true;
    p1.family_doctor_id = Some(doc.id);
    let created = create_patient_inner(&pool, user.id, p1).await.unwrap();
    assert_eq!(created.first_name.as_deref(), Some("Jean-Luc"));
    assert_eq!(created.last_name.as_deref(), Some("Picard"));
    assert_eq!(created.address.as_deref(), Some("12 Rue De La Paix"));
    assert_eq!(created.city.as_deref(), Some("Paris"));
    assert_eq!(
        created.family_doctor_label.as_deref(),
        Some("Marc House (Lyon)")
    );

    let mut p2 = sample_patient(Some("marie"), "curie");
    p2.phone = Some("0199999999".to_string());
    p2.mobile_phone = Some("0788888888".to_string());
    let p2_created = create_patient_inner(&pool, user.id, p2).await.unwrap();

    // Filter by diabetic
    let diabetic_only = list_patients_inner(
        &pool,
        user.id,
        PatientFilter {
            diabetic: Some(true),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(diabetic_only.total, 2);
    assert_eq!(diabetic_only.filtered_total, 1);
    assert_eq!(diabetic_only.items[0].id, created.id);

    // Filter by phone OR mobile_phone
    let by_mobile = list_patients_inner(
        &pool,
        user.id,
        PatientFilter {
            phone: Some("078888".to_string()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(by_mobile.filtered_total, 1);
    assert_eq!(by_mobile.items[0].id, p2_created.id);

    // Pagination with per_page = 1
    let per_one = list_patients_inner(
        &pool,
        user.id,
        PatientFilter {
            page: Some(2),
            per_page: Some(1),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(per_one.items.len(), 1);
    assert_eq!(per_one.page, 2);

    // Finder autocomplete
    let found = finder_patients_inner(&pool, user.id, "pic", None)
        .await
        .unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].label, "Jean-Luc Picard (Paris)");

    // Block delete when patient has a treatment
    sqlx::query("INSERT INTO medical_treatments (user_id, patient_id, status) VALUES (?, ?, 0)")
        .bind(user.id)
        .bind(created.id)
        .execute(&pool)
        .await
        .unwrap();

    let blocked = delete_patient_inner(&pool, user.id, created.id)
        .await
        .unwrap_err();
    assert!(matches!(
        blocked,
        AppError::Blocked { ref code, .. } if code == "patient_has_treatments"
    ));

    // Delete works when treatments_count == 0
    delete_patient_inner(&pool, user.id, p2_created.id)
        .await
        .unwrap();
    let remaining = list_patients_inner(&pool, user.id, PatientFilter::default())
        .await
        .unwrap();
    assert_eq!(remaining.total, 1);
}

#[tokio::test]
async fn imports_utf16le_bom_google_contacts_csv_with_escaping_and_deduplication() {
    let (pool, user, _) = setup_test_db().await;

    let csv_content = concat!(
        "Given Name,Family Name,Birthday,Occupation,E-mail 1 - Value,Phone 1 - Value,Phone 2 - Value,Address 1 - Street,Address 1 - Postal Code,Address 1 - City,Notes\n",
        "jean & luc,o'connor,1980-02-01,Engineer,jean@test.fr,0102030405,0602030405,5 <rue> victor,75001,paris,\"Note with \"\"quotes\"\"\"\n",
        ",MissingFamily,,Teacher,,0100000000,,,,,\n",
        "NoFamily,,,,,,,,,,\n"
    );

    let mut utf16_bytes = vec![0xFFu8, 0xFEu8];
    for unit in csv_content.encode_utf16() {
        utf16_bytes.extend_from_slice(&unit.to_le_bytes());
    }

    let tmp = NamedTempFile::new().unwrap();
    fs::write(tmp.path(), &utf16_bytes).unwrap();

    let first_run = import_patients_csv_inner(&pool, user.id, tmp.path())
        .await
        .unwrap();
    assert_eq!(first_run.total_rows, 3);
    assert_eq!(first_run.imported_count, 2);
    assert_eq!(first_run.skipped_count, 1);

    let listed = list_patients_inner(&pool, user.id, PatientFilter::default())
        .await
        .unwrap();
    assert_eq!(listed.total, 2);

    let jean = listed
        .items
        .iter()
        .find(|p| p.phone.as_deref() == Some("0102030405"))
        .unwrap();
    assert_eq!(jean.first_name.as_deref(), Some("Jean &amp; Luc"));
    assert_eq!(jean.last_name.as_deref(), Some("O&#39;Connor"));
    assert_eq!(jean.address.as_deref(), Some("5 &lt;Rue&gt; Victor"));
    assert_eq!(jean.city.as_deref(), Some("Paris"));
    assert_eq!(jean.note.as_deref(), Some("Note with &quot;quotes&quot;"));

    // Re-importing the exact same file deduplicates all rows
    let second_run = import_patients_csv_inner(&pool, user.id, tmp.path())
        .await
        .unwrap();
    assert_eq!(second_run.total_rows, 3);
    assert_eq!(second_run.imported_count, 0);
    assert_eq!(second_run.skipped_count, 3);
}

#[tokio::test]
async fn handles_malformed_and_edge_case_csv_imports() {
    let (pool, user, _) = setup_test_db().await;

    // 1. Non-existent file
    let missing_err = import_patients_csv_inner(&pool, user.id, Path::new("/nonexistent/file.csv"))
        .await
        .unwrap_err();
    assert!(matches!(missing_err, AppError::Message { .. }));

    // 2. Empty file (0 bytes)
    let empty_file = NamedTempFile::new().unwrap();
    let empty_err = import_patients_csv_inner(&pool, user.id, empty_file.path())
        .await
        .unwrap_err();
    assert!(matches!(empty_err, AppError::Message { ref message } if message.contains("empty")));

    // 3. UTF-8 BOM followed by invalid UTF-8 bytes
    let invalid_utf8_bom = NamedTempFile::new().unwrap();
    fs::write(invalid_utf8_bom.path(), b"\xEF\xBB\xBF\xFF\xFE\x80").unwrap();
    let utf8_err = import_patients_csv_inner(&pool, user.id, invalid_utf8_bom.path())
        .await
        .unwrap_err();
    assert!(
        matches!(utf8_err, AppError::Message { ref message } if message.contains("valid UTF-8"))
    );

    // 4. Missing 'Family Name' header
    let bad_header = NamedTempFile::new().unwrap();
    fs::write(
        bad_header.path(),
        "Given Name,Phone 1 - Value\nJean,0102030405\n",
    )
    .unwrap();
    let header_err = import_patients_csv_inner(&pool, user.id, bad_header.path())
        .await
        .unwrap_err();
    assert!(
        matches!(header_err, AppError::Message { ref message } if message.contains("Family Name"))
    );

    // 5. Windows-1252 fallback + ragged short row (flexible mode)
    let cp1252_file = NamedTempFile::new().unwrap();
    // "Given Name,Family Name,Address 1 - City\nJérémy,Benoît,Écully\nShortRowOnly\n" in Windows-1252
    let mut cp1252_bytes = b"Given Name,Family Name,Address 1 - City\nJ".to_vec();
    cp1252_bytes.extend_from_slice(&[0xE9, b'r', 0xE9, b'm', b'y', b',']);
    cp1252_bytes.extend_from_slice(b"Beno\xEEt,\xC9cully\nShortRowOnly\n");
    fs::write(cp1252_file.path(), &cp1252_bytes).unwrap();

    let res = import_patients_csv_inner(&pool, user.id, cp1252_file.path())
        .await
        .unwrap();
    assert_eq!(res.total_rows, 2);
    assert_eq!(res.imported_count, 1);
    assert_eq!(res.skipped_count, 1);

    let listed = list_patients_inner(&pool, user.id, PatientFilter::default())
        .await
        .unwrap();
    assert_eq!(listed.items[0].first_name.as_deref(), Some("Jérémy"));
    assert_eq!(listed.items[0].last_name.as_deref(), Some("Benoît"));
    assert_eq!(listed.items[0].city.as_deref(), Some("Écully"));
}

#[test]
fn titlecases_words_and_escapes_html_rails_style() {
    assert_eq!(titlecase_words("jean-pierre"), "Jean-Pierre");
    assert_eq!(titlecase_words("10 rue de la paix"), "10 Rue De La Paix");
    assert_eq!(titlecase_words("école d'art"), "École D'Art");
    assert_eq!(titlecase_words("McDonald"), "McDonald");
    assert_eq!(titlecase_words(""), "");

    assert_eq!(
        csv_import::escape_html_rails(r#"A & B <tag> "q" 's' 1980/05/12"#),
        "A &amp; B &lt;tag&gt; &quot;q&quot; &#39;s&#39; 1980/05/12"
    );
}
