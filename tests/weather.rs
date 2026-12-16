use hk_weather_api::auth::{constant_time_eq, is_authorized};
use hk_weather_api::bonjourr::{description, icon_name, to_bonjourr, BonjourrWeather, Unit};
use hk_weather_api::hko::{build_snapshot, feed_url, parse_forecast};
use hk_weather_api::mcp::{self, Action};
use hk_weather_api::model::Lang;
use hk_weather_api::sun::{hk_sun_times, sun_times};
use serde_json::{json, Value};

const RHRREAD_EN: &str = include_str!("fixtures/rhrread_en.json");
const RHRREAD_TC: &str = include_str!("fixtures/rhrread_tc.json");
const FND_EN: &str = include_str!("fixtures/fnd_en.json");
const FLW_EN: &str = include_str!("fixtures/flw_en.json");
const WARNSUM_EN: &str = include_str!("fixtures/warnsum_en.json");
const WARNSUM_TC: &str = include_str!("fixtures/warnsum_tc.json");
const SWT_EN: &str = include_str!("fixtures/swt_en.json");

fn value(raw: &str) -> Value {
    serde_json::from_str(raw).expect("fixture is valid JSON")
}

// 2026-12-17T04:00:00Z = noon in Hong Kong
const NOON_HKT_DEC17: i64 = 1_797_480_000;
// 2026-06-21T04:00:00Z = noon in Hong Kong
const NOON_HKT_JUN21: i64 = 1_782_014_400;

fn snapshot_en() -> hk_weather_api::model::Snapshot {
    let rhr = value(RHRREAD_EN);
    let fnd = value(FND_EN);
    let flw = value(FLW_EN);
    build_snapshot(NOON_HKT_DEC17, Lang::En, &rhr, &fnd, Some(&flw), None, None)
        .expect("snapshot builds")
}

fn snapshot_with_warnings() -> hk_weather_api::model::Snapshot {
    let rhr = value(RHRREAD_EN);
    let fnd = value(FND_EN);
    let flw = value(FLW_EN);
    let warnsum = value(WARNSUM_EN);
    let swt = value(SWT_EN);
    build_snapshot(
        NOON_HKT_DEC17,
        Lang::En,
        &rhr,
        &fnd,
        Some(&flw),
        Some(&warnsum),
        Some(&swt),
    )
    .expect("snapshot builds")
}

#[test]
fn feed_urls_use_language() {
    assert_eq!(
        feed_url("rhrread", Lang::Tc),
        "https://data.weather.gov.hk/weatherAPI/opendata/weather.php?dataType=rhrread&lang=tc"
    );
    assert_eq!(
        feed_url("fnd", Lang::En),
        "https://data.weather.gov.hk/weatherAPI/opendata/weather.php?dataType=fnd&lang=en"
    );
}

#[test]
fn parses_current_readings() {
    let snapshot = snapshot_en();
    assert_eq!(snapshot.current.temp_c, 20.0);
    assert_eq!(snapshot.current.humidity, Some(75.0));
    assert_eq!(snapshot.current.icon, 60);
    assert_eq!(snapshot.current.description, "Cloudy");
    assert_eq!(snapshot.current.rainfall_max_mm, Some(0.0));
    assert_eq!(snapshot.current.updated_at, "2026-12-17T00:02:00+08:00");
}

#[test]
fn parses_traditional_chinese_station_name() {
    let rhr = value(RHRREAD_TC);
    let current = hk_weather_api::hko::parse_current(&rhr, Lang::Tc).expect("current parses");
    assert_eq!(current.temp_c, 20.0);
    assert_eq!(current.humidity, Some(75.0));
    assert_eq!(current.description, "多雲");
}

#[test]
fn parses_nine_day_forecast() {
    let fnd = value(FND_EN);
    let forecast = parse_forecast(&fnd, Lang::En).expect("forecast parses");
    assert_eq!(forecast[0].date, "20261217");
    assert_eq!(forecast[0].icon, 62);
    assert_eq!(forecast[0].description, "Light Rain");
    assert_eq!(forecast[0].max_c, 20.0);
    assert_eq!(forecast[0].min_c, 17.0);
    assert!(!forecast[0].weather.is_empty());
    assert!(forecast.len() >= 5);
}

