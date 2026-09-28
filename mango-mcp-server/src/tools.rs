use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::*,
    service::RequestContext,
    tool, tool_handler, tool_router,
};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

use crate::state::{self, SharedState};

#[derive(Clone)]
pub struct MangoMcp {
    state: SharedState,
    #[allow(dead_code)]
    tool_router: ToolRouter<Self>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FocusArgs {
    /// id numérico de la ventana (campo `id` de list_windows)
    pub window_id: i64,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WindowIdArgs {
    /// id numérico de la ventana (campo `id` de list_windows)
    pub window_id: i64,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ContentArgs {
    pub window_id: i64,
    /// profundidad máxima del recorrido (por defecto 10)
    pub max_depth: Option<u32>,
    /// si true, poda nodos sin texto ni acciones
    pub include_text_only: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct InvokeArgs {
    pub window_id: i64,
    /// path de nombres/roles desde el frame, ej ["Two"] o ["push button","1"]
    pub element_path: Vec<String>,
    /// nombre de la acción AT-SPI, ej "Press" o "click"
    pub action: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct KeysArgs {
    pub window_id: i64,
    /// texto a escribir, o "key:<Nombre>" para tecla especial (Return, Tab, ...)
    pub keys: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ClickArgs {
    pub window_id: i64,
    pub x: i32,
    pub y: i32,
    /// left|middle|right (por defecto left). ÚLTIMO RECURSO.
    pub button: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PlanArgs {
    /// objetivo en lenguaje natural, ej "Sumar 2+3 en la calculadora"
    pub goal: String,
    /// estado actual (típicamente get_accessible_tree_summary)
    pub state: Value,
    /// acciones disponibles {nombre: descripción}
    pub available_actions: Value,
    /// tope de pasos que el agente ejecutará (lo hace cumplir el agente)
    pub max_steps: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct VerifyArgs {
    pub goal: String,
    pub state: Value,
    /// resultado esperado, ej "5"
    pub expected: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ChooseArgs {
    pub goal: String,
    /// resumen de get_accessible_tree_summary
    pub summary: Value,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ProgressArgs {
    pub window_id: i64,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct MoveToTagArgs {
    pub window_id: i64,
    /// índice de tag 1-based (1..=9)
    pub tag: u32,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SwitchTagArgs {
    /// índice de tag 1-based (1..=9)
    pub tag: u32,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FullscreenArgs {
    pub window_id: i64,
    pub fullscreen: bool,
}

/// Tags activos (vacío si mmsg falla; el llamante decide).
async fn active_tags() -> Vec<i64> {
    crate::mangowc_ipc::active_tags_raw().await.unwrap_or_default()
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct AskJevArgs {
    /// contexto de la tarea (string u objeto). Se inyecta `desktop` automáticamente.
    pub state: Value,
    /// preguntas tipadas: { nombre: {type:"choice|noul|score", instructions, criteria} }
    pub questions: Value,
}

fn val(v: &Value, key: &str) -> String {
    v.get(key).map(|x| x.as_str().unwrap_or("")).unwrap_or("").to_owned()
}
fn val_i(v: &Value, key: &str) -> i64 {
    v.get(key).and_then(|x| x.as_i64()).unwrap_or(0)
}

/// Resuelve window_id → (pid, appid, title) o error estructurado honesto.
async fn resolve_window(window_id: i64) -> Result<(i64, String, String), Value> {
    crate::mangowc_ipc::find_window(window_id)
        .await
        .map_err(|e| {
            serde_json::json!({"accessible": false, "window_id": window_id,
                "reason": "window_not_found", "detail": e.to_string(), "can_continue": false})
        })
}

/// Envuelve el resultado AT-SPI con window_id/app_id uniformes.
fn atspi_ok(window_id: i64, app_id: &str, mut body: Value) -> Value {
    body["window_id"] = serde_json::json!(window_id);
    body["app_id"] = serde_json::json!(app_id);
    if body.get("source").is_none() {
        body["source"] = serde_json::json!("atspi");
    }
    body
}

fn atspi_err(
    window_id: i64,
    app_id: &str,
    reason: &str,
    detail: String,
) -> Value {
    serde_json::json!({
        "window_id": window_id, "app_id": app_id, "source": "atspi",
        "accessible": false, "reason": reason, "detail": detail, "can_continue": false,
    })
}

/// Roles que cuentan como interactivos para el resumen compacto.
fn is_interactive_role(role: &str) -> bool {
    matches!(
        role,
        "push button"
            | "button"
            | "toggle button"
            | "check box"
            | "radio button"
            | "entry"
            | "password text"
            | "text"
            | "combo box"
            | "list item"
            | "menu item"
            | "link"
            | "slider"
            | "spin button"
            | "switch"
    )
}

fn summarize_tree(tree: &Value) -> (Vec<Value>, Vec<String>) {
    let mut interactive = vec![];
    let mut texts = vec![];
    fn rec(node: &Value, interactive: &mut Vec<Value>, texts: &mut Vec<String>) {
        let role = node.get("role").and_then(|r| r.as_str()).unwrap_or("");
        let name = node.get("name").and_then(|n| n.as_str()).unwrap_or("");
        let has_actions = node
            .get("actions")
            .and_then(|a| a.as_array())
            .map(|a| !a.is_empty())
            .unwrap_or(false);
        if has_actions || is_interactive_role(role) {
            let mut e = serde_json::json!({"role": role, "name": name});
            if let Some(t) = node.get("text").and_then(|t| t.as_str()) {
                e["text"] = serde_json::json!(t);
            }
            interactive.push(e);
        }
        if let Some(t) = node.get("text").and_then(|t| t.as_str())
            && !t.trim().is_empty()
        {
            texts.push(t.to_owned());
        }
        if let Some(kids) = node.get("children").and_then(|c| c.as_array()) {
            for k in kids {
                rec(k, interactive, texts);
            }
        }
    }
    rec(tree, &mut interactive, &mut texts);
    (interactive, texts)
}

/// Id de la ventana enfocada, si se puede leer (barato, vía mmsg).
async fn focused_id_opt() -> Option<i64> {
    crate::mangowc_ipc::get_focused_raw()
        .await
        .ok()
        .flatten()
        .and_then(|v| v.get("id").and_then(|x| x.as_i64()))
}

/// Ids de ventanas visibles (barato, vía mmsg).
async fn window_ids() -> Vec<i64> {
    crate::mangowc_ipc::list_windows_raw()
        .await
        .unwrap_or_default()
        .iter()
        .filter_map(|w| w.get("id").and_then(|x| x.as_i64()))
        .collect()
}

/// Foto compacta del árbol para comparar antes/después de un click.
/// `None` si la app no es accesible o se supera el timeout (25s, depth 8).
async fn summary_snapshot(pid: i64, appid: &str, title: &str) -> Option<Value> {
    let fut = crate::atspi_reader::window_tree(pid, appid, title, 8);
    let body = tokio::time::timeout(std::time::Duration::from_secs(25), fut)
        .await
        .ok()?
        .ok()?;
    let (interactive, texts) = summarize_tree(&body["tree"]);
    let mut names: Vec<String> = interactive
        .iter()
        .filter_map(|e| {
            e.get("name")
                .and_then(|n| n.as_str())
                .map(|s| s.to_owned())
        })
        .collect();
    names.sort();
    names.dedup();
    Some(serde_json::json!({
        "interactive_count": interactive.len(),
        "names": names,
        "texts": texts.join("\n"),
    }))
}

/// Compara antes/después de un click y devuelve la evidencia de efecto.
/// `verified` lo decide el llamante: foco cambió, ventanas añadidas/quitas,
/// o el summary cambió.
fn diff_click_effect(
    focus_before: Option<i64>,
    focus_after: Option<i64>,
    wins_before: &[i64],
    wins_after: &[i64],
    sum_before: Option<&Value>,
    sum_after: Option<&Value>,
) -> Value {
    use std::collections::HashSet;
    let focus_changed = matches!((focus_before, focus_after), (Some(b), Some(a)) if b != a);
    let set_b: HashSet<i64> = wins_before.iter().copied().collect();
    let set_a: HashSet<i64> = wins_after.iter().copied().collect();
    let mut added: Vec<i64> = set_a.difference(&set_b).copied().collect();
    let mut removed: Vec<i64> = set_b.difference(&set_a).copied().collect();
    added.sort();
    removed.sort();
    let (summary_checked, summary_changed, summary_detail) = match (sum_before, sum_after) {
        (Some(b), Some(a)) => {
            let cb = b["interactive_count"].as_u64().unwrap_or(0);
            let ca = a["interactive_count"].as_u64().unwrap_or(0);
            let names_of = |v: &Value| -> HashSet<String> {
                v["names"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|x| x.as_str().map(|s| s.to_owned()))
                            .collect()
                    })
                    .unwrap_or_default()
            };
            let nb = names_of(b);
            let na = names_of(a);
            let mut names_added: Vec<String> =
                na.difference(&nb).take(5).cloned().collect();
            let mut names_removed: Vec<String> =
                nb.difference(&na).take(5).cloned().collect();
            names_added.sort();
            names_removed.sort();
            let texts_changed = b["texts"] != a["texts"];
            let changed =
                cb != ca || !names_added.is_empty() || !names_removed.is_empty() || texts_changed;
            let detail = serde_json::json!({
                "interactive_count_before": cb, "interactive_count_after": ca,
                "names_added": names_added, "names_removed": names_removed,
                "texts_changed": texts_changed,
            });
            (true, changed, detail)
        }
        _ => (
            false,
            false,
            serde_json::json!(
                "summary no disponible antes o después (timeout o app no accesible)"
            ),
        ),
    };
    serde_json::json!({
        "focus_before": focus_before, "focus_after": focus_after,
        "focus_changed": focus_changed,
        "windows_added": added, "windows_removed": removed,
        "summary_checked": summary_checked, "summary_changed": summary_changed,
        "summary_detail": summary_detail,
    })
}

async fn sync_list_into_state(st: &SharedState) -> anyhow::Result<Vec<Value>> {
    let raw = crate::mangowc_ipc::list_windows_raw().await?;
    for w in &raw {
        if let Some(id) = w.get("id").and_then(|x| x.as_i64()) {
            state::upsert_window(st, id, &val(w, "title"), &val(w, "appid"), &val(w, "monitor"), val_i(w, "pid")).await;
        }
    }
    Ok(raw)
}

fn to_window_entry(w: &Value, focused_id: Option<i64>) -> Value {
    let id = w.get("id").and_then(|x| x.as_i64()).unwrap_or(-1);
    serde_json::json!({
        "id": id,
        "title": val(w, "title"),
        "app_id": val(w, "appid"),
        "monitor": val(w, "monitor"),
        "pid": val_i(w, "pid"),
        "focused": Some(id) == focused_id,
    })
}

#[tool_router]
impl MangoMcp {
    pub fn new(state: SharedState) -> Self {
        Self { state, tool_router: ToolRouter::default() }
    }

    #[tool(description = "Lista todas las ventanas (id, título, app_id, monitor). Actualiza el estado interno.")]
    async fn list_windows(&self, _ctx: RequestContext<RoleServer>) -> Result<CallToolResult, ErrorData> {
        let raw = sync_list_into_state(&self.state).await.map_err(|e| ErrorData::internal_error(e.to_string(), None))?;
        let focused = self.state.read().await.focused_id;
        let windows: Vec<_> = raw.iter().map(|w| to_window_entry(w, focused)).collect();
        Ok(CallToolResult::structured(serde_json::json!({"windows": windows})))
    }

    #[tool(description = "Enfoca una ventana por id vía `mmsg dispatch focusid,<id>`.")]
    async fn focus_window(&self, Parameters(a): Parameters<FocusArgs>) -> Result<CallToolResult, ErrorData> {
        crate::mangowc_ipc::focus_window_raw(a.window_id)
            .await
            .map_err(|e| ErrorData::internal_error(e.to_string(), None))?;
        // verifica + actualiza estado
        if let Ok(Some(v)) = crate::mangowc_ipc::get_client_raw(a.window_id).await {
            state::upsert_window(&self.state, a.window_id, &val(&v, "title"), &val(&v, "appid"), &val(&v, "monitor"), val_i(&v, "pid")).await;
        }
        state::mark_focused(&self.state, a.window_id).await;
        let focused = crate::mangowc_ipc::get_focused_raw().await.map_err(|e| ErrorData::internal_error(e.to_string(), None))?;
        let verified = focused
            .as_ref()
            .and_then(|v| v.get("id"))
            .and_then(|x| x.as_i64())
            == Some(a.window_id);
        Ok(CallToolResult::structured(serde_json::json!({"ok": true, "focused": focused, "verified": verified})))
    }

    #[tool(description = "Mueve una ventana al tag indicado (1-9) vía `mmsg dispatch tag,<n>`. Verifica con get client.")]
    async fn move_to_tag(
        &self,
        Parameters(a): Parameters<MoveToTagArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        if resolve_window(a.window_id).await.is_err() {
            return Ok(CallToolResult::structured(serde_json::json!({
                "ok": false, "window_id": a.window_id,
                "reason": "window_not_found", "can_continue": false,
            })));
        }
        if let Err(e) = crate::mangowc_ipc::move_to_tag_raw(a.window_id, a.tag).await {
            return Ok(CallToolResult::structured(serde_json::json!({
                "ok": false, "window_id": a.window_id,
                "reason": "move_failed", "detail": e.to_string(),
            })));
        }
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let tags = crate::mangowc_ipc::get_client_raw(a.window_id)
            .await
            .ok()
            .flatten()
            .and_then(|v| v.get("tags").cloned());
        let verified = tags
            .as_ref()
            .and_then(|t| t.as_array())
            .map(|arr| arr.iter().any(|x| x.as_u64() == Some(a.tag as u64)))
            .unwrap_or(false);
        Ok(CallToolResult::structured(serde_json::json!({
            "ok": true, "window_id": a.window_id, "tag": a.tag,
            "tags": tags, "verified": verified,
        })))
    }

    #[tool(description = "Muestra el tag indicado (1-9) en el monitor enfocado vía `mmsg dispatch view,<n>`. Verifica con get all-monitors.")]
    async fn switch_tag(
        &self,
        Parameters(a): Parameters<SwitchTagArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        if let Err(e) = crate::mangowc_ipc::view_tag_raw(a.tag).await {
            return Ok(CallToolResult::structured(serde_json::json!({
                "ok": false, "tag": a.tag,
                "reason": "switch_failed", "detail": e.to_string(),
            })));
        }
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let active = active_tags().await;
        let verified = active.contains(&(a.tag as i64));
        Ok(CallToolResult::structured(serde_json::json!({
            "ok": true, "tag": a.tag, "active_tags": active, "verified": verified,
        })))
    }

    #[tool(description = "Pantalla completa sí/no de forma idempotente (solo hace toggle si hace falta). Verifica con get client.")]
    async fn set_fullscreen(
        &self,
        Parameters(a): Parameters<FullscreenArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        if resolve_window(a.window_id).await.is_err() {
            return Ok(CallToolResult::structured(serde_json::json!({
                "ok": false, "window_id": a.window_id,
                "reason": "window_not_found", "can_continue": false,
            })));
        }
        match crate::mangowc_ipc::set_fullscreen_raw(a.window_id, a.fullscreen).await {
            Ok(fin) => Ok(CallToolResult::structured(serde_json::json!({
                "ok": true, "window_id": a.window_id,
                "requested": a.fullscreen, "fullscreen": fin, "verified": fin == a.fullscreen,
            }))),
            Err(e) => Ok(CallToolResult::structured(serde_json::json!({
                "ok": false, "window_id": a.window_id,
                "reason": "fullscreen_failed", "detail": e.to_string(),
            }))),
        }
    }

    #[tool(description = "Devuelve la ventana actualmente enfocada (o null).")]
    async fn get_focused_window(&self, _ctx: RequestContext<RoleServer>) -> Result<CallToolResult, ErrorData> {
        let f = crate::mangowc_ipc::get_focused_raw().await.map_err(|e| ErrorData::internal_error(e.to_string(), None))?;
        if let Some(v) = &f {
            if let Some(id) = v.get("id").and_then(|x| x.as_i64()) {
                state::mark_focused(&self.state, id).await;
            }
        }
        Ok(CallToolResult::structured(serde_json::json!({"window": f})))
    }

    #[tool(description = "Tiempo activa de una ventana y si sigue viva.")]
    async fn get_window_progress(&self, Parameters(a): Parameters<ProgressArgs>) -> Result<CallToolResult, ErrorData> {
        let _ = sync_list_into_state(&self.state).await;
        let g = self.state.read().await;
        let now = state::now_ms();
        match g.windows.get(&a.window_id) {
            Some(w) => Ok(CallToolResult::structured(serde_json::json!({
                "alive": true,
                "active_secs": (now.saturating_sub(w.first_seen_ms)) as f64 / 1000.0,
                "is_focused": Some(w.id) == g.focused_id,
                "window": {"id": w.id, "title": w.title, "app_id": w.appid},
            }))),
            None => Ok(CallToolResult::structured(serde_json::json!({"alive": false, "active_secs": 0.0, "is_focused": false}))),
        }
    }

    #[tool(description = "Estado completo del escritorio para el modelo principal.")]
    async fn get_desktop_state(&self, _ctx: RequestContext<RoleServer>) -> Result<CallToolResult, ErrorData> {
        let _ = sync_list_into_state(&self.state).await;
        let snap = state::snapshot(&self.state).await;
        Ok(CallToolResult::structured(snap))
    }

    #[tool(description = "Delega una decisión tipada a Jev (choice/noul/score). Inyecta el desktop-state como contexto.")]
    async fn ask_jev(&self, Parameters(a): Parameters<AskJevArgs>) -> Result<CallToolResult, ErrorData> {
        let desktop = state::snapshot(&self.state).await;
        let full_state = serde_json::json!({"desktop": desktop, "task": a.state});
        // modo mock si no hay key (útil en VPS sin key aún)
        if std::env::var("OPENROUTER_API_KEY").unwrap_or_default().is_empty() {
            return Ok(CallToolResult::structured(serde_json::json!({
                "mock": true,
                "note": "sin OPENROUTER_API_KEY: devuelve stub",
                "state_sent": full_state,
                "questions_sent": a.questions,
            })));
        }
        let v = crate::jev_client::ask_jev(full_state, a.questions)
            .await
            .map_err(|e| ErrorData::internal_error(e.to_string(), None))?;
        Ok(CallToolResult::structured(v))
    }

    // ---- Accesibilidad pura (AT-SPI). Sin OCR, sin screenshots. ----

    #[tool(description = "Lee el árbol de accesibilidad (AT-SPI) de una ventana. Si no es accesible devuelve accessible:false y el agente debe parar.")]
    async fn get_window_content(
        &self,
        Parameters(a): Parameters<ContentArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let (pid, appid, title) = match resolve_window(a.window_id).await {
            Ok(t) => t,
            Err(body) => return Ok(CallToolResult::structured(body)),
        };
        let depth = a.max_depth.unwrap_or(10).min(16);
        let fut = crate::atspi_reader::window_tree(pid, &appid, &title, depth);
        match tokio::time::timeout(std::time::Duration::from_secs(25), fut).await {
            Err(_) => Ok(CallToolResult::structured(atspi_err(
                a.window_id,
                &appid,
                "atspi_timeout",
                "lectura AT-SPI superó 25s".into(),
            ))),
            Ok(Err(e)) => {
                let msg = e.to_string();
                let reason = if msg.starts_with(crate::atspi_reader::REASON_APP_NOT_REGISTERED) {
                    crate::atspi_reader::REASON_APP_NOT_REGISTERED
                } else {
                    "atspi_error"
                };
                Ok(CallToolResult::structured(atspi_err(
                    a.window_id, &appid, reason, msg,
                )))
            }
            Ok(Ok(mut body)) => {
                if a.include_text_only.unwrap_or(false)
                    && let Some(pruned) = crate::atspi_reader::prune_to_text(&body["tree"])
                {
                    body["tree"] = pruned;
                }
                Ok(CallToolResult::structured(atspi_ok(
                    a.window_id, &appid, body,
                )))
            }
        }
    }

    #[tool(description = "Resumen compacto del árbol AT-SPI (elementos interactivos + texto visible) para pasar a Jev como estado.")]
    async fn get_accessible_tree_summary(
        &self,
        Parameters(a): Parameters<WindowIdArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let (pid, appid, title) = match resolve_window(a.window_id).await {
            Ok(t) => t,
            Err(body) => return Ok(CallToolResult::structured(body)),
        };
        let fut = crate::atspi_reader::window_tree(pid, &appid, &title, 12);
        match tokio::time::timeout(std::time::Duration::from_secs(25), fut).await {
            Err(_) => Ok(CallToolResult::structured(atspi_err(
                a.window_id,
                &appid,
                "atspi_timeout",
                "lectura AT-SPI superó 25s".into(),
            ))),
            Ok(Err(e)) => Ok(CallToolResult::structured(atspi_err(
                a.window_id,
                &appid,
                crate::atspi_reader::REASON_APP_NOT_REGISTERED,
                e.to_string(),
            ))),
            Ok(Ok(body)) => {
                let (interactive, texts) = summarize_tree(&body["tree"]);
                Ok(CallToolResult::structured(serde_json::json!({
                    "window_id": a.window_id, "app_id": appid, "source": "atspi",
                    "accessible": true,
                    "interactive_elements": interactive,
                    "text_visible": texts,
                })))
            }
        }
    }

    #[tool(description = "Ejecuta una acción AT-SPI sobre un elemento (por path de nombres). Preferir siempre a send_keys/click_at.")]
    async fn invoke_accessible_action(
        &self,
        Parameters(a): Parameters<InvokeArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let (pid, appid, title) = match resolve_window(a.window_id).await {
            Ok(t) => t,
            Err(body) => return Ok(CallToolResult::structured(body)),
        };
        let fut = crate::atspi_reader::do_action_on(
            pid,
            &appid,
            &title,
            &a.element_path,
            &a.action,
        );
        match tokio::time::timeout(std::time::Duration::from_secs(15), fut).await {
            Err(_) => Ok(CallToolResult::structured(atspi_err(
                a.window_id,
                &appid,
                "atspi_timeout",
                "invoke superó 15s".into(),
            ))),
            Ok(Err(e)) => Ok(CallToolResult::structured(atspi_err(
                a.window_id,
                &appid,
                "invoke_failed",
                e.to_string(),
            ))),
            Ok(Ok(v)) => Ok(CallToolResult::structured(atspi_ok(
                a.window_id, &appid, v,
            ))),
        }
    }

    #[tool(description = "Escribe texto o pulsa tecla especial (key:Return) en la ventana enfocada. Backend wtype, fallback ydotool. Documentar por qué no se usó invoke_accessible_action.")]
    async fn send_keys(
        &self,
        Parameters(a): Parameters<KeysArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        if resolve_window(a.window_id).await.is_err() {
            return Ok(CallToolResult::structured(serde_json::json!({
                "accessible": false, "window_id": a.window_id,
                "reason": "window_not_found", "can_continue": false,
            })));
        }
        // Enfocar primero para que las teclas vayan a la ventana correcta.
        if let Err(e) = crate::mangowc_ipc::focus_window_raw(a.window_id).await {
            return Ok(CallToolResult::structured(serde_json::json!({
                "ok": false, "window_id": a.window_id,
                "reason": "focus_failed", "detail": e.to_string(),
            })));
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        match crate::input::send_keys(&a.keys).await {
            Ok(backend) => Ok(CallToolResult::structured(serde_json::json!({
                "ok": true, "window_id": a.window_id, "backend": backend, "keys": a.keys,
            }))),
            Err(e) => Ok(CallToolResult::structured(serde_json::json!({
                "ok": false, "window_id": a.window_id,
                "reason": "input_failed", "detail": e.to_string(),
            }))),
        }
    }

    #[tool(description = "Clic de ratón a coordenadas absolutas + VERIFICACIÓN de efecto (foco, ventanas, diff AT-SPI). ÚLTIMO RECURSO: preferir invoke_accessible_action. Requiere ydotoold como root.")]
    async fn click_at(
        &self,
        Parameters(a): Parameters<ClickArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let (pid, appid, title) = match resolve_window(a.window_id).await {
            Ok(t) => t,
            Err(body) => return Ok(CallToolResult::structured(body)),
        };
        let button = a.button.clone().unwrap_or_else(|| "left".into());
        // 1. Estado previo (foco + ventanas son baratos; el summary va con timeout).
        let focus_before = focused_id_opt().await;
        let wins_before = window_ids().await;
        let sum_before = summary_snapshot(pid, &appid, &title).await;
        // 2. El click propiamente dicho (con calibración; falla honesto si no converge).
        let (how, calib) = match crate::input::click_at(a.x, a.y, &button).await {
            Ok(t) => t,
            Err(e) => {
                return Ok(CallToolResult::structured(serde_json::json!({
                    "ok": false, "window_id": a.window_id,
                    "reason": "input_failed", "detail": e.to_string(),
                })));
            }
        };
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        // 3. Estado posterior y diff = atribución de efecto.
        let focus_after = focused_id_opt().await;
        let wins_after = window_ids().await;
        let sum_after = summary_snapshot(pid, &appid, &title).await;
        let effect = diff_click_effect(
            focus_before,
            focus_after,
            &wins_before,
            &wins_after,
            sum_before.as_ref(),
            sum_after.as_ref(),
        );
        let verified = effect["focus_changed"]
            .as_bool()
            .unwrap_or(false)
            || effect["summary_changed"].as_bool().unwrap_or(false)
            || !effect["windows_added"]
                .as_array()
                .map(|v| v.is_empty())
                .unwrap_or(true)
            || !effect["windows_removed"]
                .as_array()
                .map(|v| v.is_empty())
                .unwrap_or(true);
        Ok(CallToolResult::structured(serde_json::json!({
            "ok": true, "window_id": a.window_id,
            "x": a.x, "y": a.y, "button": button, "via": how,
            "calibration": calib,
            "effect": effect, "verified": verified,
            "note": if verified {
                "efecto observado tras el click (ver effect)"
            } else {
                "click entregado pero SIN efecto observable: acto de fe no confirmado"
            },
        })))
    }

    #[tool(description = "Texto plano agregado del árbol AT-SPI. Rápido; para detalle usar get_window_content.")]
    async fn get_window_text(
        &self,
        Parameters(a): Parameters<WindowIdArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let (pid, appid, title) = match resolve_window(a.window_id).await {
            Ok(t) => t,
            Err(body) => return Ok(CallToolResult::structured(body)),
        };
        match crate::atspi_reader::window_text(pid, &appid, &title).await {
            Ok(t) => Ok(CallToolResult::structured(serde_json::json!({
                "window_id": a.window_id, "app_id": appid, "source": "atspi",
                "accessible": true, "text": t,
            }))),
            Err(e) => Ok(CallToolResult::structured(atspi_err(
                a.window_id,
                &appid,
                crate::atspi_reader::REASON_APP_NOT_REGISTERED,
                e.to_string(),
            ))),
        }
    }

    // ---- Jev decide (plan / verify / choose). Reusan ask_jev nativo. ----

    #[tool(description = "Jev elige la próxima acción hacia un objetivo dado el estado y las acciones disponibles. Un paso por llamada; el agente itera hasta max_steps.")]
    async fn ask_jev_plan(
        &self,
        Parameters(a): Parameters<PlanArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        if std::env::var("OPENROUTER_API_KEY").unwrap_or_default().is_empty() {
            return Ok(CallToolResult::structured(serde_json::json!({
                "mock": true, "note": "sin OPENROUTER_API_KEY",
                "goal": a.goal, "state": a.state,
            })));
        }
        let full_state = serde_json::json!({
            "goal": a.goal, "desktop_state": a.state,
            "available_actions": a.available_actions, "max_steps": a.max_steps.unwrap_or(5),
        });
        let questions = serde_json::json!({
            "next_action": {"type": "choice",
                "instructions": "Elige UNA acción disponible como próximo paso hacia el objetivo. Si el objetivo ya está cumplido, elige 'done'.",
                "criteria": a.available_actions},
            "done": {"type": "noul",
                "instructions": "¿El estado actual ya cumple el objetivo?",
                "criteria": {"true": "Objetivo cumplido en el estado actual", "false": "Falta trabajo"}},
        });
        let v = crate::jev_client::ask_jev(full_state, questions)
            .await
            .map_err(|e| ErrorData::internal_error(e.to_string(), None))?;
        Ok(CallToolResult::structured(v))
    }

    #[tool(description = "Jev verifica si el estado cumple el objetivo. Devuelve goal_met (noul) + razón.")]
    async fn ask_jev_verify(
        &self,
        Parameters(a): Parameters<VerifyArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        if std::env::var("OPENROUTER_API_KEY").unwrap_or_default().is_empty() {
            return Ok(CallToolResult::structured(serde_json::json!({
                "mock": true, "goal": a.goal, "expected": a.expected,
            })));
        }
        let full_state =
            serde_json::json!({"goal": a.goal, "state": a.state, "expected": a.expected});
        let questions = serde_json::json!({
            "goal_met": {"type": "noul",
                "instructions": "¿El estado actual cumple el objetivo con el resultado esperado?",
                "criteria": {"true": "Estado cumple objetivo y expected", "false": "No lo cumple"}},
        });
        let v = crate::jev_client::ask_jev(full_state, questions)
            .await
            .map_err(|e| ErrorData::internal_error(e.to_string(), None))?;
        Ok(CallToolResult::structured(v))
    }

    #[tool(description = "Jev elige qué elemento interactivo accionar para avanzar hacia el objetivo. Devuelve nombre + confianza; el agente lo mapea a element_path.")]
    async fn ask_jev_choose_element(
        &self,
        Parameters(a): Parameters<ChooseArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        if std::env::var("OPENROUTER_API_KEY").unwrap_or_default().is_empty() {
            return Ok(CallToolResult::structured(serde_json::json!({
                "mock": true, "goal": a.goal,
            })));
        }
        let elems = a.summary.get("interactive_elements");
        let mut criteria = serde_json::Map::new();
        if let Some(arr) = elems.and_then(|e| e.as_array()) {
            for e in arr {
                let n = e.get("name").and_then(|n| n.as_str()).unwrap_or("");
                let r = e.get("role").and_then(|x| x.as_str()).unwrap_or("");
                if !n.is_empty() && !criteria.contains_key(n) {
                    criteria.insert(n.to_owned(), serde_json::json!(r));
                }
            }
        }
        let questions = serde_json::json!({
            "element": {"type": "choice",
                "instructions": "Elige el elemento a accionar como próximo paso hacia el objetivo.",
                "criteria": criteria},
        });
        let full_state = serde_json::json!({"goal": a.goal, "summary": a.summary});
        let v = crate::jev_client::ask_jev(full_state, questions)
            .await
            .map_err(|e| ErrorData::internal_error(e.to_string(), None))?;
        Ok(CallToolResult::structured(v))
    }
}

#[tool_handler]
impl ServerHandler for MangoMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }
}
