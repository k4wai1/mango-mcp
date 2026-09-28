use anyhow::{Context, Result};
use serde_json::Value;

/// Cliente Jev vía OpenRouter Decisions API.
/// POST https://openrouter.ai/api/alpha/decisions
/// { model:"typesafe/jev-1.13", state:Value, questions:{name:{type,instructions,criteria}} }
pub async fn ask_jev(state: Value, questions: Value) -> Result<Value> {
    let key = std::env::var("OPENROUTER_API_KEY").context("falta OPENROUTER_API_KEY en env/.env")?;
    let body = serde_json::json!({
        "model": "typesafe/jev-1.13",
        "state": state,
        "questions": questions,
    });
    let client = reqwest::Client::new();
    let resp = client
        .post("https://openrouter.ai/api/alpha/decisions")
        .bearer_auth(key)
        .header("Content-Type", "application/json")
        .header("HTTP-Referer", "https://github.com/mango-mcp")
        .header("X-Title", "mango-mcp-server")
        .json(&body)
        .send()
        .await
        .context("falló POST a OpenRouter decisions")?;
    let status = resp.status();
    let v: Value = resp.json().await.context("respuesta no-JSON de Jev")?;
    if !status.is_success() {
        anyhow::bail!("Jev HTTP {status}: {v}");
    }
    Ok(v)
}