#[test]
fn rejects_broken_feeds() {
    assert!(parse_forecast(&json!({}), Lang::En).is_err());
    assert!(hk_weather_api::hko::parse_current(
        &json!({ "temperature": { "data": [] } }),
        Lang::En
    )
    .is_err());
}

#[test]
fn parses_local_forecast() {
    let snapshot = snapshot_en();
    let local = snapshot.local_forecast.expect("flw present");
    assert!(local.period.starts_with("Weather forecast for Hong Kong"));
    assert!(!local.description.is_empty());
    assert!(!local.outlook.is_empty());
}

#[test]
fn builds_bonjourr_simple_format() {
    let snapshot = snapshot_en();
    let weather = to_bonjourr(&snapshot, Lang::En, Unit::Celsius);

    assert_eq!(weather.meta.provider, "hko");
    assert_eq!(weather.meta.lang, "en");
    assert_eq!(weather.meta.url, "https://www.hko.gov.hk/en/index.html");
    let tc = to_bonjourr(&snapshot, Lang::Tc, Unit::Celsius);
    assert_eq!(tc.meta.url, "https://www.hko.gov.hk/tc/index.html");
    let sc = to_bonjourr(&snapshot, Lang::Sc, Unit::Celsius);
    assert_eq!(sc.meta.url, "https://www.hko.gov.hk/sc/index.html");
    assert_eq!(weather.geo.city, "Hong Kong");
    assert_eq!(weather.geo.country, "HK");
    assert_eq!(weather.geo.lat, 22.302);
    assert_eq!(weather.geo.lon, 114.174);

    assert_eq!(weather.now.icon, "brokenclouds");
    assert_eq!(weather.now.temp, 20);
    assert_eq!(weather.now.feels, 20);
    assert_eq!(weather.now.description, "Cloudy");
    assert_eq!(weather.now.icon, icon_name(snapshot.current.icon));

    assert_eq!(weather.daily.len(), 5);
    assert_eq!(weather.daily[0].time, "2026-12-17T04:00:00.000Z");
    assert_eq!(weather.daily[0].high, 20);
    assert_eq!(weather.daily[0].low, 17);

    // Serialized keys match the Bonjourr contract.
    let encoded = serde_json::to_value(&weather).unwrap();
    let keys: Vec<&str> = encoded
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    for key in ["meta", "geo", "now", "sun", "daily"] {
        assert!(keys.contains(&key), "missing {key}");
    }
    let round: BonjourrWeather = serde_json::from_value(encoded).unwrap();
    assert_eq!(round, weather);
}

#[test]
fn converts_to_fahrenheit() {
    let snapshot = snapshot_en();
    let weather = to_bonjourr(&snapshot, Lang::En, Unit::Fahrenheit);
    assert_eq!(weather.now.temp, 68);
    assert_eq!(weather.daily[0].high, 68);
    assert_eq!(weather.daily[0].low, 63);
}

#[test]
fn hot_humid_feels_warmer() {
    let mut snapshot = snapshot_en();
    snapshot.current.temp_c = 31.0;
    snapshot.current.humidity = Some(85.0);
    let weather = to_bonjourr(&snapshot, Lang::En, Unit::Celsius);
    assert!(weather.now.feels > weather.now.temp);
}

#[test]
fn maps_hko_icons() {
    assert_eq!(icon_name(50), "clearsky");
    assert_eq!(icon_name(51), "fewclouds");
    assert_eq!(icon_name(53), "lightrain");
    assert_eq!(icon_name(54), "lightrain");
    assert_eq!(icon_name(70), "clearsky");
    assert_eq!(icon_name(76), "brokenclouds");
    assert_eq!(icon_name(77), "fewclouds");
    assert_eq!(icon_name(80), "brokenclouds");
    assert_eq!(icon_name(81), "fewclouds");
    assert_eq!(icon_name(83), "mist");
    assert_eq!(icon_name(85), "mist");
    assert_eq!(icon_name(60), "brokenclouds");
    assert_eq!(icon_name(61), "overcastclouds");
    assert_eq!(icon_name(62), "lightrain");
    assert_eq!(icon_name(63), "rain");
    assert_eq!(icon_name(64), "rain");
    assert_eq!(icon_name(65), "thunderstorm");
    assert_eq!(icon_name(84), "mist");
    assert_eq!(icon_name(93), "clearsky");
    assert_eq!(icon_name(999), "fewclouds");
}

