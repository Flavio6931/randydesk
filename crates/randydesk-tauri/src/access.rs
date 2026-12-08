//! Cliente HTTP de control de acceso y roles (`senior` / `junior`) contra Cloudflare `AccessControlDO`.

use crate::presence::ws_to_http_base;
use serde::{Deserialize, Serialize};
use std::time::Duration;

const ACCESS_KEY_HEADER: &str = "X-RandyDesk-Access-Key";

fn default_true() -> bool {
    true
}

/// Identidad y permisos resueltos por `GET /api/me` del servidor Relay.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AccessIdentity {
    #[serde(default)]
    pub authenticated: bool,
    #[serde(default)]
    pub revoked: bool,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default = "default_true")]
    pub can_control: bool,
    #[serde(default)]
    pub is_senior: bool,
    #[serde(default = "default_true")]
    pub require_client_auth: bool,
    #[serde(default)]
    pub require_host_auth: bool,
}

/// Respuesta IPC de identidad enriquecida con `has_saved_key`.
#[derive(Debug, Clone, Serialize)]
pub struct AccessIdentityDto {
    pub authenticated: bool,
    pub revoked: bool,
    pub role: Option<String>,
    pub label: Option<String>,
    pub can_control: bool,
    pub is_senior: bool,
    pub require_client_auth: bool,
    pub require_host_auth: bool,
    pub has_saved_key: bool,
}

impl AccessIdentityDto {
    /// Convierte `AccessIdentity` del servidor al DTO expuesto por Tauri.
    pub fn from_identity(id: AccessIdentity, has_saved_key: bool) -> Self {
        Self {
            authenticated: id.authenticated,
            revoked: id.revoked,
            role: id.role,
            label: id.label,
            can_control: id.can_control,
            is_senior: id.is_senior,
            require_client_auth: id.require_client_auth,
            require_host_auth: id.require_host_auth,
            has_saved_key,
        }
    }

    /// Estado cuando el servidor Relay está desactivado (solo LAN).
    pub fn local_only(has_saved_key: bool) -> Self {
        Self {
            authenticated: false,
            revoked: false,
            role: None,
            label: None,
            can_control: true,
            is_senior: false,
            require_client_auth: false,
            require_host_auth: false,
            has_saved_key,
        }
    }
}

/// Política global del servidor administrada por usuarios con rol `senior`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccessPolicy {
    #[serde(default = "default_true")]
    pub require_client_auth: bool,
    #[serde(default)]
    pub require_host_auth: bool,
}

impl Default for AccessPolicy {
    fn default() -> Self {
        Self {
            require_client_auth: true,
            require_host_auth: false,
        }
    }
}

/// Usuario registrado en `AccessControlDO` (sin exponer clave ni hash).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManagedUser {
    pub id: String,
    pub label: String,
    pub role: String,
    pub active: bool,
    #[serde(default)]
    pub protected: bool,
    #[serde(default)]
    pub last_used_at: Option<u64>,
}

/// Respuesta de `POST /api/login` con el token de sesión revocable y la identidad resuelta.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginResp {
    pub token: String,
    pub identity: AccessIdentity,
}

/// Métricas diarias (UTC) de consumo del servidor Relay Cloudflare (`GET /api/admin/usage`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ServerUsageDto {
    pub day_utc: String,
    pub resets_in_secs: u64,
    pub worker_requests_used: u64,
    pub worker_requests_limit: u64,
    pub worker_requests_remaining: u64,
    pub do_requests_used: u64,
    pub do_requests_limit: u64,
    pub do_requests_remaining: u64,
    pub sessions_today: u64,
    pub relay_bytes_today: u64,
    pub active_users: u64,
    #[serde(default)]
    pub bandwidth_unlimited: bool,
}

/// Respuesta de `GET /api/admin/users`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminUsersResp {
    #[serde(default)]
    pub users: Vec<ManagedUser>,
    #[serde(default)]
    pub policy: AccessPolicy,
}

/// Respuesta de `POST /api/admin/users`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateUserResp {
    pub user: ManagedUser,
    pub access_key: String,
}

/// Respuesta de `PATCH /api/admin/users/:id`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatchUserResp {
    pub user: ManagedUser,
}

#[derive(Deserialize)]
struct PolicyResp {
    policy: AccessPolicy,
}

#[derive(Deserialize)]
struct ApiErrorResp {
    error: String,
}

