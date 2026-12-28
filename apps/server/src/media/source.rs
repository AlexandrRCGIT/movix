use anyhow::{bail, ensure, Result};
use image::{imageops::FilterType, DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use reqwest::{
    dns::{Addrs, Name, Resolve, Resolving},
    header::{CONTENT_TYPE, LOCATION},
    Client, Url,
};
use std::{io::Cursor, net::IpAddr, sync::Arc, time::Duration};

const MAX_BYTES: usize = 12 * 1024 * 1024;
const MAX_SIDE: u32 = 8192;
const MAX_PIXELS: u64 = 20_000_000;
pub(super) const HOSTS: &str = "i.kodikres.com,cloud2.solodcdn.com,aniliberty.top,anilibria.top,anilibria.tv,shikimori.io,shikimori.one,shikimori.me,st.kp.yandex.net,avatars.mds.yandex.net";

pub(super) fn allowed(url: &Url, hosts: &str) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.as_str().len() <= 4096
        && url.domain().is_some_and(|host| {
            hosts
                .split(',')
                .any(|allowed| host.eq_ignore_ascii_case(allowed.trim()))
        })
}

fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => !matches!(
            v4.octets(),
            [0 | 10 | 127 | 224..=255, ..]
                | [100, 64..=127, ..]
                | [169, 254, ..]
                | [172, 16..=31, ..]
                | [192, 0, 0 | 2, _]
                | [192, 88, 99, _]
                | [192, 168, ..]
                | [198, 18 | 19, ..]
                | [198, 51, 100, _]
                | [203, 0, 113, _]
                | [168, 63, 129, 16]
        ),
        IpAddr::V6(v6) => {
            let [first, second, ..] = v6.segments();
            (0x2000..0x4000).contains(&first)
                && !(first == 0x2001 && (second <= 0x1ff || second == 0xdb8))
                && first != 0x2002
                && !(first == 0x3fff && second < 0x1000)
        }
    }
}

// Filter the actual connector's resolution so a DNS change cannot bypass validation.
struct PublicDns;

impl Resolve for PublicDns {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let addresses: Vec<_> = tokio::net::lookup_host((name.as_str(), 443))
                .await?
                .collect();
            if addresses.is_empty() || addresses.iter().any(|addr| !public_ip(addr.ip())) {
                return Err("denied image destination".into());
            }
            Ok(Box::new(addresses.into_iter()) as Addrs)
        })
    }
}

pub(super) fn client() -> Result<Client> {
    Ok(Client::builder()
        .no_proxy()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .dns_resolver(Arc::new(PublicDns))
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(15))
        .build()?)
}

fn allowed_redirect(from: &Url, to: &Url, hosts: &str) -> bool {
    if allowed(to, hosts) {
        return true;
    }
    // Kodik's CDN selects a different edge for each screenshot.
    from.domain() == Some("cloud2.solodcdn.com")
        && allowed(from, hosts)
        && to.domain().is_some_and(|host| {
            host.split_once('.').is_some_and(|(edge, parent)| {
                !edge.is_empty() && parent == "cloud2.solodcdn.com" && allowed(to, host)
            })
        })
}

pub(super) async fn download(client: &Client, hosts: &str, source: &str) -> Result<Vec<u8>> {
    let mut url = Url::parse(source)?;
    ensure!(allowed(&url, hosts), "image host denied");
    for _ in 0..=3 {
        let response = client.get(url.clone()).send().await?;
        if response.status().is_redirection() {
            let location = response
                .headers()
                .get(LOCATION)
                .ok_or_else(|| anyhow::anyhow!("missing location"))?;
            let next = url.join(location.to_str()?)?;
            ensure!(
                allowed_redirect(&url, &next, hosts),
                "image redirect denied"
            );
            url = next;
            continue;
        }
        return read_body(response).await;
    }
    bail!("image redirect limit")
}

async fn read_body(mut response: reqwest::Response) -> Result<Vec<u8>> {
    ensure!(response.status() == 200, "image request failed");
    let mime = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let format = match mime.as_str() {
        "image/jpeg" => ImageFormat::Jpeg,
        "image/png" => ImageFormat::Png,
        "image/webp" => ImageFormat::WebP,
        _ => bail!("unsupported image type"),
    };
    ensure!(
        response.content_length().unwrap_or(0) <= MAX_BYTES as u64,
        "large image"
    );
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(data.len() + chunk.len() <= MAX_BYTES, "large image");
        data.extend_from_slice(&chunk);
    }
    ensure!(image::guess_format(&data)? == format, "image type mismatch");
    Ok(data)
}

pub(super) fn decode(data: &[u8]) -> Result<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(data)).with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let decoder = reader.into_decoder()?;
    let (width, height) = decoder.dimensions();
    ensure!(
        width > 0 && height > 0 && u64::from(width) * u64::from(height) <= MAX_PIXELS,
        "invalid dimensions"
    );
    Ok(DynamicImage::from_decoder(decoder)?)
}