#[test]
fn parses_active_warnings_and_drops_cancelled() {
    let snapshot = snapshot_with_warnings();
    let families: Vec<&str> = snapshot
        .warnings
        .iter()
        .map(|w| w.family.as_str())
        .collect();
    assert_eq!(families, vec!["WRAIN", "WTCSGNL", "WTS"]);

    let rain = &snapshot.warnings[0];
    assert_eq!(rain.code, "WRAINR");
    assert_eq!(rain.kind.as_deref(), Some("Red"));
    assert_eq!(rain.action_code, "ISSUE");

    assert!(hk_weather_api::hko::parse_warnings(&json!({})).is_empty());
    assert!(hk_weather_api::hko::parse_warnings(&json!([])).is_empty());
    assert!(hk_weather_api::hko::parse_warnings(&json!({
        "WTS": { "name": "Thunderstorm Warning", "code": "WTS", "actionCode": "CANCEL" }
    }))
    .is_empty());
}

#[test]
fn parses_special_weather_tips() {
    let snapshot = snapshot_with_warnings();
    assert_eq!(snapshot.special_tips.len(), 1);
    assert!(snapshot.special_tips[0]
        .desc
        .contains("Tropical Cyclone Warning Signal Number 8"));
}

#[test]
fn description_appends_warnings_in_priority_order() {
    let snapshot = snapshot_with_warnings();
    assert_eq!(
        description(&snapshot, Lang::En),
        "Cloudy. Strong Wind Signal No. 3, Red Rainstorm Warning Signal, Thunderstorm Warning in force"
    );
    let weather = to_bonjourr(&snapshot, Lang::En, Unit::Celsius);
    assert_eq!(weather.now.description, description(&snapshot, Lang::En));
    assert!(!weather.now.description.ends_with('.'));
}

#[test]
fn description_uses_localized_warning_text() {
    let mut snapshot = snapshot_en();
    snapshot.current.description = "多雲".to_string();
    snapshot.warnings = hk_weather_api::hko::parse_warnings(&value(WARNSUM_TC));
    assert_eq!(
        description(&snapshot, Lang::Tc),
        "多雲，紅色暴雨警告信號、強烈季候風信號生效"
    );
}

#[test]
fn description_keeps_hko_caption_without_warnings() {
    let snapshot = snapshot_en();
    assert_eq!(description(&snapshot, Lang::En), "Cloudy");
}

#[test]
fn parses_units_and_langs() {
    assert_eq!(Unit::parse(Some("f")), Unit::Fahrenheit);
    assert_eq!(Unit::parse(Some("C")), Unit::Celsius);
    assert_eq!(Unit::parse(None), Unit::Celsius);
    assert_eq!(Lang::parse("zh-HK"), Some(Lang::Tc));
    assert_eq!(Lang::parse("zh-cn"), Some(Lang::Sc));
    assert_eq!(Lang::parse("fr"), None);
}

#[test]
fn sunrise_and_sunset_for_hong_kong() {
    let winter = hk_sun_times(NOON_HKT_DEC17);
    let [rh, rm] = winter.rise;
    let [sh, sm] = winter.set;
    assert_eq!(rh, 6);
    assert!((50..=59).contains(&rm), "winter sunrise minute {rm}");
    assert_eq!(sh, 17);
    assert!((35..=50).contains(&sm), "winter sunset minute {sm}");

    let summer = hk_sun_times(NOON_HKT_JUN21);
    let [rh, rm] = summer.rise;
    let [sh, sm] = summer.set;
    assert_eq!(rh, 5);
    assert!((35..=50).contains(&rm), "summer sunrise minute {rm}");
    assert_eq!(sh, 19);
    assert!((5..=20).contains(&sm), "summer sunset minute {sm}");
}

#[test]
fn sun_times_for_other_longitude() {
    // Paris (UTC+1 in winter), lat 48.85, lon 2.35
    let times = sun_times(1_797_480_000, 48.853, 2.348, 3600);
    assert_eq!(times.rise[0], 8);
    assert_eq!(times.set[0], 16);
}

