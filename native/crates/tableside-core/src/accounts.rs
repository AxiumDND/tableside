use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine;
use chrono::Utc;
use rand::RngCore;
use scrypt::{scrypt, Params};
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;

use crate::vtt::{
    parse_character_name, parse_password, parse_username, username_key, FieldResult, VttPublicSeat,
    VttSeatStatus, VTT_MAX_SEATS,
};

const SCRYPT_LOG_N: u8 = 14;
const SCRYPT_R: u32 = 8;
const SCRYPT_P: u32 = 1;
const SCRYPT_KEYLEN: usize = 64;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredAccount {
    pub id: String,
    pub username: String,
    pub character_name: String,
    pub password_hash: Option<String>,
    pub password_reset_required: bool,
    pub kicked: bool,
    pub created_at: String,
    pub last_seen_at: Option<String>,
    pub assigned_token_id: Option<String>,
    pub assigned_token_label: Option<String>,
    pub assigned_map_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountFile {
    pub table_code: String,
    pub accounts: Vec<StoredAccount>,
}

impl Default for AccountFile {
    fn default() -> Self {
        Self {
            table_code: new_table_code(),
            accounts: Vec::new(),
        }
    }
}

pub struct AccountStore {
    pub path: PathBuf,
}

impl AccountStore {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join("vtt-table.json"),
        }
    }

    pub fn load(&self) -> AccountFile {
        let Ok(raw) = fs::read_to_string(&self.path) else {
            return AccountFile::default();
        };
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap_or(serde_json::Value::Null);
        let table_code = parsed
            .get("tableCode")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(new_table_code);
        let accounts = parsed
            .get("accounts")
            .and_then(|v| v.as_array())
            .map(|rows| rows.iter().filter_map(normalize_account).collect())
            .unwrap_or_default();
        AccountFile {
            table_code,
            accounts,
        }
    }

    pub fn save(&self, file: &AccountFile) -> std::io::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(file).unwrap_or_else(|_| "{}".into()))?;
        fs::rename(tmp, &self.path)?;
        Ok(())
    }
}

fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub fn new_table_code() -> String {
    let mut bytes = [0u8; 9];
    rand::rng().fill_bytes(&mut bytes);
    Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, bytes)
}

fn normalize_account(raw: &serde_json::Value) -> Option<StoredAccount> {
    let id = raw.get("id")?.as_str()?.to_string();
    let username = match parse_username(raw.get("username").and_then(|v| v.as_str())) {
        FieldResult::Ok(value) => value,
        FieldResult::Err(_) => return None,
    };
    let character_name = match parse_character_name(
        raw.get("characterName")
            .and_then(|v| v.as_str())
            .or(Some(username.as_str())),
    ) {
        FieldResult::Ok(value) => value,
        FieldResult::Err(_) => return None,
    };
    let password_hash = raw
        .get("passwordHash")
        .and_then(|v| v.as_str())
        .filter(|v| v.starts_with("scrypt$"))
        .map(ToOwned::to_owned);
    Some(StoredAccount {
        id,
        username,
        character_name,
        password_reset_required: raw
            .get("passwordResetRequired")
            .and_then(|v| v.as_bool())
            .unwrap_or(password_hash.is_none())
            || password_hash.is_none(),
        password_hash,
        kicked: raw.get("kicked").and_then(|v| v.as_bool()).unwrap_or(false),
        created_at: raw
            .get("createdAt")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        last_seen_at: raw
            .get("lastSeenAt")
            .and_then(|v| v.as_str())
            .map(ToOwned::to_owned),
        assigned_token_id: nonempty(raw.get("assignedTokenId")),
        assigned_token_label: nonempty(raw.get("assignedTokenLabel")),
        assigned_map_path: nonempty(raw.get("assignedMapPath")),
    })
}

fn nonempty(value: Option<&serde_json::Value>) -> Option<String> {
    value
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(ToOwned::to_owned)
}

pub fn hash_password(password: &str) -> String {
    let mut salt = [0u8; 16];
    rand::rng().fill_bytes(&mut salt);
    let params = Params::new(SCRYPT_LOG_N, SCRYPT_R, SCRYPT_P).expect("scrypt params");
    let mut derived = [0u8; SCRYPT_KEYLEN];
    scrypt(password.as_bytes(), &salt, &params, &mut derived).expect("scrypt");
    format!(
        "scrypt$16384$8$1${}${}",
        hex::encode(salt),
        hex::encode(derived)
    )
}