pub(super) fn webp(image: &DynamicImage, width: u32) -> Result<Vec<u8>> {
    let mut output = Cursor::new(Vec::new());
    if image.width() <= width {
        image.write_to(&mut output, ImageFormat::WebP)?;
    } else {
        image
            .resize(width, image.height(), FilterType::Triangle)
            .write_to(&mut output, ImageFormat::WebP)?;
    }
    Ok(output.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kodik_screenshot_redirect_requires_the_exact_cdn_host() {
        let start = Url::parse("https://i.kodikres.com/screenshots/seria/1/1.jpg").unwrap();
        let target = start
            .join("//cloud2.solodcdn.com/useruploads/thumb001.jpg")
            .unwrap();
        assert!(allowed(&target, HOSTS));
        let edge = target
            .join("//spider.cloud2.solodcdn.com/thumb.jpg")
            .unwrap();
        assert!(allowed_redirect(&target, &edge, HOSTS));
        assert!(!allowed_redirect(&start, &edge, HOSTS));
        assert!(!allowed_redirect(&target, &edge, "i.kodikres.com"));
        for bad in [
            "http://spider.cloud2.solodcdn.com/",
            "//a.b.cloud2.solodcdn.com/",
            "//spider.cloud2.solodcdn.com.example.org/",
            "//spider.cloud2.solodcdn.com:8443/",
            "//user@spider.cloud2.solodcdn.com/",
        ] {
            assert!(!allowed_redirect(
                &target,
                &target.join(bad).unwrap(),
                HOSTS
            ));
        }
        assert!(!allowed(&target, "i.kodikres.com"));
        assert!(!allowed(
            &start.join("//cloud2.solodcdn.com.example.org/x").unwrap(),
            HOSTS
        ));
    }

    #[test]
    fn checks_redirect_destinations_like_the_original_url() {
        let start = Url::parse("https://aniliberty.top/poster.jpg").unwrap();
        assert!(allowed(&start.join("/new").unwrap(), HOSTS));
        for destination in [
            "http://aniliberty.top/",
            "//aniliberty.top.example.org/",
            "//aniliberty.top@evil.org/",
            "//foo@aniliberty.top/",
            "//aniliberty.top:8443/",
            "//127.1/",
            "//[::1]/",
            "file:///etc/passwd",
        ] {
            assert!(
                !allowed(&start.join(destination).unwrap(), HOSTS),
                "{destination}"
            );
        }
    }

    #[test]
    fn rejects_special_networks_including_ipv4_mapped_ipv6() {
        for address in [
            "127.0.0.1",
            "169.254.169.254",
            "168.63.129.16",
            "100.100.100.200",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.10.1",
            "192.0.2.1",
            "198.18.1.1",
            "::1",
            "ff02::1",
            "fe80::a",
            "fd00::42",
            "::ffff:127.0.0.1",
            "64:ff9b::a00:1",
            "2002:7f00:1::",
            "2001:db8::1",
        ] {
            assert!(!public_ip(address.parse().unwrap()), "{address}");
        }
        assert!(public_ip("8.8.8.8".parse().unwrap()));
        assert!(public_ip("2606:4700:4700::1111".parse().unwrap()));
    }

    #[tokio::test]
    async fn rejects_invalid_mime_magic_and_oversized_bodies() {
        let response = |mime: &str, data: Vec<u8>| {
            reqwest::Response::from(
                axum::http::Response::builder()
                    .header(CONTENT_TYPE, mime)
                    .body(data)
                    .unwrap(),
            )
        };
        let bytes = webp(&DynamicImage::new_rgba8(10, 10), 480).unwrap();
        assert!(read_body(response("image/webp", bytes.clone()))
            .await
            .is_ok());
        assert!(read_body(response("image/png", bytes.clone()))
            .await
            .is_err());
        assert!(read_body(response("text/html", bytes)).await.is_err());
        assert!(read_body(response("image/webp", vec![0; MAX_BYTES + 1]))
            .await
            .unwrap_err()
            .to_string()
            .contains("large image"));
    }

    #[test]
    fn preserves_aspect_ratio_and_never_enlarges() {
        let source = DynamicImage::new_rgba8(320, 480);
        for (width, expected) in [(240, (240, 360)), (480, (320, 480)), (1920, (320, 480))] {
            let output = webp(&source, width).unwrap();
            assert_eq!(image::guess_format(&output).unwrap(), ImageFormat::WebP);
            let image = decode(&output).unwrap();
            assert_eq!((image.width(), image.height()), expected);
        }
        assert!(decode(b"invalid").is_err());
        let oversized = webp(&DynamicImage::new_rgb8(MAX_SIDE + 1, 1), MAX_SIDE + 1).unwrap();
        assert!(decode(&oversized).is_err());
    }
}
