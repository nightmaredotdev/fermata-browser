use url::Url;

// Ad, ad-recovery and consent-dialog hosts, matched with every parent domain of a
// request's host by binary search, so the list can grow without slowing requests.
// WebView2 Strict Tracking Prevention supplies the broader maintained tracker list.
// Consent tools are blocked because no recorded consent is a rejection, and Still
// forgets any saved choice on close, so their dialogs would return every session.
// Ad-Shield (html-load.com, content-loader.com) is left out on purpose: blocking it
// makes sites show a full-page "allow ads" wall instead of the page.
// Keep this list sorted, lowercase and unique (checked by a test).
const BLOCKED_DOMAINS: &[&str] = &[
    "2mdn.net",
    "33across.com",
    "3lift.com",
    "a-ads.com",
    "adcash.com",
    "adform.net",
    "adition.com",
    "adkernel.com",
    "admiral.pub",
    "adnuntius.com",
    "adnxs.com",
    "adobedtm.com",
    "adpushup.com",
    "adroll.com",
    "adsafeprotected.com",
    "adservice.google.com",
    "adsrvr.org",
    "adsterra.com",
    "adthrive.com",
    "advertising.com",
    "adzerk.net",
    "amazon-adsystem.com",
    "amplitude.com",
    "aniview.com",
    "app-measurement.com",
    "appsflyer.com",
    "axept.io",
    "bidswitch.net",
    "branch.io",
    "btloader.com",
    "casalemedia.com",
    "chartbeat.com",
    "clarity.ms",
    "clickadu.com",
    "connatix.com",
    "consensu.org",
    "consentmanager.net",
    "contextweb.com",
    "cookie-cdn.com",
    "cookie-script.com",
    "cookiebot.com",
    "cookiefirst.com",
    "cookielaw.org",
    "cookiepro.com",
    "cookieyes.com",
    "criteo.com",
    "criteo.net",
    "crwdcntrl.net",
    "demdex.net",
    "didomi.io",
    "doubleclick.net",
    "doubleverify.com",
    "emxdgt.com",
    "exelator.com",
    "exoclick.com",
    "eyeota.net",
    "ezodn.com",
    "ezoic.net",
    "ezojs.com",
    "facebook.net",
    "flashtalking.com",
    "freestar.com",
    "freestar.io",
    "fundingchoicesmessages.google.com",
    "fuseplatform.net",
    "getadmiral.com",
    "google-analytics.com",
    "googleadservices.com",
    "googlesyndication.com",
    "googletagmanager.com",
    "googletagservices.com",
    "gumgum.com",
    "hotjar.com",
    "id5-sync.com",
    "improvedigital.com",
    "imrworldwide.com",
    "indexww.com",
    "inmobi.com",
    "intercom.io",
    "intergi.com",
    "intergient.com",
    "iubenda.com",
    "juicyads.com",
    "kargo.com",
    "krxd.net",
    "lijit.com",
    "mathtag.com",
    "media.net",
    "mediavine.com",
    "mgid.com",
    "mixpanel.com",
    "moatads.com",
    "monumetric.com",
    "mookie1.com",
    "newrelic.com",
    "nitropay.com",
    "nr-data.net",
    "omtrdc.net",
    "onetag-sys.com",
    "onetrust.com",
    "openx.net",
    "optimizely.com",
    "osano.com",
    "outbrain.com",
    "pardot.com",
    "playwire.com",
    "popads.net",
    "popcash.net",
    "prebid.org",
    "primis.tech",
    "privacy-center.org",
    "privacy-mgmt.com",
    "propellerads.com",
    "pubfuture.com",
    "pubmatic.com",
    "quantserve.com",
    "revcontent.com",
    "richaudience.com",
    "rlcdn.com",
    "rubiconproject.com",
    "scorecardresearch.com",
    "seedtag.com",
    "segment.com",
    "segment.io",
    "sentry.io",
    "serving-sys.com",
    "setupad.net",
    "sharethrough.com",
    "smaato.net",
    "smartadserver.com",
    "snap.licdn.com",
    "snigelweb.com",
    "sovrn.com",
    "spotx.tv",
    "spotxchange.com",
    "springserve.com",
    "taboola.com",
    "tapad.com",
    "teads.tv",
    "termly.io",
    "thetradedesk.com",
    "tradedoubler.com",
    "trafficjunky.com",
    "triplelift.com",
    "trustarc.com",
    "truste.com",
    "tsyndicate.com",
    "undertone.com",
    "unrulymedia.com",
    "usercentrics.eu",
    "venatusmedia.com",
    "vidazoo.com",
    "yieldlove.com",
    "yieldmo.com",
    "zedo.com",
    "zergnet.com",
];

