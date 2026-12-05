# Roadmap

Privacy correctness and measured memory cost stay ahead of feature count.

## 1.0 — Windows release

- [x] Original Thread Ribbon and minimal home with a configurable search engine
- [x] Required navigation and tab controls
- [x] Time-, count-, and memory-pressure-based tab unloading
- [x] One shared temporary WebView2 environment and close cleanup
- [x] Strict tracking prevention, compact native blocker, and outgoing
  third-party-cookie stripping
- [x] Native-validated visual preferences with immutable storage/telemetry rules
- [x] Lazy visual studio with theme and a fixed base palette
- [x] Dark/light themes, readable controls, and small motion controls
- [x] Windows CI and release build

## 1.1 — Hardening and measurement

- [ ] Pin licensed maintained blocker-list snapshots after measuring memory cost
- [ ] Add automated WebView2 cookie/storage cleanup integration tests
- [ ] Add per-tab blocked-request counters without retaining site history
- [ ] Add crash-cleanup and keyboard-only accessibility integration tests
- [ ] Code-sign `Still.exe` when project infrastructure is available

## 1.2 — Practical browsing review

- [x] Privacy-preserving downloads with no retained history
- [ ] Deny-by-default camera and microphone prompts (notifications and location are
  already refused)
- [ ] Find in page and zoom, after measuring their idle cost
- [ ] Optional allowlisted cosmetic rules without executable page access

## Linux investigation

- [ ] Map the privacy contract to WebKitGTK
- [ ] Run ephemeral-storage and memory tests
- [ ] Package only after documenting engine differences

## Later

- [ ] macOS feasibility and WebKit privacy audit
- [ ] Reproducible builds and provenance attestations
- [ ] External security review

## Permanent non-goals

Accounts, sync, telemetry, AI, recommendations, feeds, a password manager, saved
form autofill, a history UI, and a general-purpose
extension API remain outside Still's philosophy.
