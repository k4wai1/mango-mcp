//! Entrada de teclado/ratón en Wayland.
//!
//! Orden de preferencia: `wtype` (teclado, sin root) primero,
//! `ydotool` (requiere `ydotoold` como root) como fallback de teclado
//! y única vía de ratón. Los errores son explícitos: si falta el
//! demonio, se dice, no se simula.

use anyhow::{Context, Result};
use std::time::Duration;
use tokio::process::Command;

async fn run(prog: &str, args: &[&str]) -> Result<String> {
    let out = tokio::time::timeout(
        Duration::from_secs(10),
        Command::new(prog)
            .args(args)
            .env_clear()
            .envs(std::env::vars())
            .output(),
    )
    .await
    .map_err(|_| anyhow::anyhow!("timeout ejecutando {prog}"))?
    .with_context(|| format!("no se pudo ejecutar {prog} (¿instalado? ¿en PATH?)"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        anyhow::bail!("{prog} falló: {}", err.trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// Escribe texto (`wtype <texto>`) o pulsa una tecla (`key:<nombre>` →
/// `wtype -k <nombre>`). Fallback: `ydotool type`.
/// Devuelve el backend usado ("wtype" | "ydotool").
pub async fn send_keys(keys: &str) -> Result<String> {
    if let Some(name) = keys.strip_prefix("key:") {
        // tecla especial por nombre de keysym (Return, BackSpace, Tab, ...)
        if run("wtype", &["-k", name]).await.is_ok() {
            return Ok("wtype".to_owned());
        }
        // ydotool key necesita códigos; no los inventamos: error honesto
        anyhow::bail!(
            "wtype -k {name} falló y ydotool key requiere códigos numéricos: usa texto plano o instala revisa wtype"
        );
    }
    if run("wtype", &["--", keys]).await.is_ok() {
        return Ok("wtype".to_owned());
    }
    run("ydotool", &["type", "--", keys])
        .await
        .map(|_| "ydotool".to_owned())
        .map_err(|e| {
            anyhow::anyhow!(
                "send_keys falló en wtype y en ydotool ({e}). ¿Está ydotoold corriendo como root?"
            )
        })
}

/// Mueve el ratón a coordenadas absolutas y pulsa un botón.
/// Último recurso: preferir siempre `invoke_accessible_action`.
pub async fn click_at(x: i32, y: i32, button: &str) -> Result<String> {
    let code = match button.to_lowercase().as_str() {
        "left" | "1" => "0xC0",
        "middle" | "2" => "0xC1",
        "right" | "3" => "0xC2",
        other => anyhow::bail!("botón desconocido {other:?} (usa left|middle|right)"),
    };
    run("ydotool", &["mousemove", "-x", &x.to_string(), "-y", &y.to_string()])
        .await
        .map_err(|e| {
            anyhow::anyhow!(
                "ydotool mousemove falló ({e}). ¿Está ydotoold corriendo como root? Socket: $YDOTOOL_SOCKET o /run/user/$UID/.ydotool_socket"
            )
        })?;
    run("ydotool", &["click", code]).await?;
    Ok(format!("ydotool mousemove {x},{y} + click {button}"))
}
