//! Cloudflare Worker glue: HTTP routes, KV cache, cron refresh, MCP auth.

use serde_json::{json, Value};
use worker::*;

use crate::bonjourr::{to_bonjourr, Unit};
use crate::mcp::{self, Action};
use crate::model::{Lang, Snapshot};
use crate::{auth, hko};

/// Cache is treated as fresh for this many seconds. Must match the cron
/// interval in `wrangler.toml` so a new snapshot is ready before requests
/// ask for a fresh one.
const FRESH_SECS: i64 = 300;
const CACHE_BINDING: &str = "WEATHER_CACHE";
const API_KEY_SECRET: &str = "MCP_API_KEY";
const LANGS: [Lang; 3] = [Lang::En, Lang::Tc, Lang::Sc];

fn now_unix() -> i64 {
    (Date::now().as_millis() / 1000) as i64
}

fn cache_key(lang: Lang) -> String {
    format!("weather:snapshot:v1:{}", lang.hko())
}

async fn fetch_json(url: &str) -> Result<Value> {
    let parsed = Url::parse(url).map_err(|e| Error::from(format!("bad HKO url {url}: {e}")))?;
    let mut response = Fetch::Url(parsed).send().await?;
    if response.status_code() != 200 {
        return Err(Error::from(format!(
            "HKO returned HTTP {} for {url}",
            response.status_code()
        )));
    }
    response.json::<Value>().await
}

/// Fetch the HKO feeds for one language and build a snapshot. `rhrread` and
/// `fnd` are required; `flw`, `warnsum` and `swt` are optional.
async fn fetch_snapshot(lang: Lang, now: i64) -> Result<Snapshot> {
    let rhrread = fetch_json(&hko::feed_url("rhrread", lang)).await?;
    let fnd = fetch_json(&hko::feed_url("fnd", lang)).await?;
    let flw = fetch_json(&hko::feed_url("flw", lang)).await.ok();
    let warnsum = fetch_json(&hko::feed_url("warnsum", lang)).await.ok();
    let swt = fetch_json(&hko::feed_url("swt", lang)).await.ok();
    hko::build_snapshot(
        now,
        lang,
        &rhrread,
        &fnd,
        flw.as_ref(),
        warnsum.as_ref(),
        swt.as_ref(),
    )
    .map_err(Error::from)
}

async fn kv_read(kv: &KvStore, lang: Lang) -> Option<Snapshot> {
    let raw = kv.get(&cache_key(lang)).text().await.ok()??;
    serde_json::from_str(&raw).ok()
}

async fn kv_write(kv: &KvStore, snapshot: &Snapshot) {
    let Ok(encoded) = serde_json::to_string(snapshot) else {
        return;
    };
    let lang = Lang::parse(&snapshot.lang).unwrap_or_default();
    if let Ok(builder) = kv.put(&cache_key(lang), encoded) {
        if let Err(e) = builder.execute().await {
            console_error!("KV write failed: {e}");
        }
    }
}

/// Return a snapshot for `lang`: fresh cache, else live HKO fetch, else stale
/// cache if HKO fails.
async fn load_snapshot(env: &Env, lang: Lang) -> Result<Snapshot> {
    let kv = env.kv(CACHE_BINDING).ok();
    let cached = match &kv {
        Some(store) => kv_read(store, lang).await,
        None => None,
    };
    let now = now_unix();

    if let Some(snapshot) = &cached {
        if now - snapshot.fetched_at <= FRESH_SECS {
            return Ok(snapshot.clone());
        }
    }

    match fetch_snapshot(lang, now).await {
        Ok(snapshot) => {
            if let Some(store) = &kv {
                kv_write(store, &snapshot).await;
            }
            Ok(snapshot)
        }
        Err(e) => {
            if let Some(snapshot) = cached {
                console_warn!("HKO fetch failed, serving stale cache: {e}");
                Ok(snapshot)
            } else {
                Err(e)
            }
        }
    }
}

fn cors(response: &mut Response) {
    let headers = response.headers_mut();
    let _ = headers.set("Access-Control-Allow-Origin", "*");
    let _ = headers.set(
        "Access-Control-Allow-Headers",
        "Authorization, Content-Type, Accept, Mcp-Session-Id, MCP-Protocol-Version",
    );
    let _ = headers.set("Access-Control-Allow-Methods", "GET, POST, OPTIONS");
}

