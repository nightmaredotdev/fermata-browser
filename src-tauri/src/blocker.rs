use url::Url;

// Ad, ad-recovery and consent-dialog hosts, matched with every parent domain of a
// request's host by binary search, so the list can grow without slowing requests.
// WebView2 Strict Tracking Prevention supplies the broader maintained tracker list.
// Consent tools are blocked because no recorded consent is a rejection, and Still
// forgets any saved choice on close, so their dialogs would return every session.
// Ad-Shield (html-load.com, content-loader.com) is left out on purpose: blocking it
// makes sites show a full-page "allow ads" wall instead of the page.
// Keep this list sorted, lowercase and unique (checked by a test).
// One string, a domain per line: the list costs only its text in the exe.
const BLOCKED_DOMAINS: &str = concat!(
    "2mdn.net\n",
    "33across.com\n",
    "3lift.com\n",
    "a-ads.com\n",
    "adcash.com\n",
    "adform.net\n",
    "adition.com\n",
    "adkernel.com\n",
    "admiral.pub\n",
    "adnuntius.com\n",
    "adnxs.com\n",
    "adobedtm.com\n",
    "adpushup.com\n",
    "adroll.com\n",
    "adsafeprotected.com\n",
    "adservice.google.com\n",
    "adsrvr.org\n",
    "adsterra.com\n",
    "adthrive.com\n",
    "advertising.com\n",
    "adzerk.net\n",
    "amazon-adsystem.com\n",
    "amplitude.com\n",
    "aniview.com\n",
    "app-measurement.com\n",
    "appsflyer.com\n",
    "axept.io\n",
    "bidswitch.net\n",
    "branch.io\n",
    "btloader.com\n",
    "casalemedia.com\n",
    "chartbeat.com\n",
    "clarity.ms\n",
    "clickadu.com\n",
    "connatix.com\n",
    "consensu.org\n",
    "consentmanager.net\n",
    "contextweb.com\n",
    "cookie-cdn.com\n",
    "cookie-script.com\n",
    "cookiebot.com\n",
    "cookiefirst.com\n",
    "cookielaw.org\n",
    "cookiepro.com\n",
    "cookieyes.com\n",
    "criteo.com\n",
    "criteo.net\n",
    "crwdcntrl.net\n",
    "demdex.net\n",
    "didomi.io\n",
    "doubleclick.net\n",
    "doubleverify.com\n",
    "emxdgt.com\n",
    "exelator.com\n",
    "exoclick.com\n",
    "eyeota.net\n",
    "ezodn.com\n",
    "ezoic.net\n",
    "ezojs.com\n",
    "facebook.net\n",
    "flashtalking.com\n",
    "freestar.com\n",
    "freestar.io\n",
    "fundingchoicesmessages.google.com\n",
    "fuseplatform.net\n",
    "getadmiral.com\n",
    "google-analytics.com\n",
    "googleadservices.com\n",
    "googlesyndication.com\n",
    "googletagmanager.com\n",
    "googletagservices.com\n",
    "gumgum.com\n",
    "hotjar.com\n",
    "id5-sync.com\n",
    "improvedigital.com\n",
    "imrworldwide.com\n",
    "indexww.com\n",
    "inmobi.com\n",
    "intercom.io\n",
    "intergi.com\n",
    "intergient.com\n",
    "iubenda.com\n",
    "juicyads.com\n",
    "kargo.com\n",
    "krxd.net\n",
    "lijit.com\n",
    "mathtag.com\n",
    "media.net\n",
    "mediavine.com\n",
    "mgid.com\n",
    "mixpanel.com\n",
    "moatads.com\n",
    "monumetric.com\n",
    "mookie1.com\n",
    "newrelic.com\n",
    "nitropay.com\n",
    "nr-data.net\n",
    "omtrdc.net\n",
    "onetag-sys.com\n",
    "onetrust.com\n",
    "openx.net\n",
    "optimizely.com\n",
    "osano.com\n",
    "outbrain.com\n",
    "pardot.com\n",
    "playwire.com\n",
    "popads.net\n",
    "popcash.net\n",
    "prebid.org\n",
    "primis.tech\n",
    "privacy-center.org\n",
    "privacy-mgmt.com\n",
    "propellerads.com\n",
    "pubfuture.com\n",
    "pubmatic.com\n",
    "quantserve.com\n",
    "revcontent.com\n",
    "richaudience.com\n",
    "rlcdn.com\n",
    "rubiconproject.com\n",
    "scorecardresearch.com\n",
    "seedtag.com\n",
    "segment.com\n",
    "segment.io\n",
    "sentry.io\n",
    "serving-sys.com\n",
    "setupad.net\n",
    "sharethrough.com\n",
    "smaato.net\n",
    "smartadserver.com\n",
    "snap.licdn.com\n",
    "snigelweb.com\n",
    "sovrn.com\n",
    "spotx.tv\n",
    "spotxchange.com\n",
    "springserve.com\n",
    "taboola.com\n",
    "tapad.com\n",
    "teads.tv\n",
    "termly.io\n",
    "thetradedesk.com\n",
    "tradedoubler.com\n",
    "trafficjunky.com\n",
    "triplelift.com\n",
    "trustarc.com\n",
    "truste.com\n",
    "tsyndicate.com\n",
    "undertone.com\n",
    "unrulymedia.com\n",
    "usercentrics.eu\n",
    "venatusmedia.com\n",
    "vidazoo.com\n",
    "yieldlove.com\n",
    "yieldmo.com\n",
    "zedo.com\n",
    "zergnet.com\n",
);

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
        if BLOCKED_DOMAINS.lines().any(|domain| domain == suffix) {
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
        let domains: Vec<&str> = BLOCKED_DOMAINS.lines().collect();
        assert_eq!(domains.len(), 156);
        assert!(domains.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(domains
            .iter()
            .all(|domain| !domain.is_empty() && *domain == domain.to_ascii_lowercase()));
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
