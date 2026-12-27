use crate::error::{is_valid_email, AppError, ValidationBuilder};
use crate::models::{Office, PatientView};
use crate::pdf::{write_temp_pdf, PdfLocale};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static MESSAGE_STAGE_COUNTER: AtomicU64 = AtomicU64::new(0);
const MESSAGE_STAGE_MAX_AGE: Duration = Duration::from_secs(3600);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SanitizedMobilePhone(String);

impl SanitizedMobilePhone {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_string(self) -> String {
        self.0
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PreparedMessagePreview {
    pub recipient_phone: String,
    pub patient_name: String,
    pub message_body: String,
    pub attachment_name: String,
}

pub(crate) async fn open_path_in_viewer_async(path: PathBuf) -> Result<(), AppError> {
    tauri::async_runtime::spawn_blocking(move || open_path_in_macos_viewer(&path))
        .await
        .map_err(|e| AppError::message(format!("Failed to launch viewer task: {e}")))?
}

pub(crate) async fn open_temp_pdf_in_viewer(
    prefix: String,
    bytes: Vec<u8>,
) -> Result<(), AppError> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = write_temp_pdf(&prefix, &bytes)?;
        open_path_in_macos_viewer(&path)
    })
    .await
    .map_err(|e| AppError::message(format!("Failed to open PDF in viewer: {e}")))?
}

pub(crate) async fn send_pdf_mail_draft(
    pdf_prefix: String,
    recipient_email: String,
    subject: String,
    body: String,
    pdf_bytes: Vec<u8>,
) -> Result<(), AppError> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = write_temp_pdf(&pdf_prefix, &pdf_bytes)?;
        open_apple_mail_draft(&recipient_email, &subject, &body, &path)
    })
    .await
    .map_err(|e| AppError::message(format!("Failed to launch Apple Mail task: {e}")))?
}

pub(crate) async fn send_pdf_apple_message(
    pdf_prefix: String,
    attachment_name: String,
    recipient_phone: SanitizedMobilePhone,
    body: String,
    pdf_bytes: Vec<u8>,
) -> Result<(), AppError> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = stage_message_pdf(&pdf_prefix, &attachment_name, &pdf_bytes)?;
        send_via_apple_messages(recipient_phone.as_str(), &body, &path)
    })
    .await
    .map_err(|e| AppError::message(format!("Failed to launch Apple Messages task: {e}")))?
}

#[must_use]
pub(crate) fn patient_full_name(patient: &PatientView) -> String {
    [
        patient.first_name.as_deref().unwrap_or("").trim(),
        patient.last_name.as_deref().unwrap_or("").trim(),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" ")
}

#[must_use]
pub(crate) fn build_patient_message_body<F>(
    patient: &PatientView,
    office: &Office,
    locale: PdfLocale,
    build_intro: F,
) -> String
where
    F: FnOnce(&str) -> String,
{
    let patient_name = patient_full_name(patient);

    let greeting = match (locale, patient_name.is_empty()) {
        (PdfLocale::Fr, true) => "Bonjour,".to_string(),
        (PdfLocale::Fr, false) => format!("Bonjour {patient_name},"),
        (PdfLocale::En, true) => "Hello,".to_string(),
        (PdfLocale::En, false) => format!("Hello {patient_name},"),
    };

    let intro = build_intro(&patient_name);

    let office_name = office.name.as_deref().map_or("", str::trim);
    let closing = match (locale, office_name.is_empty()) {
        (PdfLocale::Fr, true) => "Cordialement,".to_string(),
        (PdfLocale::Fr, false) => format!("Cordialement,\n{office_name}"),
        (PdfLocale::En, true) => "Best regards,".to_string(),
        (PdfLocale::En, false) => format!("Best regards,\n{office_name}"),
    };

    format!("{greeting}\n\n{intro}\n\n{closing}")
}

pub(crate) fn build_patient_mail_envelope<F>(
    patient: &PatientView,
    office: &Office,
    locale: PdfLocale,
    missing_email_message: &str,
    build_intro: F,
) -> Result<(String, String), AppError>
where
    F: FnOnce(&str) -> String,
{
    let recipient_email = patient.email.as_deref().map_or("", str::trim).to_string();
    if recipient_email.is_empty() || !is_valid_email(&recipient_email) {
        return Err(AppError::blocked(
            "patient_email_required",
            missing_email_message,
        ));
    }

    let body = build_patient_message_body(patient, office, locale, build_intro);
    Ok((recipient_email, body))
}

