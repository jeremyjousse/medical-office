pub mod builder;
pub mod clinical_docs;
pub mod reports;

pub use builder::{
    encode_winansi, format_eur, format_slip_date, load_signature_image_from_path,
    prepare_signature_image_from_dynamic, write_temp_pdf, PdfLocale, PdfSignatureImage,
};
pub use clinical_docs::{
    build_prescription_pdf, build_treatment_invoice_pdf, PrescriptionPdfData, TreatmentInvoiceData,
};
pub use reports::{build_bank_deposit_pdf, build_payment_listing_pdf};

#[cfg(test)]
mod tests {
    use super::builder::{encode_hex_inner, to_pdf_hex};
    use super::*;
    use crate::models::{
        BankCheckDepositRow, BankDepositDetail, BankDepositView, MedicalTreatmentView, Office,
        PatientView, Payment, PaymentListingDayGroup, PaymentListingFilter, PaymentListingResult,
        PaymentTypeTotal, PaymentView, Prescription, RailsBool, RailsDecimal,
    };
    use image::DynamicImage;

    #[test]
    fn winansi_encodes_french_accents_and_euro() {
        let bytes = encode_winansi("Chèque n° 42 — 1 250,00 €");
        assert_eq!(bytes[2], 0xE8); // è
        assert!(bytes.contains(&0xB0)); // °
        assert!(bytes.contains(&0x97)); // —
        assert!(bytes.contains(&0x80)); // €
    }

    #[test]
    fn format_eur_matches_french_currency_style() {
        assert_eq!(format_eur(Some(0.0)), "0,00\u{00A0}€");
        assert_eq!(format_eur(Some(42.5)), "42,50\u{00A0}€");
        assert_eq!(format_eur(Some(1250.0)), "1\u{00A0}250,00\u{00A0}€");
        assert_eq!(format_eur(Some(-12.34)), "-12,34\u{00A0}€");
        assert_eq!(format_eur(None), "—");
    }

    #[test]
    fn format_slip_date_localizes_en_and_fr() {
        assert_eq!(
            format_slip_date(Some("2026-02-05 10:00:00"), PdfLocale::Fr),
            "05 févr. 2026"
        );
        assert_eq!(
            format_slip_date(Some("2026-02-05"), PdfLocale::En),
            "05 Feb 2026"
        );
        assert_eq!(format_slip_date(None, PdfLocale::Fr), "");
    }

