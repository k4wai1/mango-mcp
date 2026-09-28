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
        Ok(CallToolResult::structured(serde_json::json!({"ok": true, "focused": focused})))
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

    #[tool(description = "Clic de ratón a coordenadas absolutas. ÚLTIMO RECURSO: preferir invoke_accessible_action. Requiere ydotoold como root.")]
    async fn click_at(
        &self,
        Parameters(a): Parameters<ClickArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        if resolve_window(a.window_id).await.is_err() {
            return Ok(CallToolResult::structured(serde_json::json!({
                "accessible": false, "window_id": a.window_id,
                "reason": "window_not_found", "can_continue": false,
            })));
        }
        let button = a.button.clone().unwrap_or_else(|| "left".into());
        match crate::input::click_at(a.x, a.y, &button).await {
            Ok(how) => Ok(CallToolResult::structured(serde_json::json!({
                "ok": true, "window_id": a.window_id,
                "x": a.x, "y": a.y, "button": button, "via": how,
                "note": "click_at es último recurso; preferir invoke_accessible_action",
            }))),
            Err(e) => Ok(CallToolResult::structured(serde_json::json!({
                "ok": false, "window_id": a.window_id,
                "reason": "input_failed", "detail": e.to_string(),
            }))),
        }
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
