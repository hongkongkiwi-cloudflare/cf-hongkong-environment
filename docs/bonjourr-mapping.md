# HKO to Bonjourr mapping review

This review covers every HKO field and weather icon we can map into the
Bonjourr weather API "simple" format, and the limits of that format. It is
based on the Bonjourr contract
([WEATHER.md](https://github.com/victrme/bonjourr-apis/blob/main/docs/WEATHER.md)),
the Bonjourr client source (`src/scripts/features/weather/*`, `weather-sprites.svg`),
and the HKO Open Data API documentation (feed `rhrread`, `fnd`, `flw`,
`warnsum`, `warningInfo`, `swt`).

## What Bonjourr actually uses

Bonjourr's client keeps only these fields from the response:

| Field | Use in Bonjourr |
| --- | --- |
| `now.icon` | Class name `weather-{day|night}-{icon}` in a fixed SVG sprite |
| `now.temp` | Main temperature |
| `now.feels` | "feels like" temperature |
| `now.description` | Text after the icon, before the temperature; Bonjourr adds `. ` (or `。` for CJK) itself |
| `sun.rise`, `sun.set` | Day/night icon selection and sun progress |
| `daily[0].high`, `daily[1].high`, `daily[].time` | "with a high of X today/tomorrow" |
| `meta.url` | Link target when the "more info" link uses the custom provider |
| `geo` | Stored as approximation, not shown |

Fields Bonjourr ignores: `daily[].low` (kept for contract compliance),
`meta.provider`, `meta.lang`, and any extra fields. There is no warning,
alert, humidity, wind, UV, rainfall, or per-day icon field in the simple
format. **Warnings must go into `now.description` to be visible.**

## Icons

Bonjourr's sprite has 19 symbols: `day` and `night` for nine conditions
(`clearsky`, `fewclouds`, `brokenclouds`, `overcastclouds`, `lightrain`,
`rain`, `thunderstorm`, `snow`, `mist`), and `day-sunnyrain` only. There is
**no `night-sunnyrain`**, and Bonjourr selects day/night itself from the
client's local sunrise/sunset. So `sunnyrain` would show a blank icon after
sunset. We avoid it and map HKO "sun with showers" to `lightrain`.

New icons cannot be added through this API: the client only loads its own
sprite ids. Generating images would not change what Bonjourr displays. The
table below covers all HKO icon codes (50–93) with the closest Bonjourr
condition.

| HKO | Caption | Bonjourr | Note |
| --- | --- | --- | --- |
| 50 | Sunny | `clearsky` | |
| 51 | Sunny Periods | `fewclouds` | |
| 52 | Sunny Intervals | `fewclouds` | |
| 53 | Sunny Periods with A Few Showers | `lightrain` | `sunnyrain` has no night sprite |
| 54 | Sunny Intervals with Showers | `lightrain` | same |
| 60 | Cloudy | `brokenclouds` | |
| 61 | Overcast | `overcastclouds` | |
| 62 | Light Rain | `lightrain` | |
| 63 | Rain | `rain` | |
| 64 | Heavy Rain | `rain` | Bonjourr has one rain level |
| 65 | Thunderstorms | `thunderstorm` | |
| 70–75 | Fine (night-time, lunar calendar variants) | `clearsky` | night-only HKO variants, same condition |
| 76 | Mainly Cloudy (night-time) | `brokenclouds` | |
| 77 | Mainly Fine (night-time) | `fewclouds` | |
| 80 | Windy | `brokenclouds` | no wind icon; sky condition unknown |
| 81 | Dry | `fewclouds` | no dry icon |
| 82 | Humid | `mist` | no humidity icon |
| 83 | Fog | `mist` | |
| 84 | Mist | `mist` | |
| 85 | Haze | `mist` | |
| 90 | Hot | `clearsky` | |
| 91 | Warm | `clearsky` | |
| 92 | Cool | `clearsky` | |
| 93 | Cold | `clearsky` | |
| other | (unknown) | `fewclouds` | safe fallback |

HKO 90–93 and 80–82 are condition modifiers, not sky conditions. Bonjourr has
no matching sprite, so the sky icon stays simple. The localised HKO caption
(and warning text) still tells the user about heat, cold, wind, or dryness.

## Warnings

HKO `warnsum` lists active warnings. Each entry has `name`, `code`, optional
`type` (colour or signal text), `actionCode`, and times. `CANCEL` entries are
dropped because the warning is no longer in force. The full list is kept in
the canonical snapshot and shown by `get_weather_details`.

| Family | Codes | Shown in description as |
| --- | --- | --- |
| `WTCSGNL` | `TC1`, `TC3`, `TC8NE/SE/NW/SW`, `TC9`, `TC10`, `CANCEL` | `type`, e.g. `Strong Wind Signal No. 3` |
| `WRAIN` | `WRAINA`, `WRAINR`, `WRAINB` | `{type} {name}`, e.g. `Red Rainstorm Warning Signal` (`紅色暴雨警告信號` in TC) |
| `WTS` | `WTS` | `name`, e.g. `Thunderstorm Warning` |
| `WFNTSA` | `WFNTSA` | `name` |
| `WL` | `WL` | `name` |
| `WMSGNL` | `WMSGNL` | `name` |
| `WFIRE` | `WFIREY`, `WFIRER` | `{type} {name}`, e.g. `Red Fire Danger Warning` |
| `WHOT` | `WHOT` | `name` |
| `WCOLD` | `WCOLD` | `name` |
| `WFROST` | `WFROST` | `name` |
| `WTMW` | `WTMW` | `name` |
| other | any | `type`, else `name`, else `code` |

Order in the description follows severity: `WTCSGNL`, `WRAIN`, `WTS`,
`WFNTSA`, `WL`, `WMSGNL`, `WFIRE`, `WHOT`, `WCOLD`, `WFROST`, `WTMW`, then
unknown families. That keeps the most urgent signal first when space is
short.

`warnsum` names and types are already localised by HKO for `en`, `tc`, and
`sc`, so the description needs no translation table. `warningInfo` (long
statement text) is not fetched: it duplicates `warnsum` plus advice text that
does not fit a one-line description. `swt` (Special Weather Tips) is fetched
and stored in the snapshot for MCP details, but not added to the description
because the tips are long paragraphs.

## Description formatting

Bonjourr capitalises the first character and adds `. ` (or `。`) after the
description. So our string ends without punctuation.

- No warnings: `{HKO icon caption}` — e.g. `Cloudy`.
- English: `{caption}. {warning 1}, {warning 2} in force` — e.g.
  `Cloudy. Strong Wind Signal No. 3, Red Rainstorm Warning Signal, Thunderstorm Warning in force`
- Traditional and Simplified Chinese: `{caption}，{warning 1}、{warning 2}生效` —
  e.g. `多雲，紅色暴雨警告信號、強烈季候風信號生效`

The warning text is appended to the caption, not substituted for it, so the
current sky condition is always shown. The description comes from the
snapshot's current icon, so a transient HKO icon/warning mismatch lasts at
most one cache refresh (10 minutes).

## Temperatures and feels-like

| Output | Source | Rule |
| --- | --- | --- |
| `now.temp` | `rhrread.temperature` at Hong Kong Observatory | Rounded to integer; converted for `unit=F` |
| `now.feels` | `temp` + `rhrread.humidity` | Australian BOM apparent temperature when temp ≥ 27 °C and humidity is known; otherwise equals `temp` |
| `daily[].high/low` | `fnd.forecastMaxtemp/Mintemp` | Rounded; first 5 days |

`rhrread` has no wind speed, so wind chill and the full apparent temperature
formula are not possible. Below 27 °C, humidity alone has little effect, so
returning air temperature is a fair approximation.

## Sun

`sun.rise` and `sun.set` are `[hour, minute]` pairs in Hong Kong local time,
computed from the snapshot time and HKO coordinates (22.302, 114.174) with the
standard sunrise equation. Bonjourr treats the values as local time, which
matches Hong Kong viewers.

## Time, geo, and meta

| Output | Value |
| --- | --- |
| `meta.provider` | `hko` |
| `meta.url` | `https://www.hko.gov.hk/{en,tc,sc}/index.html` (HKO home page in the response language) |
| `meta.lang` | `en`, `zh-hk`, `zh-cn` |
| `geo` | `22.302, 114.174`, city `Hong Kong` / `香港`, country `HK` |
| `daily[].time` | Forecast date at noon Hong Kong time, `YYYY-MM-DDT04:00:00.000Z` |

## HKO data with no Bonjourr field

These are kept in the canonical snapshot (and exposed by
`get_weather_details`), but the simple format has nowhere to put them:

- 9-day forecast text, per-day icons, wind, probability of significant rain
  (`PSR`), max/min relative humidity
- Local weather forecast text (`flw`: forecast period, description, outlook)
- District temperatures and rainfall, maximum rainfall in the last hour
- UV index, fire danger details, tropical cyclone position message
- Warning issue/update/expiry times and full `warningInfo` statements
- Special Weather Tips (`swt`)

Adding fields to `daily` would be ignored by Bonjourr, so they are left out
of the Bonjourr response.