    #[test]
    fn bank_deposit_pdf_generates_valid_multipage_document() {
        let checks: Vec<BankCheckDepositRow> = (1..=60)
            .map(|i| BankCheckDepositRow {
                id: i,
                account_owner: Some(format!("Patient Élodie #{i}")),
                bank_name: Some("Crédit Agricole".to_string()),
                check_number: Some(format!("CHK-{i:04}")),
                amount: Some(RailsDecimal(25.0)),
                status: Some(1),
                bank_deposit_id: Some(7),
                payment_id: Some(i),
                paid_at: Some("2026-04-02".to_string()),
                patient_first_name: Some("Élodie".to_string()),
                patient_last_name: Some("Dupont".to_string()),
            })
            .collect();

        let detail = BankDepositDetail {
            deposit: BankDepositView {
                id: 7,
                deposit_type: Some(1),
                number: Some(42),
                amount: Some(RailsDecimal(1500.0)),
                user_id: Some(1),
                deposit_date: Some("2026-04-02".to_string()),
                bank_account_id: Some(1),
                bank_account_name: Some("Banque Populaire".to_string()),
                bank_account_number: Some(123_456_789),
                checks_count: 60,
                created_at: None,
                updated_at: None,
            },
            office: Office {
                id: 1,
                name: Some("Cabinet Médical".to_string()),
                address: Some("10 Rue de la Paix".to_string()),
                city: Some("Lyon".to_string()),
                postal_code: Some("69001".to_string()),
                country_id: Some(73),
                ..Default::default()
            },
            checks,
        };

        let bytes = build_bank_deposit_pdf(&detail, PdfLocale::Fr);
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.starts_with("%PDF-1.4\n"));
        assert!(text.ends_with("%%EOF\n"));
        assert!(text.contains("/Type /Page"));
        assert!(text.contains("/Count 2") || text.contains("/Count 3"));
        assert!(text.contains(&to_pdf_hex("Bordereau de remise en banque")));
        assert!(text.contains(&to_pdf_hex("Total 1\u{00A0}500,00\u{00A0}€")));
    }

    #[test]
    fn payment_listing_pdf_handles_empty_and_multipage() {
        let empty = PaymentListingResult {
            days: vec![],
            grand_total_amount: 0.0,
            grand_totals_by_type: vec![],
            filtered_total: 0,
            total: 0,
        };
        let empty_bytes =
            build_payment_listing_pdf(&empty, &PaymentListingFilter::default(), PdfLocale::En);
        let empty_text = String::from_utf8_lossy(&empty_bytes);
        assert!(empty_text.starts_with("%PDF-1.4\n"));
        assert!(empty_text.contains(&to_pdf_hex("No records found.")));

        let payments: Vec<PaymentView> = (1..=65)
            .map(|i| PaymentView {
                id: i,
                medical_treatment_id: Some(i),
                paid_at: Some("2026-04-02 00:00:00".to_string()),
                payment_type: Some(if i % 2 == 0 { 1 } else { 3 }),
                amount: Some(RailsDecimal(50.0)),
                user_id: Some(1),
                bank_deposit_id: None,
                created_at: None,
                updated_at: None,
                patient_id: Some(i),
                patient_first_name: Some("Jean".to_string()),
                patient_last_name: Some("Martin".to_string()),
                treatment_type_name: Some("Consultation ostéopathie".to_string()),
                treatment_date: Some("2026-04-02".to_string()),
                treatment_price: Some(RailsDecimal(50.0)),
                payment_bank_check: None,
            })
            .collect();

        let listing = PaymentListingResult {
            days: vec![PaymentListingDayGroup {
                date: "2026-04-02".to_string(),
                payments,
                total_amount: 3250.0,
                totals_by_type: vec![
                    PaymentTypeTotal {
                        payment_type: 1,
                        amount: 1600.0,
                    },
                    PaymentTypeTotal {
                        payment_type: 3,
                        amount: 1650.0,
                    },
                ],
            }],
            grand_total_amount: 3250.0,
            grand_totals_by_type: vec![
                PaymentTypeTotal {
                    payment_type: 1,
                    amount: 1600.0,
                },
                PaymentTypeTotal {
                    payment_type: 3,
                    amount: 1650.0,
                },
            ],
            filtered_total: 65,
            total: 65,
        };

        let bytes = build_payment_listing_pdf(
            &listing,
            &PaymentListingFilter {
                paid_at_gteq: Some("2026-04-01".to_string()),
                paid_at_lteq: Some("2026-04-30".to_string()),
                payment_type: None,
            },
            PdfLocale::Fr,
        );
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.starts_with("%PDF-1.4\n"));
        assert!(text.ends_with("%%EOF\n"));
        assert!(!text.contains("/Count 1\n"));
        assert!(text.contains(&encode_hex_inner("Listing des paiements")));
        assert!(text.contains(&encode_hex_inner("3\u{00A0}250,00\u{00A0}€")));
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "End-to-end test fixture covering signed invoice and prescription PDFs"
    )]
    fn treatment_invoice_and_prescription_pdfs_render_shared_header_and_signature() {
        let sig_img = prepare_signature_image_from_dynamic(&DynamicImage::ImageRgba8(
            image::ImageBuffer::from_pixel(40, 20, image::Rgba([0, 0, 0, 0])),
        ))
        .unwrap();

        let data = TreatmentInvoiceData {
            office: Office {
                id: 1,
                name: Some("Cabinet Podologie Étoile".to_string()),
                address: Some("12 Avenue Victor Hugo".to_string()),
                city: Some("Lyon".to_string()),
                postal_code: Some("69002".to_string()),
                country_id: Some(75),
                phone: Some("04 72 00 11 22".to_string()),
                website: Some("https://cabinet-etoile.fr".to_string()),
                email: Some("contact@cabinet-etoile.fr".to_string()),
                practitioner_first_name: Some("Jérémy".to_string()),
                practitioner_last_name: Some("Jousse".to_string()),
                practitioner_title: Some("Pédicure-Podologue DE".to_string()),
                adeli_number: Some("69701234567".to_string()),
                rpps_number: Some("10101234567".to_string()),
                ..Default::default()
            },
            patient: PatientView {
                id: 9,
                first_name: Some("Élodie".to_string()),
                last_name: Some("Dupont".to_string()),
                birthdate: None,
                profession: None,
                phone: None,
                mobile_phone: None,
                email: Some("elodie@example.fr".to_string()),
                address: Some("5 Rue de la République".to_string()),
                postal_code: Some("69001".to_string()),
                city: Some("Lyon".to_string()),
                country_id: Some(75),
                country_name: Some("France".to_string()),
                national_insurance_number: None,
                family_doctor_id: None,
                family_doctor_label: None,
                physical_therapists_id: None,
                physical_therapists_label: None,
                osteopath_id: None,
                osteopath_label: None,
                legal_guardian_id: None,
                note: None,
                diabetic: Some(RailsBool(false)),
                universal_healthcare_coverage: Some(RailsBool(false)),
                long_duration_disease: Some(RailsBool(false)),
                diabete_network_id: None,
                pod_grade: Some(2),
                user_id: Some(1),
                created_at: None,
                updated_at: None,
                treatments_count: 1,
            },
            treatment: MedicalTreatmentView {
                id: 42,
                user_id: Some(1),
                patient_id: Some(9),
                patient_first_name: Some("Élodie".to_string()),
                patient_last_name: Some("Dupont".to_string()),
                patient_city: Some("Lyon".to_string()),
                date: Some("2026-03-10".to_string()),
                location_id: Some(1),
                medical_treatment_type_id: Some(3),
                treatment_type_name: Some("Semelles orthopédiques".to_string()),
                treatment_type_price: Some(RailsDecimal(140.0)),
                price: Some(RailsDecimal(140.0)),
                note: None,
                status: Some(0),
                payments_count: 1,
                payments_total: RailsDecimal(50.0),
                created_at: None,
                updated_at: None,
            },
            payments: vec![Payment {
                id: 7,
                medical_treatment_id: Some(42),
                paid_at: Some("2026-03-10 00:00:00".to_string()),
                payment_type: Some(1),
                amount: Some(RailsDecimal(50.0)),
                user_id: Some(1),
                bank_deposit_id: None,
                created_at: None,
                updated_at: None,
            }],
            signature: Some(sig_img.clone()),
        };

        let fr_bytes = build_treatment_invoice_pdf(&data, PdfLocale::Fr);
        let fr_text = String::from_utf8_lossy(&fr_bytes);
        assert!(fr_text.starts_with("%PDF-1.4\n"));
        assert!(fr_text.ends_with("%%EOF\n"));
        assert!(fr_text.contains(&encode_hex_inner("Facture")));
        assert!(fr_text.contains(&encode_hex_inner("Jérémy Jousse")));
        assert!(fr_text.contains(&encode_hex_inner("Pédicure-Podologue DE")));
        assert!(fr_text.contains(&encode_hex_inner("N° ADELI : 69701234567")));
        assert!(fr_text.contains(&encode_hex_inner("N° RPPS : 10101234567")));
        assert!(fr_text.contains(&encode_hex_inner("Cabinet Podologie Étoile")));
        assert!(fr_text.contains(&encode_hex_inner("140,00\u{00A0}€")));
        assert!(fr_text.contains("/Subtype /Image"));
        assert!(fr_text.contains("/Im1 Do"));

        let mut paid_data = data.clone();
        paid_data.treatment.status = Some(1);
        paid_data.treatment.location_id = Some(2);
        paid_data.payments = vec![];
        paid_data.signature = None;
        let en_bytes = build_treatment_invoice_pdf(&paid_data, PdfLocale::En);
        let en_text = String::from_utf8_lossy(&en_bytes);
        assert!(en_text.contains(&encode_hex_inner("Invoice")));
        assert!(en_text.contains(&encode_hex_inner("Home")));
        assert!(en_text.contains(&encode_hex_inner("Status: Paid")));
        assert!(!en_text.contains("/Subtype /Image"));

        let insoles_rx = PrescriptionPdfData {
            office: data.office.clone(),
            patient: data.patient.clone(),
            prescription: Prescription {
                id: 101,
                user_id: 1,
                patient_id: 9,
                prescription_type: "orthopedic_insoles".to_string(),
                date: "2026-04-10".to_string(),
                pod_grade: None,
                care_location: None,
                annual_sessions: None,
                note: Some("Contrôle dans 6 mois".to_string()),
                created_at: None,
                updated_at: None,
            },
            signature: Some(sig_img.clone()),
        };
        let insoles_bytes = build_prescription_pdf(&insoles_rx, PdfLocale::Fr);
        let insoles_text = String::from_utf8_lossy(&insoles_bytes);
        assert!(insoles_text.contains(&encode_hex_inner("Ordonnance")));
        assert!(insoles_text.contains(&encode_hex_inner("Lyon, le 10 avr. 2026")));
        assert!(insoles_text.contains(&encode_hex_inner("Une paire d’orthèses plantaires")));
        assert!(insoles_text.contains(&encode_hex_inner("Contrôle dans 6 mois")));
        assert!(insoles_text.contains("/Im1 Do"));

        let pod_rx = PrescriptionPdfData {
            office: data.office,
            patient: data.patient,
            prescription: Prescription {
                id: 102,
                user_id: 1,
                patient_id: 9,
                prescription_type: "pod_gradation".to_string(),
                date: "2026-04-10".to_string(),
                pod_grade: Some(2),
                care_location: Some("DOMICILE".to_string()),
                annual_sessions: Some(5),
                note: None,
                created_at: None,
                updated_at: None,
            },
            signature: Some(sig_img),
        };
        let pod_bytes = build_prescription_pdf(&pod_rx, PdfLocale::Fr);
        let pod_text = String::from_utf8_lossy(&pod_bytes);
        assert!(pod_text.contains(&encode_hex_inner(
            "Prescription relative au traitement de l’affection de longue durée reconnue"
        )));
        assert!(pod_text.contains(&encode_hex_inner(
            "Patient diabétique à risque podologique de grade : 2"
        )));
        assert!(pod_text.contains(&encode_hex_inner(
            "Prescription de soins à DOMICILE de prévention"
        )));
        assert!(pod_text.contains(&encode_hex_inner("Nombre de séances annuelles : 5")));
    }
}