fn resolve_http_base(relay_url: Option<&str>) -> Result<String, String> {
    relay_url
        .and_then(ws_to_http_base)
        .ok_or_else(|| "Configura una URL de servidor Relay válida primero.".to_string())
}

fn build_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|e| format!("Error HTTP: {e}"))
}

fn extract_error_msg(body: &str, status: u16) -> String {
    if let Ok(parsed) = serde_json::from_str::<ApiErrorResp>(body) {
        return parsed.error;
    }
    format!("El servidor respondió HTTP {status}")
}

/// Consulta `GET /api/me` contra el Relay con la clave opcional del usuario.
pub async fn fetch_me(
    relay_url: Option<&str>,
    access_key: Option<&str>,
) -> Result<AccessIdentity, String> {
    let http_base = resolve_http_base(relay_url)?;
    let client = build_client()?;
    let mut req = client.get(format!("{http_base}/api/me"));
    if let Some(k) = access_key.map(str::trim).filter(|s| !s.is_empty()) {
        req = req.header(ACCESS_KEY_HEADER, k);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("No se pudo contactar el servidor Relay: {e}"))?;
    let status = resp.status();
    let text = resp
        .text()
        .await
        .map_err(|e| format!("Error leyendo respuesta: {e}"))?;
    if !status.is_success() {
        return Err(extract_error_msg(&text, status.as_u16()));
    }
    serde_json::from_str::<AccessIdentity>(&text)
        .map_err(|e| format!("Respuesta inválida de /api/me: {e}"))
}

