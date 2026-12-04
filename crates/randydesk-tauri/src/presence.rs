//! Consulta asíncrona de presencia Online/Offline contra `GET /api/status?ids=...` del servidor Relay.

use randydesk_proto::parse_numeric_id;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

#[derive(Deserialize)]
struct StatusResponse {
    #[serde(default)]
    online: Vec<String>,
}

/// Convierte una URL WebSocket del Relay (`ws://` o `wss://`) a base HTTP (`http://` o `https://`).
pub fn ws_to_http_base(ws_url: &str) -> Option<String> {
    let trimmed = ws_url.trim().trim_end_matches('/');
    if let Some(rest) = trimmed.strip_prefix("wss://") {
        Some(format!("https://{rest}"))
    } else {
        trimmed
            .strip_prefix("ws://")
            .map(|rest| format!("http://{rest}"))
    }
}

/// Consulta `GET /api/status?ids=...` y devuelve un mapa `{ id_numerico: bool }` de presencia actual.
pub async fn fetch_presence(
    relay_url: Option<&str>,
    access_key: Option<&str>,
    addresses: &[String],
) -> HashMap<String, bool> {
    let mut out = HashMap::new();
    let Some(http_base) = relay_url.and_then(ws_to_http_base) else {
        return out;
    };
    let ids: Vec<String> = addresses
        .iter()
        .filter_map(|a| parse_numeric_id(a))
        .collect();
    if ids.is_empty() {
        return out;
    }

    let url = format!("{http_base}/api/status?ids={}", ids.join(","));
    let Ok(client) = reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        .build()
    else {
        return out;
    };
    let mut req = client.get(&url);
    if let Some(k) = access_key.map(str::trim).filter(|s| !s.is_empty()) {
        req = req.header("X-RandyDesk-Access-Key", k);
    }
    let Ok(resp) = req.send().await else {
        return out;
    };
    if !resp.status().is_success() {
        return out;
    }
    let Ok(body) = resp.text().await else {
        return out;
    };
    let Ok(parsed) = serde_json::from_str::<StatusResponse>(&body) else {
        return out;
    };
    let online_set: HashSet<String> = parsed.online.into_iter().collect();
    for id in ids {
        let is_on = online_set.contains(&id);
        out.insert(id, is_on);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_ws_and_wss_relay_urls_to_http() {
        assert_eq!(
            ws_to_http_base("wss://randydesk-relay.copiaste2024.workers.dev/").as_deref(),
            Some("https://randydesk-relay.copiaste2024.workers.dev")
        );
        assert_eq!(
            ws_to_http_base("ws://127.0.0.1:21119").as_deref(),
            Some("http://127.0.0.1:21119")
        );
        assert_eq!(ws_to_http_base("http://invalid"), None);
    }
}
