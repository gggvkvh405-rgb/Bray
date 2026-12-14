//! Search engine routing (ТЗ §2.2). Pure and unit-tested.
//!
//! The current product ships only DuckDuckGo/Google/Yandex/Bing. The ТЗ lists more
//! engines (Brave, Ecosia, Startpage, Yahoo, Wikipedia, YouTube) — they are modelled
//! here so the engine list can be completed without touching core logic later.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchEngine {
    DuckDuckGo,
    Google,
    Yandex,
    Bing,
    Brave,
    Ecosia,
    Startpage,
    Yahoo,
    Wikipedia,
    YouTube,
}

impl SearchEngine {
    pub fn from_key(k: &str) -> Option<Self> {
        match k.to_ascii_lowercase().as_str() {
            "duck" | "duckduckgo" => Some(Self::DuckDuckGo),
            "google" => Some(Self::Google),
            "yandex" => Some(Self::Yandex),
            "bing" => Some(Self::Bing),
            "brave" => Some(Self::Brave),
            "ecosia" => Some(Self::Ecosia),
            "startpage" => Some(Self::Startpage),
            "yahoo" => Some(Self::Yahoo),
            "wikipedia" => Some(Self::Wikipedia),
            "youtube" => Some(Self::YouTube),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::DuckDuckGo => "duck",
            Self::Google => "google",
            Self::Yandex => "yandex",
            Self::Bing => "bing",
            Self::Brave => "brave",
            Self::Ecosia => "ecosia",
            Self::Startpage => "startpage",
            Self::Yahoo => "yahoo",
            Self::Wikipedia => "wikipedia",
            Self::YouTube => "youtube",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::DuckDuckGo => "DuckDuckGo",
            Self::Google => "Google",
            Self::Yandex => "Яндекс",
            Self::Bing => "Bing",
            Self::Brave => "Brave",
            Self::Ecosia => "Ecosia",
            Self::Startpage => "Startpage",
            Self::Yahoo => "Yahoo",
            Self::Wikipedia => "Wikipedia",
            Self::YouTube => "YouTube",
        }
    }

    /// Build the external search URL for a query (ТЗ §2.2 list).
    pub fn search_url(self, q: &str) -> String {
        let e = urlencode(q);
        match self {
            Self::DuckDuckGo => format!("https://html.duckduckgo.com/html/?q={e}&kl=ru-ru"),
            Self::Google => format!("https://www.google.com/search?q={e}&hl=ru"),
            Self::Yandex => format!("https://yandex.ru/search/?text={e}"),
            Self::Bing => format!("https://www.bing.com/search?q={e}"),
            Self::Brave => format!("https://search.brave.com/search?q={e}"),
            Self::Ecosia => format!("https://www.ecosia.org/search?q={e}"),
            Self::Startpage => format!("https://www.startpage.com/sp/search?query={e}"),
            Self::Yahoo => format!("https://search.yahoo.com/search?p={e}"),
            Self::Wikipedia => format!("https://ru.wikipedia.org/w/index.php?search={e}"),
            Self::YouTube => format!("https://www.youtube.com/results?search_query={e}"),
        }
    }
}

/// Minimal percent-encoding (safe subset) without external crates.
fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => {
                out.push('%');
                out.push_str(&format!("{:02X}", b));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_keys() {
        for e in [
            SearchEngine::DuckDuckGo,
            SearchEngine::Google,
            SearchEngine::Yandex,
            SearchEngine::Bing,
            SearchEngine::Brave,
            SearchEngine::Ecosia,
            SearchEngine::Startpage,
            SearchEngine::Yahoo,
            SearchEngine::Wikipedia,
            SearchEngine::YouTube,
        ] {
            assert_eq!(SearchEngine::from_key(e.key()), Some(e));
        }
        assert_eq!(SearchEngine::from_key("unknown"), None);
    }

    #[test]
    fn search_urls_are_https_and_encoded() {
        let u = SearchEngine::Google.search_url("a b&c");
        assert!(u.starts_with("https://www.google.com/search?q="));
        assert!(u.contains("a%20b%26c"));
        let d = SearchEngine::DuckDuckGo.search_url("test");
        assert!(d.contains("kl=ru-ru"));
    }
}
