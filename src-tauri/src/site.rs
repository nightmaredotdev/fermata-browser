//! Which site an address belongs to (`static.example.co.uk` is `example.co.uk`), for
//! third-party checks and for forgetting sites. Ads are blocked by uBlock Origin Lite
//! (see `ublock`).

use url::Url;

const COMMON_TWO_LEVEL_SUFFIXES: &[&str] = &[
    "co.uk", "org.uk", "ac.uk", "com.au", "net.au", "org.au", "co.nz", "co.jp", "com.br", "com.cn",
    "com.mx", "co.in", "co.za",
];

/// The registrable part of a host (`static.example.co.uk` -> `example.co.uk`), as a
/// slice of the input. URL parsing already lowercases http(s) hostnames.
fn site_key(host: &str) -> &str {
    let host = host.trim_end_matches('.');
    if host.parse::<std::net::IpAddr>().is_ok() {
        return host;
    }
    let mut dots = host.rmatch_indices('.').map(|(index, _)| index);
    let Some(last) = dots.next() else {
        return host;
    };
    let second = dots.next();
    let start = second.map_or(0, |index| index + 1);
    if second.is_some() && is_two_level_suffix(&host[start..last], &host[last + 1..]) {
        return &host[dots.next().map_or(0, |index| index + 1)..];
    }
    &host[start..]
}

/// The site a page or request belongs to.
pub fn site_of(url: &Url) -> String {
    url.host_str().map(site_key).unwrap_or_default().to_owned()
}

fn is_two_level_suffix(second: &str, last: &str) -> bool {
    COMMON_TWO_LEVEL_SUFFIXES
        .iter()
        .any(|suffix| matches!(suffix.split_once('.'), Some((a, b)) if a == second && b == last))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_keys_keep_common_two_level_suffixes() {
        assert_eq!(site_key("static.example.com"), "example.com");
        assert_eq!(site_key("a.b.example.co.uk"), "example.co.uk");
        assert_eq!(site_key("localhost"), "localhost");
        assert_eq!(site_key("example.co.uk"), "example.co.uk");
        assert_eq!(site_key("co.uk"), "co.uk");
        assert_eq!(site_key("www.example.com."), "example.com");
        assert_eq!(site_key("192.168.1.10"), "192.168.1.10");
    }
}
