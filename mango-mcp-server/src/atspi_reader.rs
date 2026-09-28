//! Lector AT-SPI (única fuente de contenido de ventanas).
//!
//! Sin OCR, sin screenshots. Si la app no está en el bus AT-SPI se devuelve
//! un error estructurado `application_not_in_atspi_bus` y el llamante para.
//! El MCP nunca adivina contenido.

use anyhow::{Context, Result};
use atspi::proxy::accessible::AccessibleProxy;
use atspi::proxy::action::ActionProxy;
use atspi::proxy::component::ComponentProxy;
use atspi::proxy::text::TextProxy;
use atspi::{AccessibilityConnection, CoordType, ObjectRefOwned};
use serde_json::{Value, json};

pub const REASON_APP_NOT_REGISTERED: &str = "application_not_in_atspi_bus";

/// Conexión al bus de accesibilidad.
async fn connect() -> Result<AccessibilityConnection> {
    AccessibilityConnection::new()
        .await
        .map_err(|e| anyhow::anyhow!("atspi_bus_unavailable: {e}"))
}

/// Busca la app en el bus AT-SPI, primero por PID (robusto ante nombres
/// distintos entre mmsg y AT-SPI), luego por coincidencia de nombre.
///
/// Devuelve (conexión, bus_name de la app, nombre de la app).
async fn find_app(
    pid: i64,
    appid_hint: &str,
) -> Result<(AccessibilityConnection, String, String)> {
    let conn = connect().await?;
    let reg = conn
        .root_accessible_on_registry()
        .await
        .context("no se pudo leer la raíz del registro AT-SPI")?;
    let apps = reg
        .get_children()
        .await
        .context("el registro AT-SPI no devolvió aplicaciones")?;
    let dbus = zbus::fdo::DBusProxy::new(conn.connection())
        .await
        .context("no se pudo crear proxy DBus sobre el bus a11y")?;

    // 1) por PID vía GetConnectionUnixProcessID (el nombre del bus no miente)
    for app in &apps {
        if app.is_null() {
            continue;
        }
        let Some(bus) = app.name_as_str() else {
            continue;
        };
        let Ok(bn) = zbus::names::BusName::try_from(bus) else {
            continue;
        };
        if let Ok(got) = dbus.get_connection_unix_process_id(bn).await
            && got as i64 == pid
        {
            let aname = app_name_of(&conn, app).await;
            return Ok((conn, bus.to_owned(), aname));
        }
    }
    // 2) por nombre (appid de mmsg vs nombre AT-SPI, insensible a mayúsculas)
    let hint = appid_hint.to_lowercase();
    if !hint.is_empty() {
        for app in &apps {
            if app.is_null() {
                continue;
            }
            let aname = app_name_of(&conn, app).await;
            let low = aname.to_lowercase();
            if !low.is_empty() && (low.contains(&hint) || hint.contains(&low)) {
                let bus = app.name_as_str().unwrap_or("").to_owned();
                return Ok((conn, bus, aname));
            }
        }
    }
    let registered: Vec<String> = {
        let mut v = vec![];
        for app in &apps {
            if !app.is_null() {
                v.push(app_name_of(&conn, app).await);
            }
        }
        v
    };
    anyhow::bail!(
        "{}: pid={} appid_hint={:?}. Apps registradas: {:?}. Causas: Electron sin --force-renderer-accessibility, sandbox Flatpak, Qt sin QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1, o app sin soporte.",
        REASON_APP_NOT_REGISTERED,
        pid,
        appid_hint,
        registered
    )
}

async fn app_name_of(conn: &AccessibilityConnection, app: &ObjectRefOwned) -> String {
    match accessible_proxy(conn, app).await {
        Ok(p) => p.name().await.unwrap_or_default(),
        Err(_) => String::new(),
    }
}