fn json_response(value: &Value, status: u16) -> Result<Response> {
    let mut response = Response::from_json(value)?.with_status(status);
    response
        .headers_mut()
        .set("Content-Type", "application/json; charset=utf-8")?;
    cors(&mut response);
    Ok(response)
}

fn error_json(status: u16, message: &str) -> Result<Response> {
    json_response(&json!({ "error": message }), status)
}

#[event(fetch)]
async fn fetch(request: Request, env: Env, _ctx: worker::Context) -> Result<Response> {
    console_error_panic_hook::set_once();

    let url = request.url()?;
    let path = url.path().trim_end_matches('/').to_string();
    let method = request.method();

    if method == Method::Options {
        let mut response = Response::empty()?.with_status(204);
        cors(&mut response);
        return Ok(response);
    }

    match (method, path.as_str()) {
        (Method::Get, "/health") => json_response(&json!({ "status": "ok" }), 200),
        (Method::Get, "" | "/weather") => handle_weather(&env, &url).await,
        (Method::Post, "/mcp") => handle_mcp(&request, &env).await,
        (Method::Get, "/mcp") => {
            let mut response = error_json(405, "use POST for MCP JSON-RPC")?;
            response.headers_mut().set("Allow", "POST")?;
            Ok(response)
        }
        _ => error_json(404, "not found"),
    }
}

async fn handle_weather(env: &Env, url: &Url) -> Result<Response> {
    let mut lang = Lang::default();
    let mut unit = Unit::Celsius;

    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "lang" => lang = Lang::parse(&value).unwrap_or_default(),
            "unit" => unit = Unit::parse(Some(&value)),
            _ => {}
        }
    }

    match load_snapshot(env, lang).await {
        Ok(snapshot) => {
            let weather = to_bonjourr(&snapshot, lang, unit);
            let mut response = json_response(&json!(weather), 200)?;
            response
                .headers_mut()
                .set("Cache-Control", "public, max-age=60")?;
            Ok(response)
        }
        Err(e) => {
            console_error!("weather fetch failed: {e}");
            error_json(503, "weather data is not available right now")
        }
    }
}

async fn handle_mcp(request: &Request, env: &Env) -> Result<Response> {
    let expected = env
        .secret(API_KEY_SECRET)
        .map(|secret| secret.to_string())
        .unwrap_or_default();
    let header = request.headers().get("Authorization").ok().flatten();

    if !auth::is_authorized(header.as_deref(), &expected) {
        let mut response = error_json(401, "unauthorized: send Authorization: Bearer <api key>")?;
        response.headers_mut().set("WWW-Authenticate", "Bearer")?;
        return Ok(response);
    }

    let mut request = request.clone()?;
    let body = request.text().await?;
    let Ok(message) = serde_json::from_str::<Value>(&body) else {
        return json_response(
            &mcp::error_response(None, mcp::PARSE_ERROR, "parse error: expected JSON"),
            400,
        );
    };

    match mcp::dispatch(&message) {
        Action::Reply(None) => {
            let mut response = Response::empty()?.with_status(202);
            cors(&mut response);
            Ok(response)
        }
        Action::Reply(Some(response)) => json_response(&response, 200),
        Action::CallTool { id, name, args } => {
            let lang = mcp::tool_lang(&args);
            let snapshot = load_snapshot(env, lang).await.ok();
            let response = mcp::call_tool(id, &name, &args, snapshot.as_ref());
            json_response(&response, 200)
        }
    }
}

/// Cron refresh: refetch every language so the cache is warm.
#[event(scheduled)]
async fn scheduled(_event: ScheduledEvent, env: Env, _ctx: ScheduleContext) {
    console_error_panic_hook::set_once();

    let Ok(kv) = env.kv(CACHE_BINDING) else {
        console_error!("missing KV binding {CACHE_BINDING}");
        return;
    };
    let now = now_unix();
    for lang in LANGS {
        match fetch_snapshot(lang, now).await {
            Ok(snapshot) => {
                kv_write(&kv, &snapshot).await;
                console_log!("refreshed weather snapshot for {}", lang.hko());
            }
            Err(e) => console_error!("refresh failed for {}: {e}", lang.hko()),
        }
    }
}
