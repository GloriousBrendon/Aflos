//! Link previews for Aflos chats (SPEC-link-previews): off unless turned
//! on. The sender's device fetches the page and sends the preview inside
//! the encrypted chat; readers never contact the site.

use std::time::Duration;

/// The longest a preview may hold a message back (LP5).
const WAIT: Duration = Duration::from_secs(5);
/// The most of a page, and of its picture, read (LP2).
const PAGE_BYTES: usize = 512 * 1024;
const PICTURE_BYTES: usize = 2 * 1024 * 1024;

/// A link's preview, as `mesh-node`'s `dmSendEmbed` takes it.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Embed {
    pub url: String,
    pub title: String,
    pub description: String,
    pub site: String,
    /// A JPEG of 16 KB at most.
    pub image: Option<Vec<u8>>,
}

impl Embed {
    /// The JSON `mesh-node` takes, the picture as hex.
    pub(crate) fn json(&self) -> String {
        let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        serde_json::json!({
            "url": self.url,
            "title": self.title,
            "description": self.description,
            "site": self.site,
            "image": self.image.as_deref().map(hex),
        })
        .to_string()
    }
}

/// The first `http(s)` link in a message, without trailing punctuation.
pub(crate) fn first_url(text: &str) -> Option<String> {
    text.split_whitespace()
        .map(|w| w.trim_start_matches(['<', '(', '"', '\'']))
        .find(|w| w.starts_with("https://") || w.starts_with("http://"))
        .map(|w| w.trim_end_matches(['.', ',', '!', '?', ')', '>', '"', '\'', ';', ':']).to_owned())
        .filter(|w| w.len() > "https://".len() && w.len() <= 2048)
}

/// Fetches `url`'s preview from this device (LP2); `None` if it fails, takes
/// too long, isn't a page, or says nothing.
pub(crate) async fn fetch(url: String) -> Option<Embed> {
    tokio::time::timeout(WAIT, fetch_now(url)).await.ok().flatten()
}

async fn fetch_now(url: String) -> Option<Embed> {
    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (compatible; Aflos link preview)")
        .redirect(reqwest::redirect::Policy::limited(5))
        .build()
        .ok()?;
    let page = get(&client, &url, PAGE_BYTES, "text/html").await?;
    let mut embed = parse(&String::from_utf8_lossy(&page), &url);
    if embed.embed.title.is_empty() && embed.embed.description.is_empty() {
        return None;
    }
    if let Some(picture) = embed.image_url.take().filter(|u| u.starts_with("https://") || u.starts_with("http://")) {
        let bytes = get(&client, &picture, PICTURE_BYTES, "image/").await;
        embed.embed.image = bytes.as_deref().and_then(crate::mesh_dm::preview_of);
    }
    Some(embed.embed)
}

/// Up to `cap` bytes of `url`, if its type starts with `kind`.
async fn get(client: &reqwest::Client, url: &str, cap: usize, kind: &str) -> Option<Vec<u8>> {
    let mut response = client.get(url).send().await.ok()?.error_for_status().ok()?;
    let ok = (response.headers().get(reqwest::header::CONTENT_TYPE))
        .and_then(|t| t.to_str().ok())
        .is_some_and(|t| t.trim().to_ascii_lowercase().starts_with(kind));
    if !ok {
        return None;
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        body.extend_from_slice(&chunk);
        if body.len() >= cap {
            body.truncate(cap);
            break;
        }
    }
    Some(body)
}

/// What a page says about itself, and its picture's address.
#[derive(Debug, Default)]
struct Parsed {
    embed: Embed,
    image_url: Option<String>,
}