/// Elige el frame a recorrer: si la app tiene una sola ventana se usa esa;
/// si hay varias se busca por título; si no hay coincidencia se usa la
/// primera y se registra cómo se eligió (el agente decide si le vale).
async fn select_frame(
    conn: &AccessibilityConnection,
    app_root: &ObjectRefOwned,
    title_hint: &str,
) -> Result<(ObjectRefOwned, String)> {
    let root_proxy = accessible_proxy(conn, app_root).await?;
    let kids = root_proxy.get_children().await.unwrap_or_default();
    let kids: Vec<ObjectRefOwned> = kids.into_iter().filter(|k| !k.is_null()).collect();
    if kids.is_empty() {
        return Ok((app_root.clone(), "app_root_sin_hijos".to_owned()));
    }
    if kids.len() == 1 {
        return Ok((kids.into_iter().next().unwrap(), "single".to_owned()));
    }
    let want = title_hint.to_lowercase();
    if !want.is_empty() {
        for k in &kids {
            if let Ok(p) = accessible_proxy(conn, k).await
                && let Ok(n) = p.name().await
            {
                let low = n.to_lowercase();
                if !low.is_empty() && (low.contains(&want) || want.contains(&low)) {
                    return Ok((k.clone(), "title".to_owned()));
                }
            }
        }
    }
    Ok((kids.into_iter().next().unwrap(), "first_of_many".to_owned()))
}

/// Construye un proxy Accessible con destino explícito.
///
/// NOTA: `AccessibilityConnection::object_as_accessible` (atspi-connection
/// 0.14) tiene un bug en su rama de fallback: construye el proxy SIN
/// `destination`, así que todas las llamadas van a ningún lado y fallan en
/// silencio. Por eso construimos los proxies a mano. Verificado 2026-09-27.
async fn accessible_proxy<'a>(
    conn: &'a AccessibilityConnection,
    oref: &'a ObjectRefOwned,
) -> Result<AccessibleProxy<'a>> {
    AccessibleProxy::builder(conn.connection())
        .destination(oref.name_as_str().unwrap_or(""))
        .map_err(|e| anyhow::anyhow!("destino inválido: {e}"))?
        .path(oref.path_as_str())
        .map_err(|e| anyhow::anyhow!("path inválido: {e}"))?
        .build()
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))
}

async fn proxy_for<'a>(
    conn: &'a AccessibilityConnection,
    oref: &'a ObjectRefOwned,
) -> Result<AccessibleProxy<'a>> {
    accessible_proxy(conn, oref)
        .await
        .map_err(|e| anyhow::anyhow!("nodo inaccesible: {e}"))
}

/// Recorrido recursivo. Los nodos que fallan se cuentan en `skipped`
/// en lugar de abortar el árbol entero.
async fn walk(
    conn: &AccessibilityConnection,
    oref: &ObjectRefOwned,
    depth: u32,
    max_depth: u32,
    skipped: &mut u32,
) -> Option<Value> {
    let proxy = match proxy_for(conn, oref).await {
        Ok(p) => p,
        Err(_) => {
            *skipped += 1;
            return None;
        }
    };
    let role = proxy.get_role_name().await.unwrap_or_else(|_| "unknown".into());
    let name = proxy.name().await.unwrap_or_default();
    let mut node = json!({"role": role, "name": name});
    if let Ok(d) = proxy.description().await
        && !d.is_empty()
    {
        node["description"] = json!(d);
    }
    if let Ok(st) = proxy.get_state().await {
        let states: Vec<String> = st.iter().map(|s| format!("{s:?}")).collect();
        if !states.is_empty() {
            node["state"] = json!(states);
        }
    }
    // Texto (solo si implementa la interfaz Text y tiene contenido)
    if let Some(t) = node_text(conn, oref).await
        && !t.is_empty()
    {
        node["text"] = json!(t);
    }
    // Acciones disponibles
    if let Ok(ap) = action_proxy(conn, oref).await
        && let Ok(n) = ap.n_actions().await
    {
        let mut acts = vec![];
        for i in 0..n {
            if let Ok(a) = ap.get_name(i).await {
                acts.push(a);
            }
        }
        if !acts.is_empty() {
            node["actions"] = json!(acts);
        }
    }
    // Geometría relativa a la ventana
    if let Ok(cp) = component_proxy(conn, oref).await
        && let Ok((x, y, w, h)) = cp.get_extents(CoordType::Window).await
    {
        node["geometry"] = json!({"x": x, "y": y, "w": w, "h": h});
    }
    // Hijos
    if depth < max_depth {
        let mut children = vec![];
        if let Ok(kids) = proxy.get_children().await {
            for k in kids {
                if k.is_null() {
                    continue;
                }
                if let Some(c) = Box::pin(walk(conn, &k, depth + 1, max_depth, skipped)).await
                {
                    children.push(c);
                }
            }
        }
        if !children.is_empty() {
            node["children"] = json!(children);
        }
    }
    Some(node)
}