/// Sanitize and normalize `patient.mobile_phone` exclusively (never falls back to `patient.phone`).
#[must_use]
pub(crate) fn sanitize_mobile_phone(raw: Option<&str>) -> Option<SanitizedMobilePhone> {
    let trimmed = raw.map(str::trim).filter(|s| !s.is_empty())?;
    let mut has_plus = false;
    let mut digits = String::with_capacity(trimmed.len());

    for ch in trimmed.chars() {
        if ch == '+' && !has_plus && digits.is_empty() {
            has_plus = true;
        } else if ch.is_ascii_digit() {
            digits.push(ch);
        } else if !matches!(
            ch,
            ' ' | '\t' | '\u{00A0}' | '\u{202F}' | '.' | '-' | '_' | '(' | ')' | '/'
        ) {
            return None;
        }
    }

    if digits.is_empty() {
        return None;
    }

    if !has_plus {
        if let Some(rest) = digits.strip_prefix("00") {
            if rest.is_empty() {
                return None;
            }
            has_plus = true;
            digits = rest.to_string();
        }
    }

    if has_plus {
        if let Some(after_330) = digits.strip_prefix("330") {
            if after_330.len() == 9
                && after_330.as_bytes()[0].is_ascii_digit()
                && after_330.as_bytes()[0] != b'0'
            {
                digits = format!("33{after_330}");
            }
        }
    } else if digits.len() == 10 {
        if let Some(national_rest) = digits.strip_prefix('0') {
            if national_rest.as_bytes()[0] != b'0' {
                has_plus = true;
                digits = format!("33{national_rest}");
            }
        }
    }

    if digits.len() < 6 || digits.len() > 15 || !digits.bytes().any(|b| b != b'0') {
        return None;
    }

    Some(SanitizedMobilePhone(if has_plus {
        format!("+{digits}")
    } else {
        digits
    }))
}

pub(crate) fn require_patient_mobile_phone(
    patient: &PatientView,
    missing_phone_message: &str,
) -> Result<SanitizedMobilePhone, AppError> {
    sanitize_mobile_phone(patient.mobile_phone.as_deref())
        .ok_or_else(|| AppError::blocked("patient_mobile_phone_required", missing_phone_message))
}

pub(crate) fn resolve_message_body<F>(
    custom_body: Option<&str>,
    patient: &PatientView,
    office: &Office,
    locale: PdfLocale,
    build_intro: F,
) -> Result<String, AppError>
where
    F: FnOnce(&str) -> String,
{
    match custom_body {
        Some(raw) => {
            let mut v = ValidationBuilder::new();
            let validated = v.required_len("message_body", raw, 1, 4000);
            v.finish()?;
            Ok(validated)
        }
        None => Ok(build_patient_message_body(
            patient,
            office,
            locale,
            build_intro,
        )),
    }
}

fn stage_message_pdf(
    prefix: &str,
    attachment_name: &str,
    bytes: &[u8],
) -> Result<PathBuf, AppError> {
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        let messages_dir = home.join("Library/Messages");
        if messages_dir.is_dir() {
            let staging_root = messages_dir.join("Attachments/medical-office");
            if let Ok(path) = write_staged_pdf_in(&staging_root, attachment_name, bytes) {
                return Ok(path);
            }
        }
    }
    write_temp_pdf(prefix, bytes)
}

fn write_staged_pdf_in(
    staging_root: &Path,
    attachment_name: &str,
    bytes: &[u8],
) -> Result<PathBuf, std::io::Error> {
    fs::create_dir_all(staging_root)?;
    prune_stale_staged_dirs(staging_root);

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let seq = MESSAGE_STAGE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let batch_dir = staging_root.join(format!("{nanos}-{seq}"));
    fs::create_dir_all(&batch_dir)?;

    let file_path = batch_dir.join(attachment_name);
    fs::write(&file_path, bytes)?;
    Ok(file_path)
}

