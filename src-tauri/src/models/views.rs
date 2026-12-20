use crate::models::{Office, PaymentBankCheck, RailsBool, RailsDecimal};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct PatientView {
    pub id: i64,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub birthdate: Option<String>,
    pub profession: Option<String>,
    pub phone: Option<String>,
    pub mobile_phone: Option<String>,
    pub email: Option<String>,
    pub address: Option<String>,
    pub postal_code: Option<String>,
    pub city: Option<String>,
    pub country_id: Option<i64>,
    pub country_name: Option<String>,
    pub national_insurance_number: Option<String>,
    pub family_doctor_id: Option<i64>,
    pub family_doctor_label: Option<String>,
    pub physical_therapists_id: Option<i64>,
    pub physical_therapists_label: Option<String>,
    pub osteopath_id: Option<i64>,
    pub osteopath_label: Option<String>,
    pub legal_guardian_id: Option<i64>,
    pub note: Option<String>,
    pub diabetic: Option<RailsBool>,
    pub universal_healthcare_coverage: Option<RailsBool>,
    pub long_duration_disease: Option<RailsBool>,
    pub diabete_network_id: Option<i64>,
    pub pod_grade: Option<i64>,
    pub user_id: Option<i64>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub treatments_count: i64,
}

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

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct BankDepositView {
    pub id: i64,
    pub deposit_type: Option<i64>,
    pub number: Option<i64>,
    pub amount: Option<RailsDecimal>,
    pub user_id: Option<i64>,
    pub deposit_date: Option<String>,
    pub bank_account_id: Option<i64>,
    pub bank_account_name: Option<String>,
    pub bank_account_number: Option<i64>,
    pub checks_count: i64,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct BankCheckDepositRow {
    pub id: i64,
    pub account_owner: Option<String>,
    pub bank_name: Option<String>,
    pub check_number: Option<String>,
    pub amount: Option<RailsDecimal>,
    pub status: Option<i64>,
    pub bank_deposit_id: Option<i64>,
    pub payment_id: Option<i64>,
    pub paid_at: Option<String>,
    pub patient_first_name: Option<String>,
    pub patient_last_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BankDepositDetail {
    pub deposit: BankDepositView,
    pub office: Office,
    pub checks: Vec<BankCheckDepositRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaymentView {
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
    pub payment_bank_check: Option<PaymentBankCheck>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct PaymentListingFilter {
    pub paid_at_gteq: Option<String>,
    pub paid_at_lteq: Option<String>,
    pub payment_type: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PaymentTypeTotal {
    pub payment_type: i64,
    pub amount: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaymentListingDayGroup {
    pub date: String,
    pub payments: Vec<PaymentView>,
    pub total_amount: f64,
    pub totals_by_type: Vec<PaymentTypeTotal>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaymentListingResult {
    pub days: Vec<PaymentListingDayGroup>,
    pub grand_total_amount: f64,
    pub grand_totals_by_type: Vec<PaymentTypeTotal>,
    pub filtered_total: i64,
    pub total: i64,
}