pub fn verify_password(password: &str, stored: Option<&str>) -> bool {
    let Some(stored) = stored else { return false };
    if !stored.starts_with("scrypt$") {
        return false;
    }
    let parts: Vec<&str> = stored.split('$').collect();
    if parts.len() != 6 {
        return false;
    }
    let n: u32 = parts[1].parse().unwrap_or(0);
    let r: u32 = parts[2].parse().unwrap_or(0);
    let p: u32 = parts[3].parse().unwrap_or(0);
    let Ok(salt) = hex::decode(parts[4]) else {
        return false;
    };
    let Ok(expected) = hex::decode(parts[5]) else {
        return false;
    };
    if n == 0 || r == 0 || p == 0 || salt.is_empty() || expected.is_empty() {
        return false;
    }
    let log_n = (n as f32).log2() as u8;
    if 1u32 << log_n != n {
        return false;
    }
    let Ok(params) = Params::new(log_n, r, p) else {
        return false;
    };
    let mut derived = vec![0u8; expected.len()];
    if scrypt(password.as_bytes(), &salt, &params, &mut derived).is_err() {
        return false;
    }
    derived.ct_eq(&expected).into()
}

pub fn find_account<'a>(file: &'a AccountFile, username: &str) -> Option<&'a StoredAccount> {
    let key = username_key(username);
    file.accounts
        .iter()
        .find(|account| username_key(&account.username) == key)
}

pub fn find_account_mut<'a>(file: &'a mut AccountFile, username: &str) -> Option<&'a mut StoredAccount> {
    let key = username_key(username);
    file.accounts
        .iter_mut()
        .find(|account| username_key(&account.username) == key)
}

pub fn find_account_by_id<'a>(file: &'a AccountFile, id: &str) -> Option<&'a StoredAccount> {
    file.accounts.iter().find(|account| account.id == id)
}

pub fn find_account_by_id_mut<'a>(file: &'a mut AccountFile, id: &str) -> Option<&'a mut StoredAccount> {
    file.accounts.iter_mut().find(|account| account.id == id)
}

pub fn public_seat(account: &StoredAccount, signed_in: bool) -> VttPublicSeat {
    let status = if account.kicked {
        VttSeatStatus::Kicked
    } else if account.password_reset_required || account.password_hash.is_none() {
        VttSeatStatus::Reset
    } else if signed_in {
        VttSeatStatus::SignedIn
    } else {
        VttSeatStatus::Created
    };
    VttPublicSeat {
        id: account.id.clone(),
        username: account.username.clone(),
        character_name: account.character_name.clone(),
        status,
        token_label: account
            .assigned_token_label
            .clone()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "Unassigned".into()),
        assigned_token_id: account.assigned_token_id.clone(),
        last_seen_at: account.last_seen_at.clone(),
    }
}

#[derive(Debug)]
pub struct AccountError {
    pub error: String,
    pub status: u16,
    pub reset_required: bool,
}

impl AccountError {
    fn new(status: u16, error: impl Into<String>) -> Self {
        Self {
            error: error.into(),
            status,
            reset_required: false,
        }
    }
}

pub fn register_account(
    file: &mut AccountFile,
    username: &str,
    password: &str,
    confirm: &str,
    character_name: &str,
) -> Result<StoredAccount, AccountError> {
    let username = parse_username(Some(username)).map_err(|e| AccountError::new(400, e))?;
    let password = parse_password(Some(password)).map_err(|e| AccountError::new(400, e))?;
    if confirm != password {
        return Err(AccountError::new(400, "Passwords do not match."));
    }
    let character_name =
        parse_character_name(Some(character_name)).map_err(|e| AccountError::new(400, e))?;
    if find_account(file, &username).is_some() {
        return Err(AccountError::new(409, "That username is taken."));
    }
    if file.accounts.len() >= VTT_MAX_SEATS {
        return Err(AccountError::new(409, "This table is full."));
    }
    let mut id_bytes = [0u8; 8];
    rand::rng().fill_bytes(&mut id_bytes);
    let account = StoredAccount {
        id: hex::encode(id_bytes),
        username,
        character_name,
        password_hash: Some(hash_password(&password)),
        password_reset_required: false,
        kicked: false,
        created_at: now_iso(),
        last_seen_at: Some(now_iso()),
        assigned_token_id: None,
        assigned_token_label: None,
        assigned_map_path: None,
    };
    file.accounts.push(account.clone());
    Ok(account)
}

