use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use parking_lot::Mutex;
use reqwest::blocking::Client;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tableside_core::paths::player_data_dir;
use tableside_core::version::PROTOCOL_VERSION;
use tableside_core::vtt::{parse_table_link, VttPlayerSession, VttTableSnapshot};

#[derive(Clone)]
pub struct TableClient {
    inner: Arc<Mutex<Inner>>,
}

struct Inner {
    http: Option<Client>,
    origin: String,
    code: String,
    cookie: Option<String>,
    fingerprint: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TableRequestError {
    pub message: String,
    pub status: Option<u16>,
    pub reset_required: bool,
}

impl TableRequestError {
    pub fn session_ended(&self) -> bool {
        matches!(self.status, Some(401 | 403))
    }
}

impl std::fmt::Display for TableRequestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<TableRequestError> for String {
    fn from(error: TableRequestError) -> Self {
        error.message
    }
}

impl From<String> for TableRequestError {
    fn from(message: String) -> Self {
        Self {
            message,
            status: None,
            reset_required: false,
        }
    }
}

impl From<&str> for TableRequestError {
    fn from(message: &str) -> Self {
        message.to_string().into()
    }
}

#[derive(Debug, Deserialize)]
struct ErrorBody {
    error: Option<String>,
    #[serde(default, rename = "resetRequired")]
    reset_required: bool,
}

impl TableClient {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                http: None,
                origin: String::new(),
                code: String::new(),
                cookie: load_cookie(),
                fingerprint: load_pin(),
            })),
        }
    }

    pub fn connect(&self, link: &str) -> Result<String, String> {
        let (origin, code) = parse_table_link(link).ok_or("Paste the table link the DM copied.")?;
        let pem = fetch_peer_cert(&origin)?;
        let fingerprint = fingerprint_pem(&pem);
        {
            let mut inner = self.inner.lock();
            if let Some(pinned) = &inner.fingerprint {
                if pinned != &fingerprint {
                    return Err(
                        "The house certificate changed. Ask the DM before trusting it.".into(),
                    );
                }
            }
            inner.origin = origin.clone();
            inner.code = code;
            inner.fingerprint = Some(fingerprint.clone());
            inner.http = Some(client_with_cert(&pem)?);
        }
        save_pin(&fingerprint);
        save_cert_pem(&pem);
        let inner = self.inner.lock();
        let http = inner.http.as_ref().unwrap();
        let url = format!("{}/api/gate?code={}", inner.origin, inner.code);
        let response = http.get(url).send().map_err(|e| e.to_string())?;
        if !response.status().is_success() {
            return Err(read_error(response));
        }
        let body: serde_json::Value = response.json().map_err(|e| e.to_string())?;
        let protocol = body
            .get("protocolVersion")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32;
        if protocol != 0 && protocol != PROTOCOL_VERSION {
            return Err("Install the player client from the same release as the DM.".into());
        }
        save_link(link);
        Ok(fingerprint)
    }

    pub fn saved_link() -> Option<String> {
        load_link()
    }

    pub fn has_cookie(&self) -> bool {
        self.inner.lock().cookie.is_some()
    }

    pub fn me(&self) -> Result<VttPlayerSession, TableRequestError> {
        let inner = self.inner.lock();
        let http = inner.http.as_ref().ok_or("Connect to a table first.")?;
        let mut req = http.get(format!("{}/api/me", inner.origin));
        if let Some(cookie) = &inner.cookie {
            req = req.header("Cookie", cookie);
        }
        let response = req.send().map_err(|e| e.to_string())?;
        if !response.status().is_success() {
            return Err(read_request_error(response));
        }
        response.json().map_err(|e| e.to_string().into())
    }

    pub fn register(
        &self,
        username: &str,
        password: &str,
        confirm: &str,
        character: &str,
    ) -> Result<VttPlayerSession, String> {
        self.post_session(
            "/api/register",
            serde_json::json!({
                "code": self.inner.lock().code,
                "username": username,
                "password": password,
                "confirmPassword": confirm,
                "characterName": character
            }),
        )
    }

    pub fn login(
        &self,
        username: &str,
        password: &str,
    ) -> Result<VttPlayerSession, TableRequestError> {
        self.post_session_result(
            "/api/login",
            serde_json::json!({
                "code": self.inner.lock().code,
                "username": username,
                "password": password
            }),
        )
    }

    pub fn rename(&self, character_name: &str) -> Result<VttPlayerSession, TableRequestError> {
        let inner = self.inner.lock();
        let http = inner.http.as_ref().ok_or("Connect to a table first.")?;
        let mut req = http
            .patch(format!("{}/api/me", inner.origin))
            .json(&serde_json::json!({ "characterName": character_name }));
        if let Some(cookie) = &inner.cookie {
            req = req.header("Cookie", cookie);
        }
        let response = req.send().map_err(|e| e.to_string())?;
        if !response.status().is_success() {
            return Err(read_request_error(response));
        }
        response.json().map_err(|e| e.to_string().into())
    }

    pub fn logout(&self) -> Result<(), String> {
        let mut inner = self.inner.lock();
        let result = if let Some(http) = inner.http.as_ref() {
            let mut req = http.post(format!("{}/api/logout", inner.origin));
            if let Some(cookie) = &inner.cookie {
                req = req.header("Cookie", cookie);
            }
            req.send().map(|_| ()).map_err(|e| e.to_string())
        } else {
            Ok(())
        };
        forget_cookie(&mut inner);
        result
    }

    pub fn forget_session(&self) {
        forget_cookie(&mut self.inner.lock());
    }

    pub fn reset_password(
        &self,
        username: &str,
        password: &str,
        confirm: &str,
    ) -> Result<VttPlayerSession, String> {
        self.post_session(
            "/api/reset-password",
            serde_json::json!({
                "code": self.inner.lock().code,
                "username": username,
                "password": password,
                "confirmPassword": confirm
            }),
        )
    }

    pub fn table(&self) -> Result<VttTableSnapshot, TableRequestError> {
        let inner = self.inner.lock();
        let http = inner.http.as_ref().ok_or("Connect to a table first.")?;
        let mut req = http.get(format!("{}/api/table", inner.origin));
        if let Some(cookie) = &inner.cookie {
            req = req.header("Cookie", cookie);
        }
        let response = req.send().map_err(|e| e.to_string())?;
        if !response.status().is_success() {
            return Err(read_request_error(response));
        }
        response.json().map_err(|e| e.to_string().into())
    }

    pub fn picture(&self, path: &str) -> Result<Vec<u8>, String> {
        self.get_bytes(path)
    }

    pub fn move_token(
        &self,
        token_id: &str,
        x: f32,
        y: f32,
    ) -> Result<VttTableSnapshot, TableRequestError> {
        let inner = self.inner.lock();
        let http = inner.http.as_ref().ok_or("Connect to a table first.")?;
        let mut req =
            http.post(format!("{}/api/token-move", inner.origin))
                .json(&serde_json::json!({
                    "tokenId": token_id,
                    "x": x,
                    "y": y
                }));
        if let Some(cookie) = &inner.cookie {
            req = req.header("Cookie", cookie);
        }
        let response = req.send().map_err(|e| e.to_string())?;
        if !response.status().is_success() {
            return Err(read_request_error(response));
        }
        response.json().map_err(|e| e.to_string().into())
    }

    fn get_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        let inner = self.inner.lock();
        let http = inner.http.as_ref().ok_or("Connect to a table first.")?;
        let url = if path.starts_with("http") {
            path.to_string()
        } else {
            format!("{}{path}", inner.origin)
        };
        let mut req = http.get(url);
        if let Some(cookie) = &inner.cookie {
            req = req.header("Cookie", cookie);
        }
        let response = req.send().map_err(|e| e.to_string())?;
        if !response.status().is_success() {
            return Err(read_error(response));
        }
        response
            .bytes()
            .map(|b| b.to_vec())
            .map_err(|e| e.to_string())
    }

    fn post_session(
        &self,
        path: &str,
        body: serde_json::Value,
    ) -> Result<VttPlayerSession, String> {
        self.post_session_result(path, body).map_err(Into::into)
    }

    fn post_session_result(
        &self,
        path: &str,
        body: serde_json::Value,
    ) -> Result<VttPlayerSession, TableRequestError> {
        let mut inner = self.inner.lock();
        let http = inner.http.as_ref().ok_or("Connect to a table first.")?;
        let response = http
            .post(format!("{}{path}", inner.origin))
            .json(&body)
            .send()
            .map_err(|e| e.to_string())?;
        if let Some(cookie) = response
            .headers()
            .get(reqwest::header::SET_COOKIE)
            .and_then(|v| v.to_str().ok())
        {
            let value = cookie.split(';').next().unwrap_or(cookie).to_string();
            inner.cookie = Some(value.clone());
            save_cookie(&value);
        }
        if !response.status().is_success() {
            return Err(read_request_error(response));
        }
        response.json().map_err(|e| e.to_string().into())
    }
}