async fn action_proxy<'a>(
    conn: &'a AccessibilityConnection,
    oref: &'a ObjectRefOwned,
) -> Result<ActionProxy<'a>> {
    ActionProxy::builder(conn.connection())
        .destination(oref.name_as_str().unwrap_or(""))
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .path(oref.path_as_str())
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .build()
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))
}

async fn component_proxy<'a>(
    conn: &'a AccessibilityConnection,
    oref: &'a ObjectRefOwned,
) -> Result<ComponentProxy<'a>> {
    ComponentProxy::builder(conn.connection())
        .destination(oref.name_as_str().unwrap_or(""))
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .path(oref.path_as_str())
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .build()
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))
}

async fn node_text(conn: &AccessibilityConnection, oref: &ObjectRefOwned) -> Option<String> {
    let tp = TextProxy::builder(conn.connection())
        .destination(oref.name_as_str().unwrap_or(""))
        .ok()?
        .path(oref.path_as_str())
        .ok()?
        .build()
        .await
        .ok()?;
    let count = tp.character_count().await.ok()?;
    if count <= 0 {
        return None;
    }
    tp.get_text(0, count).await.ok()
}

/// Árbol completo de la ventana como JSON.
pub async fn window_tree(
    pid: i64,
    appid_hint: &str,
    title_hint: &str,
    max_depth: u32,
) -> Result<Value> {
    let (conn, bus_name, app_name) = find_app(pid, appid_hint).await?;
    let app_root = find_app_root(&conn, &bus_name).await?;
    let (frame, matched_by) = select_frame(&conn, &app_root, title_hint).await?;
    let mut skipped = 0u32;
    let tree = Box::pin(walk(&conn, &frame, 0, max_depth.max(1), &mut skipped))
        .await
        .unwrap_or(json!({"role": "unknown", "name": ""}));
    Ok(json!({
        "source": "atspi",
        "accessible": true,
        "app_name": app_name,
        "frame_matched_by": matched_by,
        "skipped_nodes": skipped,
        "tree": tree,
    }))
}

async fn find_app_root(
    conn: &AccessibilityConnection,
    bus_name: &str,
) -> Result<ObjectRefOwned> {
    let reg = conn.root_accessible_on_registry().await?;
    for app in reg.get_children().await.unwrap_or_default() {
        if !app.is_null() && app.name_as_str().unwrap_or("") == bus_name {
            return Ok(app);
        }
    }
    anyhow::bail!("la app salió del bus durante la lectura")
}

/// Busca un elemento por path de nombres/roles (insensible a mayúsculas).
/// Cada segmento casa con `name` o con `role` del nodo; la búsqueda de cada
/// segmento desciende en profundidad (DFS) para no exigir paths completos
/// cuando hay contenedores intermedios sin nombre.
pub async fn find_element(
    pid: i64,
    appid_hint: &str,
    title_hint: &str,
    path: &[String],
    max_depth: u32,
) -> Result<(ObjectRefOwned, Value)> {
    let (conn, bus_name, _) = find_app(pid, appid_hint).await?;
    let app_root = find_app_root(&conn, &bus_name).await?;
    let (frame, _) = select_frame(&conn, &app_root, title_hint).await?;
    let mut current = frame;
    let mut matched_roles = vec![];
    for seg in path {
        match find_descendant(&conn, &current, seg, max_depth.max(2)).await? {
            Some((oref, info)) => {
                current = oref;
                matched_roles.push(info);
            }
            None => anyhow::bail!(
                "element_not_found: segmento {:?} sin coincidencia bajo el nodo actual",
                seg
            ),
        }
    }
    Ok((current, json!(matched_roles)))
}