#[cfg(test)]
pub fn should_block_url(value: &str) -> bool {
    Url::parse(value).is_ok_and(|url| should_block_parsed(&url))
}

pub fn should_block_parsed(url: &Url) -> bool {
    let Some(host) = url.host_str().map(|host| host.trim_end_matches('.')) else {
        return false;
    };
    is_blocked_host(host) || (is_within(host, "twitter.com") && url.path().starts_with("/i/adsct"))
}

/// Checks the host and each parent domain (`a.b.example.com`, `b.example.com`, ...).
fn is_blocked_host(host: &str) -> bool {
    let mut suffix = host;
    loop {
        if BLOCKED_DOMAINS.binary_search(&suffix).is_ok() {
            return true;
        }
        match suffix.find('.') {
            Some(dot) => suffix = &suffix[dot + 1..],
            None => return false,
        }
    }
}

fn is_within(host: &str, domain: &str) -> bool {
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|rest| rest.ends_with('.'))
}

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

/// The site a top-level page belongs to, kept per webview so requests never re-read it.
pub fn site_of(url: &Url) -> String {
    url.host_str().map(site_key).unwrap_or_default().to_owned()
}

fn is_two_level_suffix(second: &str, last: &str) -> bool {
    COMMON_TWO_LEVEL_SUFFIXES
        .iter()
        .any(|suffix| matches!(suffix.split_once('.'), Some((a, b)) if a == second && b == last))
}

#[cfg(test)]
pub fn is_third_party_url(request_url: &str, top_level_url: &str) -> bool {
    let (Ok(request), Ok(top_level)) = (Url::parse(request_url), Url::parse(top_level_url)) else {
        return false;
    };
    is_third_party_to(&request, &site_of(&top_level))
}

pub fn is_third_party_to(request: &Url, top_site: &str) -> bool {
    !top_site.is_empty()
        && request
            .host_str()
            .is_some_and(|host| site_key(host) != top_site)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_known_ad_hosts_and_subdomains() {
        assert!(should_block_url(
            "https://securepubads.g.doubleclick.net/tag"
        ));
        assert!(should_block_url("https://www.google-analytics.com/collect"));
        assert!(should_block_url(
            "https://analytics.twitter.com/i/adsct?p=1"
        ));
        assert!(!should_block_url("https://twitter.com/home"));
    }

    #[test]
    fn blocked_domains_are_sorted_lowercase_and_unique() {
        assert!(BLOCKED_DOMAINS.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(BLOCKED_DOMAINS
            .iter()
            .all(|domain| *domain == domain.to_ascii_lowercase()));
    }

    #[test]
    fn blocks_ad_recovery_and_consent_hosts() {
        assert!(should_block_url(
            "https://cdn.playwire.com/bolt/js/zeus/embed.js"
        ));
        assert!(!should_block_url("https://5.stg.html-load.com/x.js"));
        assert!(should_block_url(
            "https://fundingchoicesmessages.google.com/i/pub"
        ));
        assert!(should_block_url(
            "https://cdn.cookielaw.org/scripttemplates/otSDKStub.js"
        ));
        assert!(!should_block_url("https://www.google.com/search?q=a"));
        assert!(!should_block_url("https://news.google.com/"));
    }

    #[test]
    fn does_not_block_lookalikes_or_normal_sites() {
        assert!(!should_block_url("https://doubleclick.net.example.com/"));
        assert!(!should_block_url("https://example.com/article"));
    }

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

    #[test]
    fn identifies_third_party_cookie_requests_without_breaking_subdomains() {
        assert!(!is_third_party_url(
            "https://static.example.com/app.js",
            "https://www.example.com/article"
        ));
        assert!(!is_third_party_url(
            "https://assets.example.co.uk/app.js",
            "https://www.example.co.uk/"
        ));
        assert!(is_third_party_url(
            "https://tracker.example.net/pixel",
            "https://www.example.com/"
        ));
    }
}