fn forget_cookie(inner: &mut Inner) {
    inner.cookie = None;
    let _ = fs::remove_file(cookie_path());
    // Recreate the HTTP client so its cookie store also forgets the session.
    if let Ok(pem) = fs::read_to_string(cert_pem_path()) {
        if let Ok(http) = client_with_cert(&pem) {
            inner.http = Some(http);
        }
    }
}

fn client_with_cert(pem: &str) -> Result<Client, String> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let der = pem_to_der(pem).ok_or("The house certificate could not be read.")?;
    let config = rustls::ClientConfig::builder()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinnedHouseCert { der }))
        .with_no_client_auth();
    Client::builder()
        .use_preconfigured_tls(config)
        .cookie_store(true)
        .build()
        .map_err(|e| e.to_string())
}

fn fetch_peer_cert(origin: &str) -> Result<String, String> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let url = url::Url::parse(origin).map_err(|e| e.to_string())?;
    let host = url.host_str().ok_or("The table link has no host.")?;
    let port = url.port().unwrap_or(443);
    let stream = std::net::TcpStream::connect((host, port)).map_err(|e| e.to_string())?;
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(8)))
        .ok();
    stream
        .set_write_timeout(Some(std::time::Duration::from_secs(8)))
        .ok();
    let der = capture_peer_cert(host, stream)?;
    Ok(der_to_pem(&der))
}

