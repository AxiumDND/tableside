use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use parking_lot::Mutex;
use reqwest::blocking::Client;
use reqwest::Certificate;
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

#[derive(Debug, Deserialize)]
struct ErrorBody {
    error: Option<String>,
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
                if pinned != &fingerprint && inner.origin == origin {
                    return Err("The house certificate changed. Ask the DM before trusting it.".into());
                }
            }
            inner.origin = origin.clone();
            inner.code = code;
            inner.fingerprint = Some(fingerprint.clone());
            inner.http = Some(client_with_cert(&pem)?);
        }
        save_pin(&fingerprint);
        let inner = self.inner.lock();
        let http = inner.http.as_ref().unwrap();
        let url = format!("{}/api/gate?code={}", inner.origin, inner.code);
        let response = http.get(url).send().map_err(|e| e.to_string())?;
        if !response.status().is_success() {
            return Err(read_error(response));
        }
        let body: serde_json::Value = response.json().map_err(|e| e.to_string())?;
        let protocol = body.get("protocolVersion").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        if protocol != 0 && protocol != PROTOCOL_VERSION {
            return Err("Install the player client from the same release as the DM.".into());
        }
        Ok(fingerprint)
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

    pub fn login(&self, username: &str, password: &str) -> Result<VttPlayerSession, String> {
        self.post_session(
            "/api/login",
            serde_json::json!({
                "code": self.inner.lock().code,
                "username": username,
                "password": password
            }),
        )
    }

    pub fn table(&self) -> Result<VttTableSnapshot, String> {
        let inner = self.inner.lock();
        let http = inner.http.as_ref().ok_or("Connect to a table first.")?;
        let mut req = http.get(format!("{}/api/table", inner.origin));
        if let Some(cookie) = &inner.cookie {
            req = req.header("Cookie", cookie);
        }
        let response = req.send().map_err(|e| e.to_string())?;
        if !response.status().is_success() {
            return Err(read_error(response));
        }
        response.json().map_err(|e| e.to_string())
    }

    pub fn picture(&self, path: &str) -> Result<Vec<u8>, String> {
        self.get_bytes(path)
    }

    pub fn move_token(&self, token_id: &str, x: f32, y: f32) -> Result<VttTableSnapshot, String> {
        let inner = self.inner.lock();
        let http = inner.http.as_ref().ok_or("Connect to a table first.")?;
        let mut req = http.post(format!("{}/api/token-move", inner.origin)).json(&serde_json::json!({
            "tokenId": token_id,
            "x": x,
            "y": y
        }));
        if let Some(cookie) = &inner.cookie {
            req = req.header("Cookie", cookie);
        }
        let response = req.send().map_err(|e| e.to_string())?;
        if !response.status().is_success() {
            return Err(read_error(response));
        }
        response.json().map_err(|e| e.to_string())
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
        response.bytes().map(|b| b.to_vec()).map_err(|e| e.to_string())
    }

    fn post_session(&self, path: &str, body: serde_json::Value) -> Result<VttPlayerSession, String> {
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
            return Err(read_error(response));
        }
        response.json().map_err(|e| e.to_string())
    }
}

fn client_with_cert(pem: &str) -> Result<Client, String> {
    let cert = Certificate::from_pem(pem.as_bytes()).map_err(|e| e.to_string())?;
    Client::builder()
        .danger_accept_invalid_certs(true)
        .add_root_certificate(cert)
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
    let connector = native_tls_connect(host, stream)?;
    let der = connector.ok_or("The house host did not present a certificate.")?;
    Ok(der_to_pem(&der))
}

fn native_tls_connect(host: &str, stream: std::net::TcpStream) -> Result<Option<Vec<u8>>, String> {
    // Use rustls to read the presented certificate, then pin it.
    let mut root = rustls::RootCertStore::empty();
    let _ = &mut root;
    let config = rustls::ClientConfig::builder()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(CaptureCert { der: Mutex::new(None) }))
        .with_no_client_auth();
    let server_name = rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|e| e.to_string())?;
    let mut conn = rustls::ClientConnection::new(Arc::new(config), server_name).map_err(|e| e.to_string())?;
    let mut stream = stream;
    while conn.is_handshaking() {
        conn.complete_io(&mut stream).map_err(|e| e.to_string())?;
    }
    Ok(conn
        .peer_certificates()
        .and_then(|certs| certs.first().map(|c| c.as_ref().to_vec())))
}

#[derive(Debug)]
struct CaptureCert {
    der: Mutex<Option<Vec<u8>>>,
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
        _message: &[u8],
        _cert: &rustls::pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &rustls::pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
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

fn fingerprint_pem(pem: &str) -> String {
    let body: String = pem.lines().filter(|l| !l.starts_with("-----")).collect();
    let der = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, body).unwrap_or_default();
    hex_encode(&Sha256::digest(der))
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn read_error(response: reqwest::blocking::Response) -> String {
    response
        .json::<ErrorBody>()
        .ok()
        .and_then(|body| body.error)
        .unwrap_or_else(|| "The table refused that request.".into())
}

fn pin_path() -> PathBuf {
    player_data_dir().join("house-cert.sha256")
}

fn cookie_path() -> PathBuf {
    player_data_dir().join("session.cookie")
}

fn load_pin() -> Option<String> {
    fs::read_to_string(pin_path()).ok().map(|s| s.trim().to_string())
}

fn save_pin(value: &str) {
    let _ = fs::create_dir_all(player_data_dir());
    let _ = fs::write(pin_path(), value);
}

fn load_cookie() -> Option<String> {
    fs::read_to_string(cookie_path()).ok()
}

fn save_cookie(value: &str) {
    let _ = fs::create_dir_all(player_data_dir());
    let _ = fs::write(cookie_path(), value);
}