/// Lista todos los usuarios autorizados y política global (`GET /api/admin/users`, solo Senior).
pub async fn fetch_admin_users(
    relay_url: Option<&str>,
    access_key: &str,
) -> Result<AdminUsersResp, String> {
    let http_base = resolve_http_base(relay_url)?;
    let client = build_client()?;
    let resp = client
        .get(format!("{http_base}/api/admin/users"))
        .header(ACCESS_KEY_HEADER, access_key.trim())
        .send()
        .await
        .map_err(|e| format!("Error listando usuarios: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(extract_error_msg(&text, status.as_u16()));
    }
    serde_json::from_str::<AdminUsersResp>(&text)
        .map_err(|e| format!("Respuesta inválida de usuarios: {e}"))
}

/// Crea un nuevo usuario y devuelve su clave generada o personalizada (`POST /api/admin/users`).
pub async fn api_create_user(
    relay_url: Option<&str>,
    access_key: &str,
    label: &str,
    role: &str,
    custom_key: Option<&str>,
) -> Result<CreateUserResp, String> {
    let http_base = resolve_http_base(relay_url)?;
    let mut payload = serde_json::Map::new();
    payload.insert("label".into(), serde_json::Value::String(label.to_string()));
    payload.insert("role".into(), serde_json::Value::String(role.to_string()));
    if let Some(ck) = custom_key.map(str::trim).filter(|s| !s.is_empty()) {
        payload.insert(
            "custom_key".into(),
            serde_json::Value::String(ck.to_string()),
        );
    }
    let body = serde_json::Value::Object(payload).to_string();
    let client = build_client()?;
    let resp = client
        .post(format!("{http_base}/api/admin/users"))
        .header(ACCESS_KEY_HEADER, access_key.trim())
        .header("Content-Type", "application/json")
        .body(body)
        .send()
        .await
        .map_err(|e| format!("Error creando clave: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(extract_error_msg(&text, status.as_u16()));
    }
    serde_json::from_str::<CreateUserResp>(&text)
        .map_err(|e| format!("Respuesta inválida al crear usuario: {e}"))
}

/// Actualiza estado (`active`) o rol (`senior`/`junior`) de un usuario (`PATCH /api/admin/users/:id`).
pub async fn api_patch_user(
    relay_url: Option<&str>,
    access_key: &str,
    user_id: &str,
    active: Option<bool>,
    role: Option<&str>,
) -> Result<PatchUserResp, String> {
    let http_base = resolve_http_base(relay_url)?;
    let mut payload = serde_json::Map::new();
    if let Some(a) = active {
        payload.insert("active".into(), serde_json::Value::Bool(a));
    }
    if let Some(r) = role {
        payload.insert("role".into(), serde_json::Value::String(r.to_string()));
    }
    let body = serde_json::Value::Object(payload).to_string();
    let client = build_client()?;
    let resp = client
        .patch(format!("{http_base}/api/admin/users/{user_id}"))
        .header(ACCESS_KEY_HEADER, access_key.trim())
        .header("Content-Type", "application/json")
        .body(body)
        .send()
        .await
        .map_err(|e| format!("Error actualizando usuario: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(extract_error_msg(&text, status.as_u16()));
    }
    serde_json::from_str::<PatchUserResp>(&text)
        .map_err(|e| format!("Respuesta inválida al actualizar usuario: {e}"))
}

/// Elimina permanentemente una clave de acceso (`DELETE /api/admin/users/:id`).
pub async fn api_delete_user(
    relay_url: Option<&str>,
    access_key: &str,
    user_id: &str,
) -> Result<(), String> {
    let http_base = resolve_http_base(relay_url)?;
    let client = build_client()?;
    let resp = client
        .delete(format!("{http_base}/api/admin/users/{user_id}"))
        .header(ACCESS_KEY_HEADER, access_key.trim())
        .send()
        .await
        .map_err(|e| format!("Error eliminando usuario: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(extract_error_msg(&text, status.as_u16()));
    }
    Ok(())
}

/// Actualiza la política global de autenticación (`POST /api/admin/policy`).
pub async fn api_update_policy(
    relay_url: Option<&str>,
    access_key: &str,
    policy: &AccessPolicy,
) -> Result<AccessPolicy, String> {
    let http_base = resolve_http_base(relay_url)?;
    let body = serde_json::to_string(policy).map_err(|e| format!("Error serializando: {e}"))?;
    let client = build_client()?;
    let resp = client
        .post(format!("{http_base}/api/admin/policy"))
        .header(ACCESS_KEY_HEADER, access_key.trim())
        .header("Content-Type", "application/json")
        .body(body)
        .send()
        .await
        .map_err(|e| format!("Error actualizando política: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(extract_error_msg(&text, status.as_u16()));
    }
    serde_json::from_str::<PolicyResp>(&text)
        .map(|p| p.policy)
        .map_err(|e| format!("Respuesta inválida al actualizar política: {e}"))
}

/// Autentica con usuario y contraseña contra `POST /api/login` y devuelve un token de sesión revocable.
pub async fn api_login(
    relay_url: Option<&str>,
    username: &str,
    password: &str,
) -> Result<LoginResp, String> {
    #[derive(Serialize)]
    struct LoginReq<'a> {
        username: &'a str,
        password: &'a str,
    }

    let http_base = resolve_http_base(relay_url)?;
    let body = serde_json::to_string(&LoginReq {
        username: username.trim(),
        password,
    })
    .map_err(|e| format!("Error serializando credenciales: {e}"))?;
    let client = build_client()?;
    let resp = client
        .post(format!("{http_base}/api/login"))
        .header("Content-Type", "application/json")
        .body(body)
        .send()
        .await
        .map_err(|e| format!("No se pudo contactar el servidor Relay: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(extract_error_msg(&text, status.as_u16()));
    }
    serde_json::from_str::<LoginResp>(&text)
        .map_err(|e| format!("Respuesta inválida de /api/login: {e}"))
}

/// Revoca en el servidor el token de sesión activo (`POST /api/logout`).
pub async fn api_logout(relay_url: Option<&str>, access_key: &str) -> Result<(), String> {
    let http_base = resolve_http_base(relay_url)?;
    let key = access_key.trim();
    if key.is_empty() {
        return Ok(());
    }
    let client = build_client()?;
    let resp = client
        .post(format!("{http_base}/api/logout"))
        .header(ACCESS_KEY_HEADER, key)
        .send()
        .await
        .map_err(|e| format!("Error cerrando sesión en el servidor: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(extract_error_msg(&text, status.as_u16()));
    }
    Ok(())
}

/// Consulta métricas diarias (UTC) de consumo del servidor Relay (`GET /api/admin/usage`, solo Senior).
pub async fn fetch_admin_usage(
    relay_url: Option<&str>,
    access_key: &str,
) -> Result<ServerUsageDto, String> {
    let http_base = resolve_http_base(relay_url)?;
    let client = build_client()?;
    let resp = client
        .get(format!("{http_base}/api/admin/usage"))
        .header(ACCESS_KEY_HEADER, access_key.trim())
        .send()
        .await
        .map_err(|e| format!("Error consultando consumo del servidor: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(extract_error_msg(&text, status.as_u16()));
    }
    serde_json::from_str::<ServerUsageDto>(&text)
        .map_err(|e| format!("Respuesta inválida de /api/admin/usage: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deserialize_managed_user_with_protected_flag() {
        let json = r#"{
            "id": "master_senior",
            "label": "principal",
            "role": "senior",
            "active": true,
            "protected": true,
            "last_used_at": 1730000000000
        }"#;
        let user: ManagedUser =
            serde_json::from_str(json).expect("debe deserializar ManagedUser con protected=true");
        assert_eq!(user.id, "master_senior");
        assert_eq!(user.label, "principal");
        assert_eq!(user.role, "senior");
        assert!(user.active);
        assert!(user.protected);
        assert_eq!(user.last_used_at, Some(1_730_000_000_000));
    }

    #[test]
    fn deserialize_managed_user_legacy_without_protected() {
        let json = r#"{
            "id": "usr_123",
            "label": "Soporte Junior",
            "role": "junior",
            "active": true
        }"#;
        let user: ManagedUser = serde_json::from_str(json)
            .expect("debe deserializar ManagedUser legado omitiendo protected");
        assert_eq!(user.id, "usr_123");
        assert!(!user.protected);
        assert_eq!(user.last_used_at, None);
    }

    #[test]
    fn deserialize_login_resp() {
        let json = r#"{
            "token": "rd_sess_0123456789abcdef",
            "identity": {
                "authenticated": true,
                "revoked": false,
                "role": "senior",
                "label": "principal",
                "can_control": true,
                "is_senior": true,
                "require_client_auth": true,
                "require_host_auth": false
            }
        }"#;
        let resp: LoginResp =
            serde_json::from_str(json).expect("debe deserializar LoginResp completo");
        assert_eq!(resp.token, "rd_sess_0123456789abcdef");
        assert!(resp.identity.authenticated);
        assert!(!resp.identity.revoked);
        assert_eq!(resp.identity.role.as_deref(), Some("senior"));
        assert_eq!(resp.identity.label.as_deref(), Some("principal"));
        assert!(resp.identity.can_control);
        assert!(resp.identity.is_senior);
        assert!(resp.identity.require_client_auth);
        assert!(!resp.identity.require_host_auth);
    }

    #[test]
    fn deserialize_server_usage_dto() {
        let full_json = r#"{
            "day_utc": "2026-12-08",
            "resets_in_secs": 43200,
            "worker_requests_used": 1250,
            "worker_requests_limit": 100000,
            "worker_requests_remaining": 98750,
            "do_requests_used": 340,
            "do_requests_limit": 100000,
            "do_requests_remaining": 99660,
            "sessions_today": 14,
            "relay_bytes_today": 52428800,
            "active_users": 5,
            "bandwidth_unlimited": true
        }"#;
        let usage: ServerUsageDto =
            serde_json::from_str(full_json).expect("debe deserializar ServerUsageDto completo");
        assert_eq!(usage.day_utc, "2026-12-08");
        assert_eq!(usage.resets_in_secs, 43_200);
        assert_eq!(usage.worker_requests_used, 1_250);
        assert_eq!(usage.worker_requests_limit, 100_000);
        assert_eq!(usage.worker_requests_remaining, 98_750);
        assert_eq!(usage.do_requests_used, 340);
        assert_eq!(usage.do_requests_limit, 100_000);
        assert_eq!(usage.do_requests_remaining, 99_660);
        assert_eq!(usage.sessions_today, 14);
        assert_eq!(usage.relay_bytes_today, 52_428_800);
        assert_eq!(usage.active_users, 5);
        assert!(usage.bandwidth_unlimited);

        let without_bandwidth_flag = r#"{
            "day_utc": "2026-12-08",
            "resets_in_secs": 60,
            "worker_requests_used": 1,
            "worker_requests_limit": 100000,
            "worker_requests_remaining": 99999,
            "do_requests_used": 0,
            "do_requests_limit": 100000,
            "do_requests_remaining": 100000,
            "sessions_today": 0,
            "relay_bytes_today": 0,
            "active_users": 1
        }"#;
        let fallback: ServerUsageDto = serde_json::from_str(without_bandwidth_flag)
            .expect("bandwidth_unlimited debe tomar false por defecto");
        assert!(!fallback.bandwidth_unlimited);
    }
}
