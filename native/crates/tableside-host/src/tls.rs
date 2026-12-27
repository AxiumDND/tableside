use std::fs;
use std::path::{Path, PathBuf};

use axum_server::tls_rustls::RustlsConfig;
use base64::Engine;
use rcgen::{CertificateParams, DistinguishedName, DnType, KeyPair, SanType};
use sha2::{Digest, Sha256};

pub struct HouseCert {
    pub cert_pem: String,
    pub key_pem: String,
}

impl HouseCert {
    pub async fn rustls_config(&self) -> anyhow::Result<RustlsConfig> {
        Ok(RustlsConfig::from_pem(
            self.cert_pem.clone().into_bytes(),
            self.key_pem.clone().into_bytes(),
        )
        .await?)
    }
}

fn tls_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("vtt-tls")
}

pub fn fingerprint(data_dir: &Path) -> Option<String> {
    let pem = fs::read_to_string(tls_dir(data_dir).join("cert.pem")).ok()?;
    let der = pem_to_der(&pem)?;
    let digest = Sha256::digest(der);
    Some(hex::encode(digest))
}

fn pem_to_der(pem: &str) -> Option<Vec<u8>> {
    let body: String = pem
        .lines()
        .filter(|line| !line.starts_with("-----"))
        .collect();
    Engine::decode(&base64::engine::general_purpose::STANDARD, body).ok()
}

pub fn install_crypto() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

fn hostname() -> anyhow::Result<String> {
    Ok(std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .unwrap_or_default())
}

pub fn load_or_create(data_dir: &Path) -> anyhow::Result<HouseCert> {
    let dir = tls_dir(data_dir);
    let key_path = dir.join("key.pem");
    let cert_path = dir.join("cert.pem");
    if key_path.is_file() && cert_path.is_file() {
        return Ok(HouseCert {
            cert_pem: fs::read_to_string(cert_path)?,
            key_pem: fs::read_to_string(key_path)?,
        });
    }
    fs::create_dir_all(&dir)?;
    let mut names = vec!["localhost".to_string(), "127.0.0.1".to_string()];
    if let Ok(host) = std::env::var("TABLESIDE_ADVERTISE_HOST") {
        let host = host.trim().to_string();
        if !host.is_empty() && !names.iter().any(|name| name == &host) {
            names.push(host);
        }
    }
    if let Ok(hostname) = hostname() {
        if !hostname.is_empty() && !names.iter().any(|name| name == &hostname) {
            names.push(hostname);
        }
    }
    let mut params = CertificateParams::new(names.clone())?;
    params.distinguished_name = DistinguishedName::new();
    params
        .distinguished_name
        .push(DnType::CommonName, "Tableside local table");
    params.subject_alt_names = names
        .iter()
        .map(|name| {
            if let Ok(ip) = name.parse() {
                Ok(SanType::IpAddress(ip))
            } else {
                Ok(SanType::DnsName(name.as_str().try_into()?))
            }
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    let key = KeyPair::generate()?;
    let cert = params.self_signed(&key)?;
    let cert_pem = cert.pem();
    let key_pem = key.serialize_pem();
    fs::write(&cert_path, &cert_pem)?;
    fs::write(&key_path, &key_pem)?;
    Ok(HouseCert { cert_pem, key_pem })
}
