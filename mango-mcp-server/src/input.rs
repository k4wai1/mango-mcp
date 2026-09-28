//! Entrada de teclado/ratón en Wayland.
//!
//! Orden de preferencia: `wtype` (teclado, sin root) primero,
//! `ydotool` (requiere `ydotoold` como root) como fallback de teclado
//! y única vía de ratón. Los errores son explícitos: si falta el
//! demonio, se dice, no se simula.

use anyhow::{Context, Result};
use serde_json::Value;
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
///
/// Trampa real (verificada 2026-09-27): ydotool habla en píxeles de
/// dispositivo y el compositor informa coordenadas lógicas (en este equipo
/// el factor es 2x). Por eso se calibra: mover → leer `cursorpos` → si el
/// error supera la tolerancia se reajusta la escala UNA vez y se reintenta;
/// si sigue desviado NO se hace click a ciegas (error honesto).
/// Escala inicial vía `MCP_YDOTOOL_SCALE` (por defecto 1.0 = sin escalar).
pub async fn click_at(x: i32, y: i32, button: &str) -> Result<(String, Value)> {
    use std::sync::{Mutex, OnceLock};
    static SCALE: OnceLock<Mutex<f64>> = OnceLock::new();
    let scale_lock = SCALE.get_or_init(|| {
        Mutex::new(
            std::env::var("MCP_YDOTOOL_SCALE")
                .ok()
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|s| *s > 0.0)
                .unwrap_or(1.0),
        )
    });
    // Códigos ydotool 1.0.4 (ver `ydotool click --help`): botón en bit bajo
    // (0x00 LEFT, 0x01 RIGHT, 0x02 MIDDLE) + 0x40 down + 0x80 up.
    // 0xC0 = click izquierdo completo. OJO: middle/right NO son 0xC1/0xC2
    // en ese orden: 0xC1 = RIGHT, 0xC2 = MIDDLE.
    let code = match button.to_lowercase().as_str() {
        "left" | "1" => "0xC0",
        "middle" | "2" => "0xC2",
        "right" | "3" => "0xC1",
        other => anyhow::bail!("botón desconocido {other:?} (usa left|middle|right)"),
    };
    let move_to = |dx: i32, dy: i32| async move {
        run(
            "ydotool",
            &[
                "mousemove",
                "-a", // ABSOLUTO: sin esto el movimiento es relativo
                "-x",
                &dx.to_string(),
                "-y",
                &dy.to_string(),
            ],
        )
        .await
    };
    const TOL: f64 = 20.0; // píxeles lógicos de tolerancia
    let mut scale = *scale_lock.lock().unwrap();
    let mut landed = (0.0, 0.0);
    for attempt in 0..2 {
        let dx = (x as f64 / scale).round() as i32;
        let dy = (y as f64 / scale).round() as i32;
        move_to(dx, dy).await.map_err(|e| {
            anyhow::anyhow!(
                "ydotool mousemove falló ({e}). ¿Está ydotoold corriendo como root? Socket: $YDOTOOL_SOCKET o /run/user/$UID/.ydotool_socket"
            )
        })?;
        tokio::time::sleep(Duration::from_millis(300)).await;
        landed = crate::mangowc_ipc::cursor_pos().await.unwrap_or((f64::NAN, f64::NAN));
        let err = ((landed.0 - x as f64).powi(2) + (landed.1 - y as f64).powi(2)).sqrt();
        if err.is_nan() || err <= TOL {
            break;
        }
        // Autocalibrar con la razón medida y reintentar una vez.
        if attempt == 0 && landed.0 > 1.0 && x != 0 {
            scale = scale * landed.0 / x as f64;
            *scale_lock.lock().unwrap() = scale;
        } else {
            anyhow::bail!(
                "calibration_failed: pedido ({x},{y}) pero el cursor cayó en ({:.0},{:.0}) con escala {scale:.2} (tolerancia {TOL}px). Sin click a ciegas.",
                landed.0,
                landed.1
            );
        }
    }
    run("ydotool", &["click", code]).await?;
    let calib = serde_json::json!({
        "requested": {"x": x, "y": y},
        "landed": {"x": landed.0.round() as i64, "y": landed.1.round() as i64},
        "scale_used": scale,
    });
    Ok((
        format!("ydotool mousemove -a {x},{y} (escala {scale:.2}) + click {button}"),
        calib,
    ))
}
