use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::RwLock;

pub fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct KnownWindow {
    pub id: i64,
    pub title: String,
    pub appid: String,
    pub monitor: String,
    pub pid: i64,
    pub first_seen_ms: u128,
    pub last_focus_ms: u128,
}

#[derive(Debug, Default)]
pub struct DesktopState {
    pub windows: HashMap<i64, KnownWindow>,
    pub focused_id: Option<i64>,
    pub focus_history: VecDeque<(i64, u128)>,
}

pub type SharedState = Arc<RwLock<DesktopState>>;

pub fn shared_state() -> SharedState {
    Arc::new(RwLock::new(DesktopState::default()))
}

pub async fn upsert_window(st: &SharedState, id: i64, title: &str, appid: &str, monitor: &str, pid: i64) {
    let mut g = st.write().await;
    let now = now_ms();
    g.windows
        .entry(id)
        .and_modify(|w| {
            w.title = title.to_owned();
            w.appid = appid.to_owned();
            w.monitor = monitor.to_owned();
            w.pid = pid;
        })
        .or_insert(KnownWindow {
            id,
            title: title.to_owned(),
            appid: appid.to_owned(),
            monitor: monitor.to_owned(),
            pid,
            first_seen_ms: now,
            last_focus_ms: 0,
        });
}

pub async fn mark_focused(st: &SharedState, id: i64) {
    let mut g = st.write().await;
    let now = now_ms();
    if let Some(w) = g.windows.get_mut(&id) {
        w.last_focus_ms = now;
    }
    g.focused_id = Some(id);
    g.focus_history.push_back((id, now));
    while g.focus_history.len() > 100 {
        g.focus_history.pop_front();
    }
}

pub async fn snapshot(st: &SharedState) -> serde_json::Value {
    let g = st.read().await;
    let now = now_ms();
    let windows: Vec<_> = g
        .windows
        .values()
        .map(|w| {
            serde_json::json!({
                "id": w.id,
                "title": w.title,
                "app_id": w.appid,
                "monitor": w.monitor,
                "pid": w.pid,
                "secs_since_focus": if w.last_focus_ms == 0 { serde_json::json!(-1.0) } else { serde_json::json!((now.saturating_sub(w.last_focus_ms)) as f64 / 1000.0) },
                "focused": Some(w.id) == g.focused_id,
            })
        })
        .collect();
    serde_json::json!({
        "windows": windows,
        "focused_id": g.focused_id,
        "history": g.focus_history.iter().map(|(id, ts)| serde_json::json!({"id": id, "ts_ms": ts})).collect::<Vec<_>>(),
        "ts_ms": now,
    })
}