#[test]
fn api_key_check() {
    assert!(constant_time_eq(b"secret", b"secret"));
    assert!(!constant_time_eq(b"secret", b"secreX"));
    assert!(!constant_time_eq(b"secret", b"short"));

    assert!(is_authorized(Some("Bearer abc123"), "abc123"));
    assert!(!is_authorized(Some("Bearer abc123"), "other"));
    assert!(!is_authorized(Some("Basic abc123"), "abc123"));
    assert!(!is_authorized(None, "abc123"));
    assert!(!is_authorized(Some("Bearer "), ""));
    assert!(!is_authorized(Some("Bearer anything"), ""));
}

#[test]
fn mcp_handshake_and_tools() {
    let init = mcp::dispatch(&json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"} }
    }));
    match init {
        Action::Reply(Some(response)) => {
            assert_eq!(response["id"], 1);
            assert_eq!(response["result"]["protocolVersion"], "2025-06-18");
            assert_eq!(response["result"]["serverInfo"]["name"], "hk-weather-api");
            assert_eq!(response["result"]["capabilities"]["tools"], json!({}));
        }
        other => panic!("unexpected action: {other:?}"),
    }

    match mcp::dispatch(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })) {
        Action::Reply(None) => {}
        other => panic!("notification should have no reply: {other:?}"),
    }

    match mcp::dispatch(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" })) {
        Action::Reply(Some(response)) => {
            let tools = response["result"]["tools"].as_array().unwrap();
            let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
            assert_eq!(names, vec!["get_weather", "get_weather_details"]);
            for tool in tools {
                assert_eq!(tool["inputSchema"]["type"], "object");
            }
        }
        other => panic!("unexpected action: {other:?}"),
    }

    match mcp::dispatch(&json!({ "jsonrpc": "2.0", "id": 3, "method": "ping" })) {
        Action::Reply(Some(response)) => assert_eq!(response["result"], json!({})),
        other => panic!("unexpected action: {other:?}"),
    }

    match mcp::dispatch(&json!({ "jsonrpc": "2.0", "id": 4, "method": "nope" })) {
        Action::Reply(Some(response)) => assert_eq!(response["error"]["code"], -32601),
        other => panic!("unexpected action: {other:?}"),
    }
}

#[test]
fn mcp_get_weather_tool_returns_bonjourr_json() {
    let snapshot = snapshot_en();
    let Action::CallTool { id, name, args } = mcp::dispatch(&json!({
        "jsonrpc": "2.0", "id": 5, "method": "tools/call",
        "params": { "name": "get_weather", "arguments": { "lang": "en", "unit": "C" } }
    })) else {
        panic!("expected CallTool");
    };
    assert_eq!(name, "get_weather");
    assert_eq!(id, 5);

    let response = mcp::call_tool(id, &name, &args, Some(&snapshot));
    assert_eq!(response["id"], 5);
    let text = response["result"]["content"][0]["text"].as_str().unwrap();
    let weather: BonjourrWeather = serde_json::from_str(text).unwrap();
    assert_eq!(weather.now.temp, 20);
    assert_eq!(weather.meta.provider, "hko");
    assert!(response["result"].get("isError").is_none());
}

#[test]
fn mcp_details_and_error_paths() {
    let snapshot = snapshot_en();
    let response = mcp::call_tool(json!(6), "get_weather_details", &json!({}), Some(&snapshot));
    let text = response["result"]["content"][0]["text"].as_str().unwrap();
    let details: Value = serde_json::from_str(text).unwrap();
    assert_eq!(details["current"]["temp_c"], 20.0);
    assert_eq!(details["forecast"].as_array().unwrap().len(), 9);

    // No data: tool error, not a protocol error.
    let missing = mcp::call_tool(json!(7), "get_weather", &json!({}), None);
    assert_eq!(missing["result"]["isError"], true);

    // Unknown tool: JSON-RPC error.
    let unknown = mcp::call_tool(json!(8), "nope", &json!({}), Some(&snapshot));
    assert_eq!(unknown["error"]["code"], -32602);
}
