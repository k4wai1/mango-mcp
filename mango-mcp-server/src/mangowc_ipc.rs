use anyhow::{Context, Result};
use serde_json::Value;
use std::time::Duration;
use tokio::process::Command;

/// Ejecuta mmsg con la sintaxis NUEVA primero (`get ...`, `dispatch ...`),
/// con fallback a la VIEJA (`-g -c`, `-d ...`) para installs antiguos.
async fn run(args: &[&str]) -> Result<String> {
    let out = Command::new("mmsg")
        .args(args)
        .env_clear()
        .envs(std::env::vars())
        .output()
        .await
        .context("no se pudo ejecutar mmsg (¿está en PATH?)")?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        anyhow::bail!("mmsg {} falló: {}", args.join(" "), err.trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

async fn try_many(candidates: Vec<Vec<String>>) -> Result<String> {
    let mut last = anyhow::anyhow!("sin candidatos");
    for c in candidates {
        let args: Vec<&str> = c.iter().map(|s| s.as_str()).collect();
        match tokio::time::timeout(Duration::from_secs(3), run(&args)).await {
            Ok(Ok(s)) => return Ok(s),
            Ok(Err(e)) => last = e,
            Err(_) => last = anyhow::anyhow!("timeout en mmsg {}", args.join(" ")),
        }
    }
    Err(last)
}

fn parse_clients(s: &str) -> Vec<Value> {
    // `get all-clients` devuelve array JSON en mangowc 0.17.3,
    // pero objeto {"clients":[...]} en 0.14.4. Soportamos ambos.
    if let Ok(v) = serde_json::from_str::<Value>(s) {
        if let Value::Array(arr) = v {
            return arr;
        }
        if let Value::Object(map) = &v {
            if let Some(Value::Array(arr)) = map.get("clients") {
                return arr.clone();
            }
        }
        // Objeto error u otro: sin ventanas (el caller ya filtró {"error":...}).
        if v.is_object() {
            return vec![];
        }
    }
    // fallback texto "appid | title": lo convertimos a objetos mínimos
    s.lines()
        .filter(|l| !l.trim().is_empty())
        .enumerate()
        .map(|(i, l)| serde_json::json!({"id": i as i64, "title": l.trim(), "appid": "", "monitor": ""}))
        .collect()
}

pub async fn list_windows_raw() -> Result<Vec<Value>> {
    let s = try_many(vec![
        vec!["get".into(), "all-clients".into()],
        vec!["-g".into()],
    ])
    .await?;
    // mmsg sale con exit 0 aunque devuelva {"error":"unknown command"}
    // (flags viejos en binario nuevo). Rechazamos ese caso aquí.
    if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&s) {
        if map.contains_key("error") && !map.contains_key("clients") {
            anyhow::bail!("mmsg devolvió error: {}", s);
        }
    }
    Ok(parse_clients(&s))
}

pub async fn get_focused_raw() -> Result<Option<Value>> {
    let s = try_many(vec![
        vec!["get".into(), "focusing-client".into()],
        vec!["-g".into(), "-c".into()],
    ])
    .await?;
    if s.contains("no focused client") {
        return Ok(None);
    }
    let v: Value = serde_json::from_str(&s).unwrap_or(Value::String(s));
    if v.get("id").is_none_or(|id| id.is_null()) && v.get("error").is_some() {
        return Ok(None);
    }
    Ok(Some(v))
}

pub async fn get_client_raw(id: i64) -> Result<Option<Value>> {    let s = try_many(vec![
        vec!["get".into(), "client".into(), id.to_string()],
        vec!["-g".into(), "-c".into()],
    ])
    .await?;
    if s.contains("not found") {
        return Ok(None);
    }
    Ok(Some(serde_json::from_str(&s).unwrap_or(Value::String(s))))
}

/// Posición actual del cursor en coordenadas lógicas del compositor.
pub async fn cursor_pos() -> Result<(f64, f64)> {
    let s = try_many(vec![vec!["get".into(), "cursorpos".into()]]).await?;
    let v: Value =
        serde_json::from_str(&s).context("mmsg get cursorpos no devolvió JSON")?;
    let x = v.get("x").and_then(|x| x.as_f64()).context("sin x")?;
    let y = v.get("y").and_then(|y| y.as_f64()).context("sin y")?;
    Ok((x, y))
}

/// Localiza una ventana por id y devuelve (pid, appid, title).
/// Error honesto si no existe (el agente no debe inventar ids).
pub async fn find_window(id: i64) -> Result<(i64, String, String)> {
    let all = list_windows_raw().await?;
    for w in all {
        if w.get("id").and_then(|x| x.as_i64()) == Some(id) {
            let pid = w.get("pid").and_then(|x| x.as_i64()).unwrap_or(0);
            let appid = w
                .get("appid")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_owned();
            let title = w
                .get("title")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_owned();
            return Ok((pid, appid, title));
        }
    }
    anyhow::bail!("window_not_found: no hay ventana con id={id}")
}

pub async fn focus_window_raw(id: i64) -> Result<()> {
    // canónico nuevo: `mmsg dispatch focusid,<id>` (focus_by_id)
    try_many(vec![
        vec!["dispatch".into(), format!("focusid,{id}")],
        vec!["-d".into(), format!("focusid,{id}")],
    ])
    .await
    .map(|_| ())
}

/// Hilo de watch: `mmsg watch focusing-client` emite un JSON por línea.
pub async fn spawn_focus_watcher(state: crate::state::SharedState) {
    use tokio::io::{AsyncBufReadExt, BufReader};
    let mut child = match tokio::process::Command::new("mmsg")
        .args(["watch", "focusing-client"])
        .stdout(std::process::Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("no se pudo lanzar watch focusing-client: {e}");
            return;
        }
    };
    let stdout = match child.stdout.take() {
        Some(o) => o,
        None => return,
    };
    let mut lines = BufReader::new(stdout).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let line = line.trim().to_owned();
        if line.is_empty() {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<Value>(&line) {
            if let Some(id) = v.get("id").and_then(|x| x.as_i64()) {
                let title = v.get("title").and_then(|x| x.as_str()).unwrap_or("");
                let appid = v.get("appid").and_then(|x| x.as_str()).unwrap_or("");
                let mon = v.get("monitor").and_then(|x| x.as_str()).unwrap_or("");
                let pid = v.get("pid").and_then(|x| x.as_i64()).unwrap_or(0);
                crate::state::upsert_window(&state, id, title, appid, mon, pid).await;
                crate::state::mark_focused(&state, id).await;
            }
        }
    }
}