fn capture_peer_cert(host: &str, stream: std::net::TcpStream) -> Result<Vec<u8>, String> {
    let captured = Arc::new(Mutex::new(None));
    let config = rustls::ClientConfig::builder()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(CaptureCert {
            der: captured.clone(),
        }))
        .with_no_client_auth();
    let server_name =
        rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|e| e.to_string())?;
    let mut conn =
        rustls::ClientConnection::new(Arc::new(config), server_name).map_err(|e| e.to_string())?;
    let mut stream = stream;
    while conn.is_handshaking() {
        conn.complete_io(&mut stream).map_err(|e| e.to_string())?;
    }
    let der = captured.lock().clone();
    der.ok_or_else(|| "The house host did not present a certificate.".into())
}

#[derive(Debug)]
struct CaptureCert {
    der: Arc<Mutex<Option<Vec<u8>>>>,
}

impl rustls::client::danger::ServerCertVerifier for CaptureCert {
    fn verify_server_cert(
        &self,
        end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        _server_name: &rustls::pki_types::ServerName<'_>,
        _ocsp: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        *self.der.lock() = Some(end_entity.as_ref().to_vec());
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

#[derive(Debug)]
struct PinnedHouseCert {
    der: Vec<u8>,
}

impl rustls::client::danger::ServerCertVerifier for PinnedHouseCert {
    fn verify_server_cert(
        &self,
        end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        _server_name: &rustls::pki_types::ServerName<'_>,
        _ocsp: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        if end_entity.as_ref() == self.der.as_slice() {
            Ok(rustls::client::danger::ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General(
                "The house certificate does not match the trusted certificate.".into(),
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn der_to_pem(der: &[u8]) -> String {
    let b64 = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, der);
    let mut pem = String::from("-----BEGIN CERTIFICATE-----\n");
    for chunk in b64.as_bytes().chunks(64) {
        pem.push_str(std::str::from_utf8(chunk).unwrap_or(""));
        pem.push('\n');
    }
    pem.push_str("-----END CERTIFICATE-----\n");
    pem
}

fn pem_to_der(pem: &str) -> Option<Vec<u8>> {
    let body: String = pem
        .lines()
        .filter(|line| !line.starts_with("-----"))
        .collect();
    base64::Engine::decode(&base64::engine::general_purpose::STANDARD, body).ok()
}

fn fingerprint_pem(pem: &str) -> String {
    let der = pem_to_der(pem).unwrap_or_default();
    hex_encode(&Sha256::digest(der))
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn read_error(response: reqwest::blocking::Response) -> String {
    read_request_error(response).message
}

fn read_request_error(response: reqwest::blocking::Response) -> TableRequestError {
    let status = response.status().as_u16();
    match response.json::<ErrorBody>() {
        Ok(body) => TableRequestError {
            message: body
                .error
                .unwrap_or_else(|| "The table refused that request.".into()),
            status: Some(status),
            reset_required: body.reset_required,
        },
        Err(_) => TableRequestError {
            message: "The table refused that request.".into(),
            status: Some(status),
            reset_required: false,
        },
    }
}

fn pin_path() -> PathBuf {
    player_data_dir().join("house-cert.sha256")
}

fn cert_pem_path() -> PathBuf {
    player_data_dir().join("house-cert.pem")
}

fn cookie_path() -> PathBuf {
    player_data_dir().join("session.cookie")
}

fn link_path() -> PathBuf {
    player_data_dir().join("table.link")
}

fn load_link() -> Option<String> {
    fs::read_to_string(link_path())
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn save_link(value: &str) {
    let _ = fs::create_dir_all(player_data_dir());
    let _ = fs::write(link_path(), value);
}

fn load_pin() -> Option<String> {
    fs::read_to_string(pin_path())
        .ok()
        .map(|s| s.trim().to_string())
}

fn save_pin(value: &str) {
    let _ = fs::create_dir_all(player_data_dir());
    let _ = fs::write(pin_path(), value);
}

fn save_cert_pem(pem: &str) {
    let _ = fs::create_dir_all(player_data_dir());
    let _ = fs::write(cert_pem_path(), pem);
}

fn load_cookie() -> Option<String> {
    fs::read_to_string(cookie_path()).ok()
}

fn save_cookie(value: &str) {
    let _ = fs::create_dir_all(player_data_dir());
    let _ = fs::write(cookie_path(), value);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_cert_rejects_a_different_certificate() {
        let pinned = PinnedHouseCert { der: vec![1, 2, 3] };
        let other = rustls::pki_types::CertificateDer::from(vec![9, 9, 9]);
        let name = rustls::pki_types::ServerName::try_from("localhost").unwrap();
        let result = rustls::client::danger::ServerCertVerifier::verify_server_cert(
            &pinned,
            &other,
            &[],
            &name,
            &[],
            rustls::pki_types::UnixTime::now(),
        );
        assert!(result.is_err());
    }

    #[test]
    fn unauthorized_and_closed_table_end_the_session() {
        let kicked = TableRequestError {
            message: "Sign in with your username and password.".into(),
            status: Some(401),
            reset_required: false,
        };
        let closed = TableRequestError {
            message: "The DM has not opened the table.".into(),
            status: Some(403),
            reset_required: false,
        };
        let refused = TableRequestError {
            message: "The table refused that request.".into(),
            status: Some(500),
            reset_required: false,
        };
        let offline = TableRequestError::from("connection refused");
        assert!(kicked.session_ended());
        assert!(closed.session_ended());
        assert!(!refused.session_ended());
        assert!(!offline.session_ended());
    }

    #[test]
    fn login_reset_required_is_read_from_the_host_body() {
        let body: ErrorBody = serde_json::from_str(
            r#"{"error":"The DM reset this password. Choose a new password.","resetRequired":true}"#,
        )
        .unwrap();
        assert!(body.reset_required);
        assert_eq!(
            body.error.as_deref(),
            Some("The DM reset this password. Choose a new password.")
        );
    }
}