/// DFS: primer descendiente cuyo name o role coincida con `seg`.
async fn find_descendant(
    conn: &AccessibilityConnection,
    root: &ObjectRefOwned,
    seg: &str,
    depth_left: u32,
) -> Result<Option<(ObjectRefOwned, Value)>> {
    let proxy = proxy_for(conn, root).await?;
    let kids = proxy.get_children().await.unwrap_or_default();
    // 1) hijos directos primero
    for k in &kids {
        if k.is_null() {
            continue;
        }
        let Ok(p) = proxy_for(conn, k).await else {
            continue;
        };
        let nm = p.name().await.unwrap_or_default();
        let rl = p.get_role_name().await.unwrap_or_default();
        if nm.eq_ignore_ascii_case(seg) || rl.eq_ignore_ascii_case(seg) {
            return Ok(Some((k.clone(), json!({"role": rl, "name": nm}))));
        }
    }
    // 2) descenso recursivo
    if depth_left == 0 {
        return Ok(None);
    }
    for k in &kids {
        if k.is_null() {
            continue;
        }
        if let Ok(Some(hit)) = Box::pin(find_descendant(conn, k, seg, depth_left - 1)).await
        {
            return Ok(Some(hit));
        }
    }
    Ok(None)
}

/// Ejecuta una acción AT-SPI sobre el elemento localizado.
pub async fn do_action_on(
    pid: i64,
    appid_hint: &str,
    title_hint: &str,
    path: &[String],
    action: &str,
) -> Result<Value> {
    let (conn, bus_name, _) = find_app(pid, appid_hint).await?;
    let app_root = find_app_root(&conn, &bus_name).await?;
    let (frame, _) = select_frame(&conn, &app_root, title_hint).await?;
    // reutiliza find_element reconstruyendo desde el frame
    let _ = frame;
    let (oref, matched) = find_element(pid, appid_hint, title_hint, path, 10).await?;
    let ap = action_proxy(&conn, &oref).await?;
    let n = ap.n_actions().await.unwrap_or(0);
    let mut available = vec![];
    let mut idx: Option<i32> = None;
    for i in 0..n {
        if let Ok(an) = ap.get_name(i).await {
            if an.eq_ignore_ascii_case(action) && idx.is_none() {
                idx = Some(i);
            }
            available.push(an);
        }
    }
    let Some(i) = idx else {
        anyhow::bail!(
            "action_not_available: {:?} no existe en el elemento (disponibles: {:?})",
            action,
            available
        )
    };
    let done = ap.do_action(i).await.unwrap_or(false);
    Ok(json!({"matched": matched, "action": action, "result": done, "available": available}))
}

/// Agrega todo el texto del árbol (recorrido propio, sin depender del lector).
pub async fn window_text(pid: i64, appid_hint: &str, title_hint: &str) -> Result<String> {
    let v = window_tree(pid, appid_hint, title_hint, 12).await?;
    let mut out = vec![];
    collect_text(&v["tree"], &mut out);
    Ok(out.join("\n"))
}

fn collect_text(node: &Value, out: &mut Vec<String>) {
    if let Some(t) = node.get("text").and_then(|t| t.as_str())
        && !t.trim().is_empty()
    {
        out.push(t.to_owned());
    }
    if let Some(n) = node.get("name").and_then(|n| n.as_str())
        && !n.trim().is_empty()
    {
        let role = node.get("role").and_then(|r| r.as_str()).unwrap_or("");
        if ["label", "text", "entry", "heading", "caption"].contains(&role) {
            out.push(n.to_owned());
        }
    }
    if let Some(kids) = node.get("children").and_then(|c| c.as_array()) {
        for k in kids {
            collect_text(k, out);
        }
    }
}

/// Quita del árbol los nodos sin texto ni acciones (para `include_text_only`).
pub fn prune_to_text(node: &Value) -> Option<Value> {
    let has_text = node
        .get("text")
        .and_then(|t| t.as_str())
        .map(|t| !t.trim().is_empty())
        .unwrap_or(false);
    let has_actions = node
        .get("actions")
        .and_then(|a| a.as_array())
        .map(|a| !a.is_empty())
        .unwrap_or(false);
    let mut kept_children = vec![];
    if let Some(kids) = node.get("children").and_then(|c| c.as_array()) {
        for k in kids {
            if let Some(p) = prune_to_text(k) {
                kept_children.push(p);
            }
        }
    }
    if has_text || has_actions || !kept_children.is_empty() {
        let mut n = node.clone();
        if kept_children.is_empty() {
            n.as_object_mut().unwrap().remove("children");
        } else {
            n["children"] = json!(kept_children);
        }
        Some(n)
    } else {
        None
    }
}
