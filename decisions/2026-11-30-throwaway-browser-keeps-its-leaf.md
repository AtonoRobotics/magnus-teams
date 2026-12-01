# The egress proxy keeps one leaf certificate per computer and host

**Choice.** The computers' egress proxy makes the TLS leaf for a host once
per computer and keeps it (`ca::Leaves`, at most 4096 kept). Before, every
CONNECT made a fresh leaf with a fresh key.

**Reason.** No https page has opened in a throwaway browser on production
since computers arrived on 2026-11-10:
- Every `browser_navigate` failed, nearly all with `net::ERR_TOO_MANY_RETRIES`:
  171 attempts from 2026-11-10 to 2026-11-30, none succeeding.
- `computer_egress` holds no port-443 request from a throwaway browser in
  that time, only Chrome's own port-80 update checks.
- On 2026-11-30 Jillian asked for a Gmail account, an Etsy account and an
  Ohio business-name search, and each failed on that error. Magnus then
  told her to do the work herself.

The throwaway browser runs Playwright with `ignoreHTTPSErrors`. On a
certificate error Chromium allows the certificate it was shown and
connects again. The proxy answered the new connection with a new leaf,
which was a new error, and Chromium gave up after its restart limit.

Reproduced on magnus-server against the live proxy, using the deployed
sidecar in its VM mode:
- as deployed, the page failed in 0.5 s with `ERR_TOO_MANY_RETRIES`;
- with Chromium told to ignore certificate errors itself, the same page
  reached the proxy's policy.

With one leaf per host, the restart finds the certificate it allowed. The
proxy still checks every real site's certificate upstream, as before.

The test `a_throwaway_browser_opens_an_https_page_through_the_proxy` drives
`browser/sidecar.js` in its VM mode through a proxy built on `Leaves`.
- With a fresh leaf per connection it fails with production's error.
- It runs where `MAGNUS_TEST_CHROMIUM` names a Chromium, as on Strix Beta.

`a_host_keeps_its_leaf_across_connections` runs everywhere.
