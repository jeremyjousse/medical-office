use crate::commands::patients::PatientInput;
use crate::db::{initialize_empty_schema_and_seed, resolve_active_user};
use crate::models::{Office, User};
use sqlx::sqlite::SqlitePoolOptions;
use sqlx::SqlitePool;

pub async fn setup_test_db() -> (SqlitePool, User, Office) {
    let pool = SqlitePoolOptions::new()
        .connect("sqlite::memory:")
        .await
        .unwrap();
    initialize_empty_schema_and_seed(&pool).await.unwrap();
    let (user, office) = resolve_active_user(&pool, None).await.unwrap();
    (pool, user, office)
}

#[must_use]
pub fn sample_patient_input(first_name: Option<&str>, last_name: &str) -> PatientInput {
    PatientInput {
        first_name: first_name.map(str::to_string),
        last_name: last_name.to_string(),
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
    }
}