fn prune_stale_staged_dirs(staging_root: &Path) {
    let Ok(entries) = fs::read_dir(staging_root) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let Ok(modified) = meta.modified() else {
            continue;
        };
        if let Ok(age) = now.duration_since(modified) {
            if age > MESSAGE_STAGE_MAX_AGE {
                let _ = fs::remove_dir_all(&path);
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn open_path_in_macos_viewer(path: &Path) -> Result<(), AppError> {
    let status = std::process::Command::new("open")
        .arg(path)
        .status()
        .map_err(|e| AppError::message(format!("Failed to launch macOS viewer: {e}")))?;
    if !status.success() {
        return Err(AppError::message(format!(
            "macOS viewer exited with status {status}."
        )));
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn open_path_in_macos_viewer(_path: &Path) -> Result<(), AppError> {
    Err(AppError::message(
        "Opening in the default viewer is only supported on macOS.",
    ))
}

#[cfg(target_os = "macos")]
fn open_apple_mail_draft(
    recipient: &str,
    subject: &str,
    body: &str,
    attachment_path: &Path,
) -> Result<(), AppError> {
    const MAIL_DRAFT_SCRIPT: &str = r#"on run argv
    set recipientEmail to item 1 of argv
    set mailSubject to item 2 of argv
    set mailBody to item 3 of argv
    set attachmentPath to item 4 of argv
    set attachmentFile to POSIX file attachmentPath as alias

    tell application "Mail"
        activate
        set newMessage to make new outgoing message with properties {subject:mailSubject, content:mailBody & linefeed & linefeed, visible:true}
        tell newMessage
            make new to recipient at end of to recipients with properties {address:recipientEmail}
            make new attachment with properties {file name:attachmentFile} at after the last paragraph
        end tell
    end tell
end run"#;

    let path_str = attachment_path
        .to_str()
        .ok_or_else(|| AppError::message("Temporary PDF path is not valid UTF-8."))?;

    let output = std::process::Command::new("osascript")
        .arg("-e")
        .arg(MAIL_DRAFT_SCRIPT)
        .args([recipient, subject, body, path_str])
        .output()
        .map_err(|e| AppError::message(format!("Failed to launch Apple Mail: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let detail = if stderr.is_empty() {
            format!("osascript exited with status {}", output.status)
        } else {
            stderr
        };
        return Err(AppError::message(format!(
            "Failed to prepare email draft in Apple Mail: {detail}"
        )));
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn open_apple_mail_draft(
    _recipient: &str,
    _subject: &str,
    _body: &str,
    _attachment_path: &Path,
) -> Result<(), AppError> {
    Err(AppError::message(
        "Apple Mail integration is only supported on macOS.",
    ))
}

#[cfg(target_os = "macos")]
fn send_via_apple_messages(
    recipient_phone: &str,
    body: &str,
    attachment_path: &Path,
) -> Result<(), AppError> {
    const MESSAGES_SEND_SCRIPT: &str = r#"on run argv
    set recipientPhone to item 1 of argv
    set messageText to item 2 of argv
    set attachmentPath to item 3 of argv
    set attachmentFile to POSIX file attachmentPath as alias

    tell application "Messages"
        activate
        set matchingChats to (every chat whose id ends with (";-;" & recipientPhone))
        if (count of matchingChats) > 0 then
            set targetChat to item 1 of matchingChats
            send messageText to targetChat
            send attachmentFile to targetChat
            return
        end if

        set imessageAccounts to (every account whose service type = iMessage and enabled is true)
        set lastError to ""
        if (count of imessageAccounts) > 0 then
            set imessageAccount to item 1 of imessageAccounts
            set textSent to false
            try
                set imessageBuddy to participant recipientPhone of imessageAccount
                send messageText to imessageBuddy
                set textSent to true
                send attachmentFile to imessageBuddy
                return
            on error errMsg
                if textSent then
                    error errMsg
                end if
                set lastError to errMsg
            end try
        end if

        set smsAccounts to (every account whose service type = SMS and enabled is true)
        if (count of smsAccounts) > 0 then
            set smsAccount to item 1 of smsAccounts
            set smsBuddy to participant recipientPhone of smsAccount
            send messageText to smsBuddy
            send attachmentFile to smsBuddy
        else if lastError is not "" then
            error lastError
        else
            error "No enabled iMessage or SMS account is available in Apple Messages."
        end if
    end tell
end run"#;

    let path_str = attachment_path
        .to_str()
        .ok_or_else(|| AppError::message("Temporary PDF path is not valid UTF-8."))?;

    let output = std::process::Command::new("osascript")
        .arg("-e")
        .arg(MESSAGES_SEND_SCRIPT)
        .args([recipient_phone, body, path_str])
        .output()
        .map_err(|e| AppError::message(format!("Failed to launch Apple Messages: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let detail = if stderr.is_empty() {
            format!("osascript exited with status {}", output.status)
        } else {
            stderr
        };
        return Err(AppError::message(format!(
            "Failed to send message via Apple Messages: {detail}"
        )));
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn send_via_apple_messages(
    _recipient_phone: &str,
    _body: &str,
    _attachment_path: &Path,
) -> Result<(), AppError> {
    Err(AppError::message(
        "Apple Messages integration is only supported on macOS.",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::RailsBool;

    fn sample_patient(phone: Option<&str>, mobile_phone: Option<&str>) -> PatientView {
        PatientView {
            id: 1,
            first_name: Some("Alice".to_string()),
            last_name: Some("Martin".to_string()),
            birthdate: None,
            profession: None,
            phone: phone.map(str::to_string),
            mobile_phone: mobile_phone.map(str::to_string),
            email: None,
            address: None,
            postal_code: None,
            city: Some("Lyon".to_string()),
            country_id: None,
            country_name: None,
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
            pod_grade: None,
            user_id: Some(1),
            created_at: None,
            updated_at: None,
            treatments_count: 0,
        }
    }

    #[test]
    fn sanitizes_and_normalizes_mobile_phone_numbers() {
        let phone = |s: &str| Some(SanitizedMobilePhone(s.to_string()));
        assert_eq!(
            sanitize_mobile_phone(Some("06 12 34 56 78")),
            phone("+33612345678")
        );
        assert_eq!(
            sanitize_mobile_phone(Some("07.88.99.00.11")),
            phone("+33788990011")
        );
        assert_eq!(
            sanitize_mobile_phone(Some("06-12-34-56-78")),
            phone("+33612345678")
        );
        assert_eq!(
            sanitize_mobile_phone(Some("+33 (0)6 12 34 56 78")),
            phone("+33612345678")
        );
        assert_eq!(
            sanitize_mobile_phone(Some("00 33 (0)6 12 34 56 78")),
            phone("+33612345678")
        );
        assert_eq!(
            sanitize_mobile_phone(Some("+41 79 123 45 67")),
            phone("+41791234567")
        );
        assert_eq!(sanitize_mobile_phone(None), None);
        assert_eq!(sanitize_mobile_phone(Some("   ")), None);
        assert_eq!(sanitize_mobile_phone(Some("06123")), None);
        assert_eq!(sanitize_mobile_phone(Some("00000000")), None);
        assert_eq!(sanitize_mobile_phone(Some("06 12 34 ext 5")), None);
        assert_eq!(sanitize_mobile_phone(Some("06+12345678")), None);
    }

    #[test]
    fn require_patient_mobile_phone_ignores_landline_phone() {
        let only_landline = sample_patient(Some("04 72 00 11 22"), None);
        let err = require_patient_mobile_phone(&only_landline, "missing mobile").unwrap_err();
        assert!(matches!(
            err,
            AppError::Blocked { ref code, .. } if code == "patient_mobile_phone_required"
        ));

        let with_mobile = sample_patient(Some("04 72 00 11 22"), Some("06 11 22 33 44"));
        assert_eq!(
            require_patient_mobile_phone(&with_mobile, "missing mobile")
                .unwrap()
                .as_str(),
            "+33611223344"
        );
    }

    #[test]
    fn writes_staged_pdf_with_clean_attachment_name() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_staged_pdf_in(dir.path(), "facture-42.pdf", b"%PDF-1.4\n").unwrap();
        assert_eq!(
            path.file_name().and_then(|n| n.to_str()),
            Some("facture-42.pdf")
        );
        assert_eq!(fs::read(&path).unwrap(), b"%PDF-1.4\n");
    }
}
