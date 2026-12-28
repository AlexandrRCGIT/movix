use movex_shared::{StreamKind, StreamSource};
use reqwest::Client;
use serde::Deserialize;
use std::collections::HashMap;

const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Deserialize)]
struct UrlParams {
    d: String,
    d_sign: String,
    pd: String,
    pd_sign: String,
    #[serde(default)]
    #[serde(rename = "ref")]
    ref_val: String,
    ref_sign: String,
}

#[derive(Debug, Deserialize)]
struct FtorResponse {
    #[serde(default)]
    links: HashMap<String, Vec<FtorLink>>,
}

#[derive(Debug, Deserialize)]
struct FtorLink {
    src: String,
}

/// Extract direct HLS (.m3u8) stream sources from a Kodik iframe embed URL.
/// Example embed URL: `https://kodikplayer.com/serial/37172/.../720p`
pub async fn extract_m3u8_sources(
    client: &Client,
    embed_url: &str,
) -> Result<Vec<StreamSource>, String> {
    let url = if embed_url.starts_with("//") {
        format!("https:{embed_url}")
    } else {
        embed_url.to_string()
    };

    let parsed = reqwest::Url::parse(&url).map_err(|e| format!("Invalid embed URL: {e}"))?;
    let host = parsed
        .host_str()
        .ok_or_else(|| "Embed URL has no host".to_string())?
        .to_string();
    let origin = format!("{}://{}", parsed.scheme(), host);

    let html = client
        .get(&url)
        .header("User-Agent", USER_AGENT)
        .send()
        .await
        .map_err(|e| format!("Failed to fetch Kodik embed page: {e}"))?
        .text()
        .await
        .map_err(|e| e.to_string())?;

    if html.contains("Видео запрещено к просмотру в данной стране")
    {
        return Err("kodik_region".into());
    }

    let url_params_json = extract_between(&html, "urlParams = '", "'")
        .ok_or_else(|| "urlParams not found in Kodik HTML".to_string())?;
    let up: UrlParams = serde_json::from_str(url_params_json)
        .map_err(|e| format!("Failed to parse urlParams JSON: {e}"))?;

    let v_type = extract_between(&html, "vInfo.type = '", "'")
        .ok_or_else(|| "vInfo.type not found in Kodik HTML".to_string())?;
    let v_hash = extract_between(&html, "vInfo.hash = '", "'")
        .ok_or_else(|| "vInfo.hash not found in Kodik HTML".to_string())?;
    let v_id = extract_between(&html, "vInfo.id = '", "'")
        .ok_or_else(|| "vInfo.id not found in Kodik HTML".to_string())?;

    // Try to detect Caesar shift dynamically from player_single JS; fallback to 18.
    let shift = detect_shift(client, &origin, &html).await.unwrap_or(18);

    let form = [
        ("d", up.d.as_str()),
        ("d_sign", up.d_sign.as_str()),
        ("pd", up.pd.as_str()),
        ("pd_sign", up.pd_sign.as_str()),
        ("ref", up.ref_val.as_str()),
        ("ref_sign", up.ref_sign.as_str()),
        ("bad_user", "true"),
        ("cdn_is_working", "true"),
        ("type", v_type),
        ("hash", v_hash),
        ("id", v_id),
        ("info", "{}"),
    ];

    let ftor_url = format!("{origin}/ftor");
    let resp: FtorResponse = client
        .post(&ftor_url)
        .header("User-Agent", USER_AGENT)
        .header("Referer", &url)
        .header("Origin", &origin)
        .header("X-Requested-With", "XMLHttpRequest")
        .form(&form)
        .send()
        .await
        .map_err(|e| format!("Failed to request /ftor: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Failed to parse /ftor JSON: {e}"))?;

    let mut entries: Vec<(u32, StreamSource)> = Vec::new();
    for (quality, links) in resp.links {
        if let Some(first) = links.first() {
            let decoded = if first.src.starts_with("//") || first.src.starts_with("http") {
                first.src.clone()
            } else {
                decode_kodik_link(&first.src, shift)?
            };
            let final_url = if decoded.starts_with("//") {
                format!("https:{decoded}")
            } else {
                decoded
            };
            let q_num = quality.parse::<u32>().unwrap_or(0);
            entries.push((
                q_num,
                StreamSource {
                    kind: StreamKind::Hls,
                    quality: format!("{quality}p"),
                    url: final_url,
                    label: Some(format!("Kodik HLS {quality}p")),
                },
            ));
        }
    }

    entries.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(entries.into_iter().map(|(_, s)| s).collect())
}

async fn detect_shift(client: &Client, origin: &str, html: &str) -> Option<u8> {
    let marker = "assets/js/app.player_single.";
    let start = html.find(marker)?;
    let rest = &html[start..];
    let end = rest.find('"')?;
    let js_path = &rest[..end];
    let js_url = format!("{origin}/{js_path}");

    let js = client
        .get(js_url)
        .header("User-Agent", USER_AGENT)
        .send()
        .await
        .ok()?
        .text()
        .await
        .ok()?;

    let key = "charCodeAt(0)+";
    let key_spaced = "charCodeAt(0) + ";
    let after = if let Some(pos) = js.find(key_spaced) {
        &js[pos + key_spaced.len()..]
    } else if let Some(pos) = js.find(key) {
        &js[pos + key.len()..]
    } else {
        return None;
    };

    let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u8>().ok().map(|s| s % 26)
}

fn extract_between<'a>(text: &'a str, prefix: &str, suffix: &str) -> Option<&'a str> {
    let start = text.find(prefix)? + prefix.len();
    let rest = &text[start..];
    let end = rest.find(suffix)?;
    Some(&rest[..end])
}

fn decode_kodik_link(encoded: &str, shift: u8) -> Result<String, String> {
    let shifted: String = encoded
        .chars()
        .map(|c| match c {
            'a'..='z' => (((c as u8 - b'a' + shift) % 26) + b'a') as char,
            'A'..='Z' => (((c as u8 - b'A' + shift) % 26) + b'A') as char,
            _ => c,
        })
        .collect();

    let bytes = base64_decode_relaxed(&shifted)?;
    String::from_utf8(bytes).map_err(|e| format!("Decoded Kodik link is not UTF-8: {e}"))
}

fn base64_decode_relaxed(input: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits: u32 = 0;

    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => (b - b'A') as u32,
            b'a'..=b'z' => (b - b'a' + 26) as u32,
            b'0'..=b'9' => (b - b'0' + 52) as u32,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => return Err(format!("Invalid base64 byte: {b}")),
        };
        buf = (buf << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }

    Ok(out)
}