pub fn login_account(
    file: &mut AccountFile,
    username: &str,
    password: &str,
) -> Result<StoredAccount, AccountError> {
    let username = parse_username(Some(username))
        .map_err(|_| AccountError::new(401, "Username or password is wrong."))?;
    let Some(account) = find_account_mut(file, &username) else {
        return Err(AccountError::new(401, "Username or password is wrong."));
    };
    if account.kicked {
        return Err(AccountError::new(403, "This seat was kicked."));
    }
    if account.password_reset_required || account.password_hash.is_none() {
        return Err(AccountError {
            error: "The DM reset this password. Choose a new password.".into(),
            status: 409,
            reset_required: true,
        });
    }
    if !verify_password(password, account.password_hash.as_deref()) {
        return Err(AccountError::new(401, "Username or password is wrong."));
    }
    account.last_seen_at = Some(now_iso());
    Ok(account.clone())
}

pub fn set_account_password(
    file: &mut AccountFile,
    username: &str,
    password: &str,
    confirm: &str,
) -> Result<StoredAccount, AccountError> {
    let username = parse_username(Some(username)).map_err(|e| AccountError::new(400, e))?;
    let password = parse_password(Some(password)).map_err(|e| AccountError::new(400, e))?;
    if confirm != password {
        return Err(AccountError::new(400, "Passwords do not match."));
    }
    let Some(account) = find_account_mut(file, &username) else {
        return Err(AccountError::new(404, "No seat uses that username."));
    };
    if account.kicked {
        return Err(AccountError::new(403, "This seat was kicked."));
    }
    if !account.password_reset_required && account.password_hash.is_some() {
        return Err(AccountError::new(
            409,
            "This seat already has a password. Sign in instead.",
        ));
    }
    account.password_hash = Some(hash_password(&password));
    account.password_reset_required = false;
    account.last_seen_at = Some(now_iso());
    Ok(account.clone())
}

pub fn set_character_name(account: &mut StoredAccount, name: &str) -> Result<(), String> {
    match parse_character_name(Some(name)) {
        FieldResult::Ok(value) => {
            account.character_name = value;
            Ok(())
        }
        FieldResult::Err(error) => Err(error),
    }
}

pub fn kick_account(account: &mut StoredAccount) {
    account.kicked = true;
}

pub fn reset_account_password(account: &mut StoredAccount) {
    account.password_hash = None;
    account.password_reset_required = true;
}

pub fn assign_account_token(
    account: &mut StoredAccount,
    token_id: Option<String>,
    label: Option<String>,
    map_path: Option<String>,
) {
    account.assigned_token_id = token_id;
    account.assigned_token_label = label;
    account.assigned_map_path = map_path;
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    const NODE_HASH: &str = "scrypt$16384$8$1$fc7e1f1e17478d731ad93e54dbb9519c$f528810ccc238ecbefa9cd1a1fa0ba6605781d252f709c41be57cdff56cfd386882cd83bebe81d1c7fd17e1eaea5b70b24c19dd69f3cff6c78716f874906761f";

    #[test]
    fn verifies_node_scrypt_hash() {
        assert!(verify_password("longenough", Some(NODE_HASH)));
        assert!(!verify_password("wrong-password", Some(NODE_HASH)));
    }

    #[test]
    fn hashes_and_reloads_without_plaintext() {
        let dir = tempdir().unwrap();
        let store = AccountStore::new(dir.path());
        let mut file = store.load();
        register_account(&mut file, "mira", "longenough", "longenough", "Sister Vale").unwrap();
        store.save(&file).unwrap();
        let raw = fs::read_to_string(&store.path).unwrap();
        assert!(raw.contains("scrypt$"));
        assert!(!raw.contains("longenough"));
        let mut reloaded = store.load();
        let signed = login_account(&mut reloaded, "MIRA", "longenough").unwrap();
        assert_eq!(signed.character_name, "Sister Vale");
    }
}