/// Open Graph tags, else `<title>` and the description (LP2), clipped to
/// LP6's limits.
fn parse(html: &str, url: &str) -> Parsed {
    let lower = html.to_ascii_lowercase();
    let mut tags: Vec<(String, String)> = Vec::new();
    let mut at = 0;
    while let Some(start) = lower[at..].find("<meta").map(|i| at + i) {
        let end = lower[start..].find('>').map_or(lower.len(), |i| start + i);
        let tag = &html[start..end];
        let key = attr(tag, "property").or_else(|| attr(tag, "name")).map(|k| k.to_ascii_lowercase());
        if let (Some(key), Some(content)) = (key, attr(tag, "content")) {
            tags.push((key, unescape(&content)));
        }
        at = end;
    }
    let tag = |names: &[&str]| names.iter().find_map(|n| tags.iter().find(|(k, v)| k == n && !v.trim().is_empty()).map(|(_, v)| v.trim().to_owned()));
    let title = tag(&["og:title", "twitter:title"]).or_else(|| {
        let start = lower.find("<title")?;
        let open = start + lower[start..].find('>')? + 1;
        let close = open + lower[open..].find("</title")?;
        Some(unescape(html[open..close].trim()))
    });
    let host = url.split("://").nth(1).and_then(|r| r.split(['/', '?', '#']).next()).unwrap_or_default();
    let clip = |s: String, max: usize| s.chars().take(max).collect::<String>();
    Parsed {
        embed: Embed {
            url: url.to_owned(),
            title: clip(title.unwrap_or_default(), 300),
            description: clip(tag(&["og:description", "twitter:description", "description"]).unwrap_or_default(), 1000),
            site: clip(tag(&["og:site_name"]).unwrap_or_else(|| host.trim_start_matches("www.").to_owned()), 100),
            image: None,
        },
        image_url: tag(&["og:image", "og:image:url", "twitter:image"]).map(|i| absolute(&i, url)),
    }
}

/// An attribute's value in a tag, quoted or not.
fn attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find(name).map(|i| from + i) {
        from = i + name.len();
        let before = lower[..i].chars().next_back();
        let rest = lower[from..].trim_start();
        if !before.is_some_and(char::is_whitespace) || !rest.starts_with('=') {
            continue;
        }
        let value = tag[tag.len() - rest.len() + 1..].trim_start();
        return Some(match value.chars().next() {
            Some(q @ ('"' | '\'')) => value[1..].split(q).next().unwrap_or_default().to_owned(),
            _ => value.split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or_default().to_owned(),
        });
    }
    None
}

/// The few entities pages use in titles.
fn unescape(s: &str) -> String {
    s.replace("&quot;", "\"").replace("&#39;", "'").replace("&#x27;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", " ").replace("&amp;", "&")
}

/// A picture's address against its page's.
fn absolute(src: &str, page: &str) -> String {
    if src.starts_with("http://") || src.starts_with("https://") {
        return src.to_owned();
    }
    let scheme = page.split("://").next().unwrap_or("https");
    let host = page.split("://").nth(1).and_then(|r| r.split(['/', '?', '#']).next()).unwrap_or_default();
    match src.strip_prefix("//") {
        Some(rest) => format!("{scheme}://{rest}"),
        None if src.starts_with('/') => format!("{scheme}://{host}{src}"),
        None => format!("{scheme}://{host}/{src}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_first_link() {
        assert_eq!(first_url("see (https://a.example/x?y=1). ok").as_deref(), Some("https://a.example/x?y=1"));
        assert_eq!(first_url("no link, ftp://x"), None);
    }

    #[test]
    fn reads_open_graph_then_title() {
        let html = r#"<html><head><title>Plain &amp; old</title>
            <meta property="og:title" content="Big &quot;news&quot;">
            <meta name='description' content='Short'>
            <meta property=og:image content="/pic.png"></head></html>"#;
        let p = parse(html, "https://www.a.example/post");
        assert_eq!((p.embed.title.as_str(), p.embed.description.as_str(), p.embed.site.as_str()), ("Big \"news\"", "Short", "a.example"));
        assert_eq!(p.image_url.as_deref(), Some("https://www.a.example/pic.png"));
        assert_eq!(parse("<title>Only</title>", "https://b.example").embed.title, "Only");
    }
}
