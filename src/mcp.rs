//! MCP (JSON-RPC 2.0) handler for the Hong Kong weather service.
//!
//! Stateless: every POST carries one JSON-RPC message. The worker checks the
//! API key before calling in here.

use serde_json::{json, Value};

use crate::bonjourr::{to_bonjourr, Unit};
use crate::model::{Lang, Snapshot};

/// Newest MCP protocol revision this server implements.
pub const PROTOCOL_VERSION: &str = "2025-06-18";
/// Revisions this server still answers for older clients.
pub const SUPPORTED_VERSIONS: [&str; 2] = ["2025-06-18", "2024-11-05"];
pub const SERVER_NAME: &str = "hk-weather-api";

pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;
pub const INTERNAL_ERROR: i64 = -32603;

/// What the worker should do with a parsed JSON-RPC message.
#[derive(Debug)]
pub enum Action {
    /// Answer with this body. `None` means it was a notification: reply 202
    /// with no body.
    Reply(Option<Value>),
    /// `tools/call`: the worker loads a snapshot for the tool language, then
    /// calls [`call_tool`].
    CallTool {
        id: Value,
        name: String,
        args: Value,
    },
}

pub fn success(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

pub fn error_response(id: Option<Value>, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id.unwrap_or(Value::Null),
        "error": { "code": code, "message": message }
    })
}

fn initialize_result(params: Option<&Value>) -> Value {
    let requested = params
        .and_then(|v| v.get("protocolVersion"))
        .and_then(Value::as_str);
    let version = requested
        .filter(|v| SUPPORTED_VERSIONS.contains(v))
        .unwrap_or(PROTOCOL_VERSION);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": {} },
        "serverInfo": { "name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION") },
        "instructions": "Hong Kong weather from HKO open data. Use get_weather for the Bonjourr weather API format, or get_weather_details for current readings, the nine-day forecast and the local forecast text."
    })
}

fn tools_list() -> Value {
    json!({
        "tools": [
            {
                "name": "get_weather",
                "description": "Hong Kong weather in the Bonjourr weather API simple format: meta, geo, now (icon, temp, feels, description), sun (rise, set) and five daily high/low entries.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "lang": {
                            "type": "string",
                            "enum": ["en", "zh-hk", "zh-cn"],
                            "description": "Response language: en (default), zh-hk (Traditional Chinese), zh-cn (Simplified Chinese)."
                        },
                        "unit": {
                            "type": "string",
                            "enum": ["C", "F"],
                            "description": "Temperature unit. Default C."
                        }
                    }
                }
            },
            {
                "name": "get_weather_details",
                "description": "Hong Kong detailed weather: current readings (temperature, humidity, rainfall, HKO icon code), the nine-day forecast with weather text, and the local weather forecast text.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "lang": {
                            "type": "string",
                            "enum": ["en", "zh-hk", "zh-cn"],
                            "description": "Response language: en (default), zh-hk (Traditional Chinese), zh-cn (Simplified Chinese)."
                        }
                    }
                }
            }
        ]
    })
}

/// Language requested by tool arguments.
pub fn tool_lang(args: &Value) -> Lang {
    args.get("lang")
        .and_then(Value::as_str)
        .and_then(Lang::parse)
        .unwrap_or_default()
}

/// Handle one parsed JSON-RPC message.
pub fn dispatch(request: &Value) -> Action {
    let id = request.get("id").cloned();

    if !request.is_object() {
        return Action::Reply(Some(error_response(
            None,
            INVALID_REQUEST,
            "invalid request: expected a JSON object",
        )));
    }
    let Some(method) = request.get("method").and_then(Value::as_str) else {
        return Action::Reply(Some(error_response(
            id,
            INVALID_REQUEST,
            "invalid request: missing method",
        )));
    };
    if method.starts_with("notifications/") {
        return Action::Reply(None);
    }

    match method {
        "initialize" => Action::Reply(Some(success(
            id.unwrap_or(Value::Null),
            initialize_result(request.get("params")),
        ))),
        "ping" => Action::Reply(Some(success(id.unwrap_or(Value::Null), json!({})))),
        "tools/list" => Action::Reply(Some(success(id.unwrap_or(Value::Null), tools_list()))),
        "tools/call" => {
            let Some(id) = id else {
                return Action::Reply(Some(error_response(
                    None,
                    INVALID_REQUEST,
                    "invalid request: tools/call needs an id",
                )));
            };
            let params = request.get("params");
            let Some(name) = params.and_then(|p| p.get("name")).and_then(Value::as_str) else {
                return Action::Reply(Some(error_response(
                    Some(id),
                    INVALID_PARAMS,
                    "invalid params: missing tool name",
                )));
            };
            let args = params
                .and_then(|p| p.get("arguments"))
                .cloned()
                .unwrap_or_else(|| json!({}));
            Action::CallTool {
                id,
                name: name.to_string(),
                args,
            }
        }
        other => Action::Reply(Some(error_response(
            id,
            METHOD_NOT_FOUND,
            &format!("method not found: {other}"),
        ))),
    }
}

/// Build the JSON-RPC response for a `tools/call`.
pub fn call_tool(id: Value, name: &str, args: &Value, snapshot: Option<&Snapshot>) -> Value {
    let text_result = |text: String, is_error: bool| {
        let mut result = json!({
            "content": [{ "type": "text", "text": text }]
        });
        if is_error {
            result["isError"] = json!(true);
        }
        success(id.clone(), result)
    };

    match name {
        "get_weather" => {
            let Some(snapshot) = snapshot else {
                return text_result("Weather data is not available right now.".to_string(), true);
            };
            let lang = tool_lang(args);
            let unit = Unit::parse(args.get("unit").and_then(Value::as_str));
            let weather = to_bonjourr(snapshot, lang, unit);
            match serde_json::to_string(&weather) {
                Ok(text) => text_result(text, false),
                Err(e) => error_response(Some(id), INTERNAL_ERROR, &format!("encode failed: {e}")),
            }
        }
        "get_weather_details" => {
            let Some(snapshot) = snapshot else {
                return text_result("Weather data is not available right now.".to_string(), true);
            };
            match serde_json::to_string(snapshot) {
                Ok(text) => text_result(text, false),
                Err(e) => error_response(Some(id), INTERNAL_ERROR, &format!("encode failed: {e}")),
            }
        }
        other => error_response(Some(id), INVALID_PARAMS, &format!("unknown tool: {other}")),
    }
}
