# Third-Party Notices (License Inventory)

> **Note:** This file is a **third-party license inventory** generated from HellDive's
> lockfiles and bundled asset attributions. It does **not** yet include the full license
> texts or per-package copyright notices that a release distribution may need.

Generated reproducibly by running:

```powershell
python scripts/gen_licenses.py
```

Sources:

- Root Rust workspace (`Cargo.lock`): **204** third-party crate entries
- Tauri desktop Rust workspace (`apps/desktop/src-tauri/Cargo.lock`): **520** third-party crate entries
- Desktop npm dependencies (`apps/desktop/package-lock.json`): **199** package entries
- Bundled third-party assets (`apps/desktop/public/cursors/`, `apps/desktop/public/fonts/`): **2** entries

Internal workspace packages (`helldive-*`) are omitted from the third-party tables.

## Callouts

- **Copyleft (GPL/AGPL) items present:**
  - Google Cursor rasterized PNG assets (18 files in apps/desktop/public/cursors/) (`ful1e5/Google_Cursor`) — **GPL-3.0** (https://github.com/ful1e5/Google_Cursor)
- **Items listing LGPL (check whether MIT/Apache-2.0 option applies):**
  - r-efi (`7.2.0`) — **MIT OR Apache-2.0 OR LGPL-2.1-or-later** (https://github.com/r-efi/r-efi)
  - r-efi (`5.3.0`) — **MIT OR Apache-2.0 OR LGPL-2.1-or-later** (https://github.com/r-efi/r-efi)
  - r-efi (`7.2.0`) — **MIT OR Apache-2.0 OR LGPL-2.1-or-later** (https://github.com/r-efi/r-efi)
- **Unknown / custom-file licenses:** none detected.

## License Summary

| License Expression | Entry Count |
| --- | ---: |
| MIT OR Apache-2.0 | 355 |
| MIT | 302 |
| Apache-2.0 OR MIT | 80 |
| Unicode-3.0 | 36 |
| Zlib OR Apache-2.0 OR MIT | 24 |
| MIT/Apache-2.0 | 20 |
| MPL-2.0 | 17 |
| ISC | 11 |
| Apache-2.0 | 9 |
| Apache-2.0 OR ISC OR MIT | 6 |
| Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | 6 |
| Unlicense OR MIT | 6 |
| BSD-3-Clause | 5 |
| Apache-2.0/MIT | 4 |
| MIT OR Apache-2.0 OR Zlib | 4 |
| CC0-1.0 OR MIT-0 OR Apache-2.0 | 3 |
| MIT OR Apache-2.0 OR LGPL-2.1-or-later | 3 |
| (Apache-2.0 OR MIT) AND BSD-3-Clause | 2 |
| (MIT OR Apache-2.0) AND Unicode-3.0 | 2 |
| Apache-2.0 / MIT | 2 |
| Apache-2.0 AND ISC | 2 |
| BSD-3-Clause OR MIT OR Apache-2.0 | 2 |
| CDLA-Permissive-2.0 | 2 |
| ISC AND (Apache-2.0 OR ISC) | 2 |
| ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0) | 2 |
| MIT OR Zlib OR Apache-2.0 | 2 |
| Unlicense/MIT | 2 |
| Zlib | 2 |
| 0BSD | 1 |
| 0BSD OR MIT OR Apache-2.0 | 1 |
| Apache-2.0 AND MIT | 1 |
| Apache-2.0 WITH LLVM-exception | 1 |
| BlueOak-1.0.0 | 1 |
| BSD-2-Clause | 1 |
| BSD-2-Clause OR MIT OR Apache-2.0 | 1 |
| BSD-3-Clause AND MIT | 1 |
| BSD-3-Clause/MIT | 1 |
| CC-BY-4.0 | 1 |
| GPL-3.0 | 1 |
| OFL-1.1 | 1 |

## 1. Root Rust Workspace (`Cargo.lock`)

| Crate | Version | License | Repository |
| --- | --- | --- | --- |
| `aho-corasick` | `1.1.5` | Unlicense OR MIT | https://github.com/BurntSushi/aho-corasick |
| `android_system_properties` | `0.1.7` | MIT OR Apache-2.0 | https://github.com/nical/android_system_properties |
| `atomic-waker` | `1.1.2` | Apache-2.0 OR MIT | https://github.com/smol-rs/atomic-waker |
| `aws-lc-rs` | `1.20.0` | ISC AND (Apache-2.0 OR ISC) | https://github.com/aws/aws-lc-rs |
| `aws-lc-sys` | `0.48.0` | ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0) | https://github.com/aws/aws-lc-rs |
| `base64` | `0.23.1` | MIT OR Apache-2.0 | https://github.com/marshallpierce/rust-base64 |
| `bit-set` | `0.8.0` | Apache-2.0 OR MIT | https://github.com/contain-rs/bit-set |
| `bit-vec` | `0.8.0` | Apache-2.0 OR MIT | https://github.com/contain-rs/bit-vec |
| `bitflags` | `2.13.2` | MIT OR Apache-2.0 | https://github.com/bitflags/bitflags |
| `bumpalo` | `3.20.4` | MIT OR Apache-2.0 | https://github.com/fitzgen/bumpalo |
| `bytes` | `1.12.2` | MIT | https://github.com/tokio-rs/bytes |
| `cc` | `1.16.0` | MIT OR Apache-2.0 | https://github.com/rust-lang/cc-rs |
| `cfg-if` | `1.0.5` | MIT OR Apache-2.0 | https://github.com/rust-lang/cfg-if |
| `cfg_aliases` | `0.2.2` | MIT | https://github.com/katharostech/cfg_aliases |
| `chacha20` | `0.10.2` | MIT OR Apache-2.0 | https://github.com/RustCrypto/stream-ciphers |
| `cmake` | `0.1.58` | MIT OR Apache-2.0 | https://github.com/rust-lang/cmake-rs |
| `core-foundation` | `0.10.1` | MIT OR Apache-2.0 | https://github.com/servo/core-foundation-rs |
| `core-foundation-sys` | `0.8.7` | MIT OR Apache-2.0 | https://github.com/servo/core-foundation-rs |
| `core_detect` | `1.0.0` | MIT/Apache-2.0 | https://github.com/thomcc/core_detect |
| `cpufeatures` | `0.3.2` | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils |
| `displaydoc` | `0.2.7` | MIT OR Apache-2.0 | https://github.com/yaahc/displaydoc |
| `dunce` | `1.0.5` | CC0-1.0 OR MIT-0 OR Apache-2.0 | https://gitlab.com/kornelski/dunce |
| `encoding_rs` | `0.8.44` | (Apache-2.0 OR MIT) AND BSD-3-Clause | https://github.com/hsivonen/encoding_rs |
| `equivalent` | `1.0.3` | Apache-2.0 OR MIT | https://github.com/indexmap-rs/equivalent |
| `fallible-iterator` | `0.3.0` | MIT/Apache-2.0 | https://github.com/sfackler/rust-fallible-iterator |
| `fallible-streaming-iterator` | `0.1.9` | MIT/Apache-2.0 | https://github.com/sfackler/fallible-streaming-iterator |
| `fancy-regex` | `0.22.0` | MIT | https://github.com/fancy-regex/fancy-regex |
| `find-msvc-tools` | `0.1.18` | MIT OR Apache-2.0 | https://github.com/rust-lang/cc-rs |
| `fnv` | `1.0.7` | Apache-2.0 / MIT | https://github.com/servo/rust-fnv |
| `form_urlencoded` | `1.2.3` | MIT OR Apache-2.0 | https://github.com/servo/rust-url |
| `futures-channel` | `0.3.34` | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-core` | `0.3.34` | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-io` | `0.3.34` | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-macro` | `0.3.34` | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-sink` | `0.3.34` | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-task` | `0.3.34` | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-util` | `0.3.34` | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `getrandom` | `0.2.17` | MIT OR Apache-2.0 | https://github.com/rust-random/getrandom |
| `getrandom` | `0.4.4` | MIT OR Apache-2.0 | https://github.com/rust-random/getrandom |
| `h2` | `0.4.21` | MIT | https://github.com/hyperium/h2 |
| `hashbrown` | `0.17.2` | MIT OR Apache-2.0 | https://github.com/rust-lang/hashbrown |
| `http` | `1.6.0` | MIT OR Apache-2.0 | https://github.com/hyperium/http |
| `http-body` | `1.1.0` | MIT | https://github.com/hyperium/http-body |
| `http-body-util` | `0.1.5` | MIT | https://github.com/hyperium/http-body |
| `httparse` | `1.10.1` | MIT OR Apache-2.0 | https://github.com/seanmonstar/httparse |
| `hyper` | `1.13.1` | MIT | https://github.com/hyperium/hyper |
| `hyper-rustls` | `0.27.11` | Apache-2.0 OR ISC OR MIT | https://github.com/rustls/hyper-rustls |
| `hyper-util` | `0.1.22` | MIT | https://github.com/hyperium/hyper-util |
| `icu_collections` | `2.4.0` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_locale_core` | `2.4.0` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_normalizer` | `2.4.0` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_normalizer_data` | `2.4.0` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_properties` | `2.4.0` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_properties_data` | `2.4.0` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_provider` | `2.4.0` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `idna` | `1.1.0` | MIT OR Apache-2.0 | https://github.com/servo/rust-url/ |
| `idna_adapter` | `1.2.2` | Apache-2.0 OR MIT | https://github.com/hsivonen/idna_adapter |
| `indexmap` | `2.15.0` | Apache-2.0 OR MIT | https://github.com/indexmap-rs/indexmap |
| `ipnet` | `2.12.3` | MIT OR Apache-2.0 | https://github.com/krisprice/ipnet |
| `itoa` | `1.0.19` | MIT OR Apache-2.0 | https://github.com/dtolnay/itoa |
| `jni` | `0.22.5` | MIT OR Apache-2.0 | https://github.com/jni-rs/jni-rs |
| `jni-macros` | `0.22.5` | MIT OR Apache-2.0 | https://github.com/jni-rs/jni-rs |
| `jni-sys` | `0.4.1` | MIT OR Apache-2.0 | https://github.com/jni-rs/jni-sys |
| `jni-sys-macros` | `0.4.1` | MIT OR Apache-2.0 | https://github.com/jni-rs/jni-sys |
| `jobserver` | `0.1.36` | MIT OR Apache-2.0 | https://github.com/rust-lang/jobserver-rs |
| `js-sys` | `0.3.108` | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/js-sys |
| `libc` | `0.2.192` | MIT OR Apache-2.0 | https://github.com/rust-lang/libc |
| `libsqlite3-sys` | `0.41.0` | MIT | https://github.com/rusqlite/rusqlite |
| `litemap` | `0.8.3` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `log` | `0.4.35` | MIT OR Apache-2.0 | https://github.com/rust-lang/log |
| `lru-slab` | `0.1.3` | MIT OR Apache-2.0 OR Zlib | https://github.com/Ralith/lru-slab |
| `memchr` | `2.8.4` | Unlicense OR MIT | https://github.com/BurntSushi/memchr |
| `mime` | `0.3.18` | MIT OR Apache-2.0 | https://github.com/hyperium/mime |
| `mio` | `1.2.6` | MIT | https://github.com/tokio-rs/mio |
| `multiversion_no_op` | `1.0.0` | Apache-2.0 OR MIT | https://github.com/hsivonen/multiversion_no_op |
| `once_cell` | `1.21.4` | MIT OR Apache-2.0 | https://github.com/matklad/once_cell |
| `openssl-probe` | `0.2.2` | MIT OR Apache-2.0 | https://github.com/rustls/openssl-probe |
| `percent-encoding` | `2.3.2` | MIT OR Apache-2.0 | https://github.com/servo/rust-url/ |
| `pin-project-lite` | `0.2.19` | Apache-2.0 OR MIT | https://github.com/taiki-e/pin-project-lite |
| `pkg-config` | `0.3.34` | MIT OR Apache-2.0 | https://github.com/rust-lang/pkg-config-rs |
| `potential_utf` | `0.1.6` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `proc-macro2` | `1.0.107` | MIT OR Apache-2.0 | https://github.com/dtolnay/proc-macro2 |
| `quinn` | `0.11.12` | MIT OR Apache-2.0 | https://github.com/quinn-rs/quinn |
| `quinn-proto` | `0.11.19` | MIT OR Apache-2.0 | https://github.com/quinn-rs/quinn |
| `quinn-udp` | `0.5.16` | MIT OR Apache-2.0 | https://github.com/quinn-rs/quinn |
| `quote` | `1.0.47` | MIT OR Apache-2.0 | https://github.com/dtolnay/quote |
| `r-efi` | `7.2.0` | MIT OR Apache-2.0 OR LGPL-2.1-or-later | https://github.com/r-efi/r-efi |
| `rand` | `0.10.5` | MIT OR Apache-2.0 | https://github.com/rust-random/rand |
| `rand_core` | `0.10.1` | MIT OR Apache-2.0 | https://github.com/rust-random/rand_core |
| `rand_pcg` | `0.10.3` | MIT OR Apache-2.0 | https://github.com/rust-random/rngs |
| `regex` | `1.13.2` | MIT OR Apache-2.0 | https://github.com/rust-lang/regex |
| `regex-automata` | `0.4.19` | MIT OR Apache-2.0 | https://github.com/rust-lang/regex |
| `regex-syntax` | `0.8.12` | MIT OR Apache-2.0 | https://github.com/rust-lang/regex |
| `reqwest` | `0.13.5` | MIT OR Apache-2.0 | https://github.com/seanmonstar/reqwest |
| `ring` | `0.17.14` | Apache-2.0 AND ISC | https://github.com/briansmith/ring |
| `rusqlite` | `0.44.0` | MIT | https://github.com/rusqlite/rusqlite |
| `rustc-hash` | `2.1.5` | Apache-2.0 OR MIT | https://github.com/rust-lang/rustc-hash |
| `rustc_version` | `0.4.1` | MIT OR Apache-2.0 | https://github.com/djc/rustc-version-rs |
| `rustls` | `0.23.49` | Apache-2.0 OR ISC OR MIT | https://github.com/rustls/rustls |
| `rustls-native-certs` | `0.8.5` | Apache-2.0 OR ISC OR MIT | https://github.com/rustls/rustls-native-certs |
| `rustls-pki-types` | `1.16.0` | MIT OR Apache-2.0 | https://github.com/rustls/pki-types |
| `rustls-platform-verifier` | `0.7.1` | MIT OR Apache-2.0 | https://github.com/rustls/rustls-platform-verifier |
| `rustls-platform-verifier-android` | `0.2.0` | MIT OR Apache-2.0 | https://github.com/rustls/rustls-platform-verifier |
| `rustls-webpki` | `0.103.17` | ISC | https://github.com/rustls/webpki |
| `rustversion` | `1.0.23` | MIT OR Apache-2.0 | https://github.com/dtolnay/rustversion |
| `schannel` | `0.1.31` | MIT | https://github.com/steffengy/schannel-rs |
| `scopeguard` | `1.2.0` | MIT OR Apache-2.0 | https://github.com/bluss/scopeguard |
| `security-framework` | `3.7.0` | MIT OR Apache-2.0 | https://github.com/kornelski/rust-security-framework |
| `security-framework-sys` | `2.17.0` | MIT OR Apache-2.0 | https://github.com/kornelski/rust-security-framework |
| `semver` | `1.0.28` | MIT OR Apache-2.0 | https://github.com/dtolnay/semver |
| `serde` | `1.0.230` | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| `serde_core` | `1.0.230` | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| `serde_derive` | `1.0.230` | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| `serde_json` | `1.0.157` | MIT OR Apache-2.0 | https://github.com/serde-rs/json |
| `serde_spanned` | `1.1.3` | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `shlex` | `2.0.1` | MIT OR Apache-2.0 | https://github.com/comex/rust-shlex |
| `simd_cesu8` | `1.2.1` | Apache-2.0 OR MIT | https://github.com/seancroach/simd_cesu8 |
| `simdutf8` | `0.1.5` | MIT OR Apache-2.0 | https://github.com/rusticstuff/simdutf8 |
| `slab` | `0.4.12` | MIT | https://github.com/tokio-rs/slab |
| `smallvec` | `1.16.7` | MIT OR Apache-2.0 | https://github.com/smallvec/smallvec |
| `socket2` | `0.6.7` | MIT OR Apache-2.0 | https://github.com/rust-lang/socket2 |
| `stable_deref_trait` | `1.2.1` | MIT OR Apache-2.0 | https://github.com/storyyeller/stable_deref_trait |
| `subtle` | `2.6.1` | BSD-3-Clause | https://github.com/dalek-cryptography/subtle |
| `syn` | `2.0.119` | MIT OR Apache-2.0 | https://github.com/dtolnay/syn |
| `syn` | `3.0.10` | MIT OR Apache-2.0 | https://github.com/dtolnay/syn |
| `sync_wrapper` | `1.0.3` | Apache-2.0 | https://github.com/Actyx/sync_wrapper |
| `synstructure` | `0.14.0` | MIT | https://github.com/mystor/synstructure |
| `system-configuration` | `0.8.0` | MIT OR Apache-2.0 | https://github.com/mullvad/system-configuration-rs |
| `system-configuration-sys` | `0.6.0` | MIT OR Apache-2.0 | https://github.com/mullvad/system-configuration-rs |
| `thiserror` | `2.0.24` | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| `thiserror-impl` | `2.0.24` | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| `tinystr` | `0.8.5` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `tinyvec` | `1.13.3` | Zlib OR Apache-2.0 OR MIT | https://github.com/Lokathor/tinyvec |
| `tokio` | `1.55.1` | MIT | https://github.com/tokio-rs/tokio |
| `tokio-macros` | `2.7.2` | MIT | https://github.com/tokio-rs/tokio |
| `tokio-rustls` | `0.26.6` | MIT OR Apache-2.0 | https://github.com/rustls/tokio-rustls |
| `tokio-util` | `0.7.20` | MIT | https://github.com/tokio-rs/tokio |
| `toml` | `1.2.3+spec-1.1.0` | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `toml_datetime` | `1.1.3+spec-1.1.0` | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `toml_parser` | `1.1.7+spec-1.1.0` | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `toml_writer` | `1.2.0+spec-1.1.0` | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `tower` | `0.5.3` | MIT | https://github.com/tower-rs/tower |
| `tower-http` | `0.6.11` | MIT | https://github.com/tower-rs/tower-http |
| `tower-layer` | `0.3.3` | MIT | https://github.com/tower-rs/tower |
| `tower-service` | `0.3.3` | MIT | https://github.com/tower-rs/tower |
| `tracing` | `0.1.45` | MIT | https://github.com/tokio-rs/tracing |
| `tracing-core` | `0.1.37` | MIT | https://github.com/tokio-rs/tracing |
| `try-lock` | `0.2.5` | MIT | https://github.com/seanmonstar/try-lock |
| `unicode-ident` | `1.0.27` | (MIT OR Apache-2.0) AND Unicode-3.0 | https://github.com/dtolnay/unicode-ident |
| `untrusted` | `0.9.0` | ISC | https://github.com/briansmith/untrusted |
| `url` | `2.5.9` | MIT OR Apache-2.0 | https://github.com/servo/rust-url |
| `utf8_iter` | `1.1.0` | Apache-2.0 OR MIT | https://github.com/hsivonen/utf8_iter |
| `utf_types` | `1.0.0` | Apache-2.0 OR MIT | https://github.com/hsivonen/utf_types |
| `vcpkg` | `0.2.15` | MIT/Apache-2.0 | https://github.com/mcgoo/vcpkg-rs |
| `want` | `0.3.2` | MIT | https://github.com/seanmonstar/want |
| `wasi` | `0.11.1+wasi-snapshot-preview1` | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wasi |
| `wasm-bindgen` | `0.2.131` | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen |
| `wasm-bindgen-futures` | `0.4.81` | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/futures |
| `wasm-bindgen-macro` | `0.2.131` | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/macro |
| `wasm-bindgen-macro-support` | `0.2.131` | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/main/crates/macro-support |
| `wasm-bindgen-shared` | `0.2.131` | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/shared |
| `wasm-streams` | `0.5.0` | MIT OR Apache-2.0 | https://github.com/MattiasBuelens/wasm-streams/ |
| `web-sys` | `0.3.108` | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/web-sys |
| `web-time` | `1.1.0` | MIT OR Apache-2.0 | https://github.com/daxpedda/web-time |
| `webpki-root-certs` | `1.0.12` | CDLA-Permissive-2.0 | https://github.com/rustls/webpki-roots |
| `windows` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-collections` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-core` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-future` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-implement` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-interface` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-link` | `0.100.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-link` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-link` | `0.2.1` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-numerics` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-reference` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-registry` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-result` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-strings` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-sys` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-sys` | `0.52.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-sys` | `0.61.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-targets` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-threading` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-time` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_aarch64_gnullvm` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_aarch64_msvc` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_i686_gnu` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_i686_gnullvm` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_i686_msvc` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_x86_64_gnu` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_x86_64_gnullvm` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_x86_64_msvc` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `winnow` | `1.0.5` | MIT | https://github.com/winnow-rs/winnow |
| `writeable` | `0.6.4` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `yoke` | `0.8.4` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `yoke-derive` | `0.8.4` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `zerofrom` | `0.1.8` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `zerofrom-derive` | `0.1.8` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `zeroize` | `1.9.2` | Apache-2.0 OR MIT | https://github.com/RustCrypto/utils |
| `zerotrie` | `0.2.5` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `zerovec` | `0.11.9` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `zerovec-derive` | `0.11.7` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `zmij` | `1.0.23` | MIT | https://github.com/dtolnay/zmij |

## 2. Tauri Desktop Rust Workspace (`apps/desktop/src-tauri/Cargo.lock`)

| Crate | Version | License | Repository |
| --- | --- | --- | --- |
| `adler2` | `2.0.1` | 0BSD OR MIT OR Apache-2.0 | https://github.com/oyvindln/adler2 |
| `aho-corasick` | `1.1.5` | Unlicense OR MIT | https://github.com/BurntSushi/aho-corasick |
| `alloc-no-stdlib` | `3.0.0` | BSD-3-Clause | https://github.com/dropbox/rust-alloc-no-stdlib |
| `alloc-stdlib` | `0.3.0` | BSD-3-Clause | https://github.com/dropbox/rust-alloc-no-stdlib |
| `alsa` | `0.11.0` | Apache-2.0/MIT | https://github.com/diwic/alsa-rs |
| `alsa-sys` | `0.4.0` | MIT | https://github.com/diwic/alsa-sys |
| `android_system_properties` | `0.1.7` | MIT OR Apache-2.0 | https://github.com/nical/android_system_properties |
| `anyhow` | `1.0.105` | MIT OR Apache-2.0 | https://github.com/dtolnay/anyhow |
| `async-broadcast` | `0.7.2` | MIT OR Apache-2.0 | https://github.com/smol-rs/async-broadcast |
| `async-channel` | `2.5.0` | Apache-2.0 OR MIT | https://github.com/smol-rs/async-channel |
| `async-executor` | `1.14.1` | Apache-2.0 OR MIT | https://github.com/smol-rs/async-executor |
| `async-io` | `2.7.0` | Apache-2.0 OR MIT | https://github.com/smol-rs/async-io |
| `async-lock` | `3.5.0` | Apache-2.0 OR MIT | https://github.com/smol-rs/async-lock |
| `async-process` | `2.6.0` | Apache-2.0 OR MIT | https://github.com/smol-rs/async-process |
| `async-recursion` | `1.2.0` | MIT OR Apache-2.0 | https://github.com/dcchut/async-recursion |
| `async-signal` | `0.2.15` | Apache-2.0 OR MIT | https://github.com/smol-rs/async-signal |
| `async-task` | `4.8.0` | Apache-2.0 OR MIT | https://github.com/smol-rs/async-task |
| `async-trait` | `0.1.92` | MIT OR Apache-2.0 | https://github.com/dtolnay/async-trait |
| `atk` | `0.19.0` | MIT | https://github.com/gtk-rs/gtk3-rs |
| `atk-sys` | `0.19.0` | MIT | https://github.com/gtk-rs/gtk3-rs |
| `atomic-waker` | `1.1.2` | Apache-2.0 OR MIT | https://github.com/smol-rs/atomic-waker |
| `auto-launch` | `0.6.1` | MIT | https://github.com/zzzgydi/auto-launch.git |
| `autocfg` | `1.5.2` | Apache-2.0 OR MIT | https://github.com/cuviper/autocfg |
| `aws-lc-rs` | `1.20.0` | ISC AND (Apache-2.0 OR ISC) | https://github.com/aws/aws-lc-rs |
| `aws-lc-sys` | `0.48.0` | ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0) | https://github.com/aws/aws-lc-rs |
| `base64` | `0.21.7` | MIT OR Apache-2.0 | https://github.com/marshallpierce/rust-base64 |
| `base64` | `0.23.1` | MIT OR Apache-2.0 | https://github.com/marshallpierce/rust-base64 |
| `bit-set` | `0.11.1` | Apache-2.0 OR MIT | https://github.com/contain-rs/bit-vec |
| `bit-set` | `0.8.0` | Apache-2.0 OR MIT | https://github.com/contain-rs/bit-set |
| `bit-vec` | `0.10.2` | Apache-2.0 OR MIT | https://github.com/contain-rs/bit-vec |
| `bit-vec` | `0.8.0` | Apache-2.0 OR MIT | https://github.com/contain-rs/bit-vec |
| `bitflags` | `2.13.2` | MIT OR Apache-2.0 | https://github.com/bitflags/bitflags |
| `block-buffer` | `0.12.3` | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils |
| `block2` | `0.6.2` | MIT | https://github.com/madsmtm/objc2 |
| `blocking` | `1.7.0` | Apache-2.0 OR MIT | https://github.com/smol-rs/blocking |
| `brotli` | `9.1.6` | BSD-3-Clause AND MIT | https://github.com/dropbox/rust-brotli |
| `brotli-decompressor` | `6.4.2` | BSD-3-Clause/MIT | https://github.com/dropbox/rust-brotli-decompressor |
| `bumpalo` | `3.20.4` | MIT OR Apache-2.0 | https://github.com/fitzgen/bumpalo |
| `byteorder` | `1.5.1` | Unlicense OR MIT | https://github.com/BurntSushi/byteorder |
| `bytes` | `1.12.2` | MIT | https://github.com/tokio-rs/bytes |
| `cairo-rs` | `0.22.11` | MIT | https://github.com/gtk-rs/gtk-rs-core |
| `cairo-sys-rs` | `0.22.9` | MIT | https://github.com/gtk-rs/gtk-rs-core |
| `camino` | `1.2.6` | MIT OR Apache-2.0 | https://github.com/camino-rs/camino |
| `cargo-platform` | `0.3.3` | MIT OR Apache-2.0 | https://github.com/rust-lang/cargo |
| `cargo_metadata` | `0.23.1` | MIT | https://github.com/oli-obk/cargo_metadata |
| `cargo_toml` | `1.0.1` | Apache-2.0 OR MIT | https://gitlab.com/lib.rs/cargo_toml |
| `cc` | `1.15.0` | MIT OR Apache-2.0 | https://github.com/rust-lang/cc-rs |
| `cesu8` | `1.1.0` | Apache-2.0/MIT | https://github.com/emk/cesu8-rs |
| `cfb` | `0.14.0` | MIT | https://github.com/mdsteele/rust-cfb |
| `cfg-expr` | `0.20.11` | MIT OR Apache-2.0 | https://github.com/EmbarkStudios/cfg-expr |
| `cfg-if` | `1.0.5` | MIT OR Apache-2.0 | https://github.com/rust-lang/cfg-if |
| `cfg_aliases` | `0.2.2` | MIT | https://github.com/katharostech/cfg_aliases |
| `chacha20` | `0.10.2` | MIT OR Apache-2.0 | https://github.com/RustCrypto/stream-ciphers |
| `cmake` | `0.1.58` | MIT OR Apache-2.0 | https://github.com/rust-lang/cmake-rs |
| `combine` | `4.6.10` | MIT | https://github.com/Marwes/combine |
| `concurrent-queue` | `2.5.0` | Apache-2.0 OR MIT | https://github.com/smol-rs/concurrent-queue |
| `const-oid` | `0.10.3` | Apache-2.0 OR MIT | https://github.com/RustCrypto/formats |
| `constant_time_eq` | `0.6.2` | CC0-1.0 OR MIT-0 OR Apache-2.0 | https://codeberg.org/cesarb/constant_time_eq |
| `cookie` | `0.18.4` | MIT OR Apache-2.0 | https://github.com/SergioBenitez/cookie-rs |
| `core-foundation` | `0.10.1` | MIT OR Apache-2.0 | https://github.com/servo/core-foundation-rs |
| `core-foundation-sys` | `0.8.7` | MIT OR Apache-2.0 | https://github.com/servo/core-foundation-rs |
| `core-graphics` | `0.25.0` | MIT OR Apache-2.0 | https://github.com/servo/core-foundation-rs |
| `core-graphics-types` | `0.2.0` | MIT OR Apache-2.0 | https://github.com/servo/core-foundation-rs |
| `core_detect` | `1.0.0` | MIT/Apache-2.0 | https://github.com/thomcc/core_detect |
| `coreaudio-rs` | `0.14.2` | MIT/Apache-2.0 | https://github.com/RustAudio/coreaudio-rs.git |
| `cpal` | `0.18.2` | Apache-2.0 | https://github.com/RustAudio/cpal |
| `cpufeatures` | `0.3.2` | MIT OR Apache-2.0 | https://github.com/RustCrypto/utils |
| `crc32fast` | `1.5.6` | MIT OR Apache-2.0 | https://github.com/srijs/rust-crc32fast |
| `crossbeam-channel` | `0.5.17` | MIT OR Apache-2.0 | https://github.com/crossbeam-rs/crossbeam |
| `crossbeam-utils` | `0.8.23` | MIT OR Apache-2.0 | https://github.com/crossbeam-rs/crossbeam |
| `crypto-common` | `0.2.2` | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits |
| `cssparser` | `0.38.0` | MPL-2.0 | https://github.com/servo/rust-cssparser |
| `cssparser-macros` | `0.7.1` | MPL-2.0 | https://github.com/servo/rust-cssparser |
| `ctor` | `1.0.15` | Apache-2.0 OR MIT | https://github.com/mmastrac/linktime |
| `darling` | `0.24.1` | MIT | https://github.com/TedDriggs/darling |
| `darling_core` | `0.24.1` | MIT | https://github.com/TedDriggs/darling |
| `darling_macro` | `0.24.1` | MIT | https://github.com/TedDriggs/darling |
| `dasp_sample` | `0.11.0` | MIT OR Apache-2.0 | https://github.com/rustaudio/sample.git |
| `dbus` | `0.9.12` | Apache-2.0/MIT | https://github.com/diwic/dbus-rs |
| `deranged` | `0.5.9` | MIT OR Apache-2.0 | https://github.com/jhpratt/deranged |
| `derive_more` | `2.1.1` | MIT | https://github.com/JelteF/derive_more |
| `derive_more-impl` | `2.1.1` | MIT | https://github.com/JelteF/derive_more |
| `digest` | `0.11.3` | MIT OR Apache-2.0 | https://github.com/RustCrypto/traits |
| `dirs` | `6.0.0` | MIT OR Apache-2.0 | https://github.com/soc/dirs-rs |
| `dirs` | `7.0.0` | MIT OR Apache-2.0 | https://codeberg.org/dirs/dirs-rs |
| `dirs-sys` | `0.5.0` | MIT OR Apache-2.0 | https://github.com/dirs-dev/dirs-sys-rs |
| `dispatch2` | `0.3.1` | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `displaydoc` | `0.2.7` | MIT OR Apache-2.0 | https://github.com/yaahc/displaydoc |
| `dlopen2` | `0.8.2` | MIT | https://github.com/OpenByteDev/dlopen2 |
| `dlopen2_derive` | `0.4.3` | MIT | https://github.com/OpenByteDev/dlopen2 |
| `dom_query` | `0.30.1` | MIT | https://github.com/niklak/dom_query |
| `dpi` | `0.1.2` | Apache-2.0 AND MIT | https://github.com/rust-windowing/winit |
| `dtoa` | `1.0.11` | MIT OR Apache-2.0 | https://github.com/dtolnay/dtoa |
| `dtoa-short` | `0.3.5` | MPL-2.0 | https://github.com/upsuper/dtoa-short |
| `dunce` | `1.0.5` | CC0-1.0 OR MIT-0 OR Apache-2.0 | https://gitlab.com/kornelski/dunce |
| `dyn-clone` | `1.0.20` | MIT OR Apache-2.0 | https://github.com/dtolnay/dyn-clone |
| `embed-resource` | `3.0.12` | MIT | https://github.com/nabijaczleweli/rust-embed-resource |
| `embed_plist` | `1.2.2` | MIT OR Apache-2.0 | https://github.com/nvzqz/embed-plist-rs |
| `encoding_rs` | `0.8.44` | (Apache-2.0 OR MIT) AND BSD-3-Clause | https://github.com/hsivonen/encoding_rs |
| `endi` | `1.1.1` | MIT | https://github.com/zeenix/endi |
| `enumflags2` | `0.7.12` | MIT OR Apache-2.0 | https://github.com/meithecatte/enumflags2 |
| `enumflags2_derive` | `0.7.12` | MIT OR Apache-2.0 | https://github.com/meithecatte/enumflags2 |
| `equivalent` | `1.0.3` | Apache-2.0 OR MIT | https://github.com/indexmap-rs/equivalent |
| `erased-serde` | `0.4.12` | MIT OR Apache-2.0 | https://github.com/dtolnay/erased-serde |
| `errno` | `0.3.15` | MIT OR Apache-2.0 | https://github.com/lambda-fairy/rust-errno |
| `event-listener` | `5.4.2` | Apache-2.0 OR MIT | https://github.com/smol-rs/event-listener |
| `event-listener-strategy` | `0.5.4` | Apache-2.0 OR MIT | https://github.com/smol-rs/event-listener-strategy |
| `fallible-iterator` | `0.3.0` | MIT/Apache-2.0 | https://github.com/sfackler/rust-fallible-iterator |
| `fallible-streaming-iterator` | `0.1.9` | MIT/Apache-2.0 | https://github.com/sfackler/fallible-streaming-iterator |
| `fancy-regex` | `0.22.0` | MIT | https://github.com/fancy-regex/fancy-regex |
| `fastrand` | `2.5.0` | Apache-2.0 OR MIT | https://github.com/smol-rs/fastrand |
| `fdeflate` | `0.3.7` | MIT OR Apache-2.0 | https://github.com/image-rs/fdeflate |
| `field-offset` | `0.3.7` | MIT OR Apache-2.0 | https://github.com/Diggsey/rust-field-offset |
| `filetime` | `0.2.30` | MIT/Apache-2.0 | https://github.com/alexcrichton/filetime |
| `find-msvc-tools` | `0.1.18` | MIT OR Apache-2.0 | https://github.com/rust-lang/cc-rs |
| `flate2` | `1.1.11` | MIT OR Apache-2.0 | https://github.com/rust-lang/flate2-rs |
| `fnv` | `1.0.7` | Apache-2.0 / MIT | https://github.com/servo/rust-fnv |
| `foldhash` | `0.2.0` | Zlib | https://github.com/orlp/foldhash |
| `foreign-types` | `0.5.0` | MIT/Apache-2.0 | https://github.com/sfackler/foreign-types |
| `foreign-types-macros` | `0.2.4` | MIT/Apache-2.0 | https://github.com/sfackler/foreign-types |
| `foreign-types-shared` | `0.3.1` | MIT/Apache-2.0 | https://github.com/sfackler/foreign-types |
| `form_urlencoded` | `1.2.3` | MIT OR Apache-2.0 | https://github.com/servo/rust-url |
| `futures-channel` | `0.3.34` | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-core` | `0.3.34` | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-executor` | `0.3.34` | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-io` | `0.3.34` | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-lite` | `2.7.0` | Apache-2.0 OR MIT | https://github.com/smol-rs/futures-lite |
| `futures-macro` | `0.3.34` | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-sink` | `0.3.34` | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-task` | `0.3.34` | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `futures-util` | `0.3.34` | MIT OR Apache-2.0 | https://github.com/rust-lang/futures-rs |
| `gdk` | `0.19.0` | MIT | https://github.com/gtk-rs/gtk3-rs |
| `gdk-pixbuf` | `0.22.11` | MIT | https://github.com/gtk-rs/gtk-rs-core |
| `gdk-pixbuf-sys` | `0.22.9` | MIT | https://github.com/gtk-rs/gtk-rs-core |
| `gdk-sys` | `0.19.0` | MIT | https://github.com/gtk-rs/gtk3-rs |
| `gdkwayland-sys` | `0.19.0` | MIT | https://github.com/gtk-rs/gtk3-rs |
| `gdkx11` | `0.19.0` | MIT | https://github.com/gtk-rs/gtk3-rs |
| `gdkx11-sys` | `0.19.0` | MIT | https://github.com/gtk-rs/gtk3-rs |
| `getrandom` | `0.2.17` | MIT OR Apache-2.0 | https://github.com/rust-random/getrandom |
| `getrandom` | `0.3.4` | MIT OR Apache-2.0 | https://github.com/rust-random/getrandom |
| `getrandom` | `0.4.4` | MIT OR Apache-2.0 | https://github.com/rust-random/getrandom |
| `gio` | `0.22.11` | MIT | https://github.com/gtk-rs/gtk-rs-core |
| `gio-sys` | `0.22.11` | MIT | https://github.com/gtk-rs/gtk-rs-core |
| `glib` | `0.22.11` | MIT | https://github.com/gtk-rs/gtk-rs-core |
| `glib-macros` | `0.22.11` | MIT | https://github.com/gtk-rs/gtk-rs-core |
| `glib-sys` | `0.22.11` | MIT | https://github.com/gtk-rs/gtk-rs-core |
| `glob` | `0.3.4` | MIT OR Apache-2.0 | https://github.com/rust-lang/glob |
| `gobject-sys` | `0.22.9` | MIT | https://github.com/gtk-rs/gtk-rs-core |
| `gtk` | `0.19.0` | MIT | https://github.com/gtk-rs/gtk3-rs |
| `gtk-sys` | `0.19.0` | MIT | https://github.com/gtk-rs/gtk3-rs |
| `gtk3-macros` | `0.19.0` | MIT | https://github.com/gtk-rs/gtk3-rs |
| `h2` | `0.4.21` | MIT | https://github.com/hyperium/h2 |
| `hashbrown` | `0.12.3` | MIT OR Apache-2.0 | https://github.com/rust-lang/hashbrown |
| `hashbrown` | `0.17.2` | MIT OR Apache-2.0 | https://github.com/rust-lang/hashbrown |
| `heck` | `0.5.0` | MIT OR Apache-2.0 | https://github.com/withoutboats/heck |
| `hermit-abi` | `0.5.3` | MIT OR Apache-2.0 | https://github.com/hermit-os/hermit-rs |
| `hex` | `0.4.3` | MIT OR Apache-2.0 | https://github.com/KokaKiwi/rust-hex |
| `html5ever` | `0.40.1` | MIT OR Apache-2.0 | https://github.com/servo/html5ever |
| `http` | `1.6.0` | MIT OR Apache-2.0 | https://github.com/hyperium/http |
| `http-body` | `1.1.0` | MIT | https://github.com/hyperium/http-body |
| `http-body-util` | `0.1.5` | MIT | https://github.com/hyperium/http-body |
| `httparse` | `1.10.1` | MIT OR Apache-2.0 | https://github.com/seanmonstar/httparse |
| `hybrid-array` | `0.4.16` | MIT OR Apache-2.0 | https://github.com/RustCrypto/hybrid-array |
| `hyper` | `1.13.1` | MIT | https://github.com/hyperium/hyper |
| `hyper-rustls` | `0.27.11` | Apache-2.0 OR ISC OR MIT | https://github.com/rustls/hyper-rustls |
| `hyper-util` | `0.1.22` | MIT | https://github.com/hyperium/hyper-util |
| `ico` | `0.6.0` | MIT | https://github.com/mdsteele/rust-ico |
| `icu_collections` | `2.4.0` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_locale_core` | `2.4.0` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_normalizer` | `2.4.0` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_normalizer_data` | `2.4.0` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_properties` | `2.4.0` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_properties_data` | `2.4.0` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `icu_provider` | `2.4.0` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `ident_case` | `1.0.1` | MIT/Apache-2.0 | https://github.com/TedDriggs/ident_case |
| `idna` | `1.1.0` | MIT OR Apache-2.0 | https://github.com/servo/rust-url/ |
| `idna_adapter` | `1.2.2` | Apache-2.0 OR MIT | https://github.com/hsivonen/idna_adapter |
| `indexmap` | `1.9.3` | Apache-2.0 OR MIT | https://github.com/bluss/indexmap |
| `indexmap` | `2.15.0` | Apache-2.0 OR MIT | https://github.com/indexmap-rs/indexmap |
| `infer` | `0.22.0` | MIT | https://github.com/bojand/infer |
| `ipnet` | `2.12.3` | MIT OR Apache-2.0 | https://github.com/krisprice/ipnet |
| `itoa` | `1.0.19` | MIT OR Apache-2.0 | https://github.com/dtolnay/itoa |
| `javascriptcore-rs` | `2.1.0` | MIT | https://github.com/tauri-apps/javascriptcore-rs |
| `javascriptcore-rs-sys` | `2.1.0` | MIT | https://github.com/tauri-apps/javascriptcore-rs |
| `jni` | `0.21.1` | MIT/Apache-2.0 | https://github.com/jni-rs/jni-rs |
| `jni` | `0.22.5` | MIT OR Apache-2.0 | https://github.com/jni-rs/jni-rs |
| `jni-macros` | `0.22.5` | MIT OR Apache-2.0 | https://github.com/jni-rs/jni-rs |
| `jni-sys` | `0.3.1` | MIT OR Apache-2.0 | https://github.com/jni-rs/jni-sys |
| `jni-sys` | `0.4.1` | MIT OR Apache-2.0 | https://github.com/jni-rs/jni-sys |
| `jni-sys-macros` | `0.4.1` | MIT OR Apache-2.0 | https://github.com/jni-rs/jni-sys |
| `jobserver` | `0.1.36` | MIT OR Apache-2.0 | https://github.com/rust-lang/jobserver-rs |
| `js-sys` | `0.3.107` | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/js-sys |
| `json-patch` | `5.0.0` | MIT/Apache-2.0 | https://github.com/idubrov/json-patch |
| `jsonptr` | `0.8.2` | MIT OR Apache-2.0 | https://github.com/chanced/jsonptr |
| `keyboard-types` | `0.8.3` | MIT OR Apache-2.0 | https://github.com/rust-windowing/keyboard-types |
| `libappindicator` | `0.10.0` | Apache-2.0 OR MIT | - |
| `libappindicator-sys` | `0.10.0` | Apache-2.0 OR MIT | - |
| `libc` | `0.2.192` | MIT OR Apache-2.0 | https://github.com/rust-lang/libc |
| `libdbus-sys` | `0.2.7` | Apache-2.0/MIT | https://github.com/diwic/dbus-rs |
| `libloading` | `0.9.1` | ISC | https://github.com/nagisa/rust_libloading/ |
| `libredox` | `0.1.25` | MIT | https://gitlab.redox-os.org/redox-os/libredox.git |
| `libsqlite3-sys` | `0.41.0` | MIT | https://github.com/rusqlite/rusqlite |
| `link-section` | `0.19.5` | Apache-2.0 OR MIT | https://github.com/mmastrac/linktime |
| `linux-raw-sys` | `0.12.1` | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/sunfishcode/linux-raw-sys |
| `litemap` | `0.8.3` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `lock_api` | `0.4.14` | MIT OR Apache-2.0 | https://github.com/Amanieu/parking_lot |
| `log` | `0.4.35` | MIT OR Apache-2.0 | https://github.com/rust-lang/log |
| `lru-slab` | `0.1.3` | MIT OR Apache-2.0 OR Zlib | https://github.com/Ralith/lru-slab |
| `mach2` | `0.6.0` | BSD-2-Clause OR MIT OR Apache-2.0 | https://github.com/JohnTitor/mach2 |
| `markup5ever` | `0.40.0` | MIT OR Apache-2.0 | https://github.com/servo/html5ever |
| `memchr` | `2.8.4` | Unlicense OR MIT | https://github.com/BurntSushi/memchr |
| `memoffset` | `0.9.1` | MIT | https://github.com/Gilnaa/memoffset |
| `mime` | `0.3.18` | MIT OR Apache-2.0 | https://github.com/hyperium/mime |
| `minisign-verify` | `0.3.2` | MIT | https://github.com/jedisct1/rust-minisign-verify |
| `miniz_oxide` | `0.8.9` | MIT OR Zlib OR Apache-2.0 | https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide |
| `miniz_oxide` | `0.9.1` | MIT OR Zlib OR Apache-2.0 | https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide |
| `mio` | `1.2.6` | MIT | https://github.com/tokio-rs/mio |
| `muda` | `0.22.3` | Apache-2.0 OR MIT | https://github.com/tauri-apps/muda |
| `multiversion_no_op` | `1.0.0` | Apache-2.0 OR MIT | https://github.com/hsivonen/multiversion_no_op |
| `ndk` | `0.9.0` | MIT OR Apache-2.0 | https://github.com/rust-mobile/ndk |
| `ndk-context` | `0.1.1` | MIT OR Apache-2.0 | https://github.com/rust-windowing/android-ndk-rs |
| `ndk-sys` | `0.6.0+11769913` | MIT OR Apache-2.0 | https://github.com/rust-mobile/ndk |
| `new_debug_unreachable` | `1.0.6` | MIT | https://github.com/mbrubeck/rust-debug-unreachable |
| `nix` | `0.31.4` | MIT | https://github.com/nix-rust/nix |
| `num-conv` | `0.2.2` | MIT OR Apache-2.0 | https://github.com/jhpratt/num-conv |
| `num-derive` | `0.4.2` | MIT OR Apache-2.0 | https://github.com/rust-num/num-derive |
| `num-traits` | `0.2.19` | MIT OR Apache-2.0 | https://github.com/rust-num/num-traits |
| `num_enum` | `0.7.6` | BSD-3-Clause OR MIT OR Apache-2.0 | https://github.com/illicitonion/num_enum |
| `num_enum_derive` | `0.7.6` | BSD-3-Clause OR MIT OR Apache-2.0 | https://github.com/illicitonion/num_enum |
| `objc2` | `0.6.5` | MIT | https://github.com/madsmtm/objc2 |
| `objc2-app-kit` | `0.3.2` | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-audio-toolbox` | `0.3.2` | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-avf-audio` | `0.3.2` | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-cloud-kit` | `0.3.2` | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-core-audio` | `0.3.2` | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-core-audio-types` | `0.3.2` | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-core-data` | `0.3.2` | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-core-foundation` | `0.3.2` | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-core-graphics` | `0.3.2` | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-core-image` | `0.3.2` | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-core-location` | `0.3.2` | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-core-text` | `0.3.2` | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-encode` | `4.1.0` | MIT | https://github.com/madsmtm/objc2 |
| `objc2-exception-helper` | `0.1.1` | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-foundation` | `0.3.2` | MIT | https://github.com/madsmtm/objc2 |
| `objc2-io-surface` | `0.3.2` | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-osa-kit` | `0.3.2` | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-quartz-core` | `0.3.2` | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-security` | `0.3.2` | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-service-management` | `0.3.2` | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-ui-kit` | `0.3.2` | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-user-notifications` | `0.3.2` | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `objc2-web-kit` | `0.3.2` | Zlib OR Apache-2.0 OR MIT | https://github.com/madsmtm/objc2 |
| `once_cell` | `1.21.4` | MIT OR Apache-2.0 | https://github.com/matklad/once_cell |
| `openssl-probe` | `0.2.2` | MIT OR Apache-2.0 | https://github.com/rustls/openssl-probe |
| `option-ext` | `0.2.0` | MPL-2.0 | https://github.com/soc/option-ext.git |
| `ordered-stream` | `0.2.1` | MIT OR Apache-2.0 | https://github.com/z-galaxy/ordered-stream |
| `os_info` | `3.15.0` | MIT | https://github.com/stanislav-tkach/os_info |
| `osakit` | `0.3.1` | MIT OR Apache-2.0 | https://github.com/mdevils/rust-osakit |
| `pango` | `0.22.9` | MIT | https://github.com/gtk-rs/gtk-rs-core |
| `pango-sys` | `0.22.11` | MIT | https://github.com/gtk-rs/gtk-rs-core |
| `parking` | `2.2.1` | Apache-2.0 OR MIT | https://github.com/smol-rs/parking |
| `parking_lot` | `0.12.5` | MIT OR Apache-2.0 | https://github.com/Amanieu/parking_lot |
| `parking_lot_core` | `0.9.12` | MIT OR Apache-2.0 | https://github.com/Amanieu/parking_lot |
| `percent-encoding` | `2.3.2` | MIT OR Apache-2.0 | https://github.com/servo/rust-url/ |
| `phf` | `0.14.0` | MIT | https://github.com/rust-phf/rust-phf |
| `phf_codegen` | `0.14.0` | MIT | https://github.com/rust-phf/rust-phf |
| `phf_generator` | `0.14.0` | MIT | https://github.com/rust-phf/rust-phf |
| `phf_macros` | `0.14.0` | MIT | https://github.com/rust-phf/rust-phf |
| `phf_shared` | `0.14.0` | MIT | https://github.com/rust-phf/rust-phf |
| `pin-project-lite` | `0.2.19` | Apache-2.0 OR MIT | https://github.com/taiki-e/pin-project-lite |
| `piper` | `0.2.5` | MIT OR Apache-2.0 | https://github.com/smol-rs/piper |
| `pkg-config` | `0.3.34` | MIT OR Apache-2.0 | https://github.com/rust-lang/pkg-config-rs |
| `plist` | `1.11.0` | MIT | https://github.com/ebarnard/rust-plist/ |
| `png` | `0.18.1` | MIT OR Apache-2.0 | https://github.com/image-rs/image-png |
| `polling` | `3.12.0` | Apache-2.0 OR MIT | https://github.com/smol-rs/polling |
| `potential_utf` | `0.1.6` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `powerfmt` | `0.2.1` | MIT OR Apache-2.0 | https://github.com/jhpratt/powerfmt |
| `precomputed-hash` | `0.1.1` | MIT | https://github.com/emilio/precomputed-hash |
| `proc-macro-crate` | `3.5.0` | MIT OR Apache-2.0 | https://github.com/bkchr/proc-macro-crate |
| `proc-macro2` | `1.0.107` | MIT OR Apache-2.0 | https://github.com/dtolnay/proc-macro2 |
| `quick-xml` | `0.42.0` | MIT | https://github.com/tafia/quick-xml |
| `quinn` | `0.11.12` | MIT OR Apache-2.0 | https://github.com/quinn-rs/quinn |
| `quinn-proto` | `0.11.19` | MIT OR Apache-2.0 | https://github.com/quinn-rs/quinn |
| `quinn-udp` | `0.5.16` | MIT OR Apache-2.0 | https://github.com/quinn-rs/quinn |
| `quote` | `1.0.47` | MIT OR Apache-2.0 | https://github.com/dtolnay/quote |
| `r-efi` | `5.3.0` | MIT OR Apache-2.0 OR LGPL-2.1-or-later | https://github.com/r-efi/r-efi |
| `r-efi` | `7.2.0` | MIT OR Apache-2.0 OR LGPL-2.1-or-later | https://github.com/r-efi/r-efi |
| `rand` | `0.10.5` | MIT OR Apache-2.0 | https://github.com/rust-random/rand |
| `rand_core` | `0.10.1` | MIT OR Apache-2.0 | https://github.com/rust-random/rand_core |
| `rand_pcg` | `0.10.3` | MIT OR Apache-2.0 | https://github.com/rust-random/rngs |
| `raw-window-handle` | `0.6.2` | MIT OR Apache-2.0 OR Zlib | https://github.com/rust-windowing/raw-window-handle |
| `redox_syscall` | `0.5.18` | MIT | https://gitlab.redox-os.org/redox-os/syscall |
| `redox_users` | `0.5.3` | MIT | https://gitlab.redox-os.org/redox-os/users |
| `regex` | `1.13.2` | MIT OR Apache-2.0 | https://github.com/rust-lang/regex |
| `regex-automata` | `0.4.19` | MIT OR Apache-2.0 | https://github.com/rust-lang/regex |
| `regex-syntax` | `0.8.12` | MIT OR Apache-2.0 | https://github.com/rust-lang/regex |
| `reqwest` | `0.13.5` | MIT OR Apache-2.0 | https://github.com/seanmonstar/reqwest |
| `ring` | `0.17.14` | Apache-2.0 AND ISC | https://github.com/briansmith/ring |
| `rusqlite` | `0.44.0` | MIT | https://github.com/rusqlite/rusqlite |
| `rustc-hash` | `2.1.5` | Apache-2.0 OR MIT | https://github.com/rust-lang/rustc-hash |
| `rustc_version` | `0.4.1` | MIT OR Apache-2.0 | https://github.com/djc/rustc-version-rs |
| `rustix` | `1.1.7` | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/rustix |
| `rustls` | `0.23.49` | Apache-2.0 OR ISC OR MIT | https://github.com/rustls/rustls |
| `rustls-native-certs` | `0.8.5` | Apache-2.0 OR ISC OR MIT | https://github.com/rustls/rustls-native-certs |
| `rustls-pki-types` | `1.16.0` | MIT OR Apache-2.0 | https://github.com/rustls/pki-types |
| `rustls-platform-verifier` | `0.7.1` | MIT OR Apache-2.0 | https://github.com/rustls/rustls-platform-verifier |
| `rustls-platform-verifier-android` | `0.2.0` | MIT OR Apache-2.0 | https://github.com/rustls/rustls-platform-verifier |
| `rustls-webpki` | `0.103.17` | ISC | https://github.com/rustls/webpki |
| `rustversion` | `1.0.23` | MIT OR Apache-2.0 | https://github.com/dtolnay/rustversion |
| `same-file` | `1.0.6` | Unlicense/MIT | https://github.com/BurntSushi/same-file |
| `schannel` | `0.1.31` | MIT | https://github.com/steffengy/schannel-rs |
| `schemars` | `0.8.22` | MIT | https://github.com/GREsau/schemars |
| `schemars_derive` | `0.8.22` | MIT | https://github.com/GREsau/schemars |
| `scopeguard` | `1.2.0` | MIT OR Apache-2.0 | https://github.com/bluss/scopeguard |
| `security-framework` | `3.7.0` | MIT OR Apache-2.0 | https://github.com/kornelski/rust-security-framework |
| `security-framework-sys` | `2.17.0` | MIT OR Apache-2.0 | https://github.com/kornelski/rust-security-framework |
| `selectors` | `0.41.0` | MPL-2.0 | https://github.com/servo/stylo |
| `semver` | `1.0.28` | MIT OR Apache-2.0 | https://github.com/dtolnay/semver |
| `serde` | `1.0.230` | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| `serde-untagged` | `0.1.9` | MIT OR Apache-2.0 | https://github.com/dtolnay/serde-untagged |
| `serde_core` | `1.0.230` | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| `serde_derive` | `1.0.230` | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| `serde_derive_internals` | `0.29.1` | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| `serde_json` | `1.0.157` | MIT OR Apache-2.0 | https://github.com/serde-rs/json |
| `serde_repr` | `0.1.21` | MIT OR Apache-2.0 | https://github.com/dtolnay/serde-repr |
| `serde_spanned` | `1.1.3` | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `serde_with` | `3.25.0` | MIT OR Apache-2.0 | https://github.com/jonasbb/serde_with/ |
| `serde_with_macros` | `3.25.0` | MIT OR Apache-2.0 | https://github.com/jonasbb/serde_with/ |
| `serialize-to-javascript` | `0.1.2` | MIT OR Apache-2.0 | https://github.com/chippers/serialize-to-javascript |
| `serialize-to-javascript-impl` | `0.1.2` | MIT OR Apache-2.0 | https://github.com/chippers/serialize-to-javascript |
| `servo_arc` | `0.5.0` | MIT OR Apache-2.0 | https://github.com/servo/stylo |
| `sha2` | `0.11.3` | MIT OR Apache-2.0 | https://github.com/RustCrypto/hashes |
| `shlex` | `2.0.1` | MIT OR Apache-2.0 | https://github.com/comex/rust-shlex |
| `signal-hook-registry` | `1.4.9` | MIT OR Apache-2.0 | https://github.com/vorner/signal-hook |
| `simd-adler32` | `0.3.10` | MIT | https://github.com/mcountryman/simd-adler32 |
| `simd_cesu8` | `1.2.1` | Apache-2.0 OR MIT | https://github.com/seancroach/simd_cesu8 |
| `simdutf8` | `0.1.5` | MIT OR Apache-2.0 | https://github.com/rusticstuff/simdutf8 |
| `siphasher` | `1.0.6` | MIT OR Apache-2.0 | https://github.com/jedisct1/rust-siphash |
| `slab` | `0.4.12` | MIT | https://github.com/tokio-rs/slab |
| `smallvec` | `1.16.7` | MIT OR Apache-2.0 | https://github.com/smallvec/smallvec |
| `smappservice-rs` | `0.1.3` | MIT | https://github.com/gethopp/smappservice-rs |
| `socket2` | `0.6.7` | MIT OR Apache-2.0 | https://github.com/rust-lang/socket2 |
| `soup3` | `0.9.0` | MIT | https://gitlab.gnome.org/World/Rust/soup3-rs |
| `soup3-sys` | `0.9.0` | MIT | https://gitlab.gnome.org/World/Rust/soup3-rs |
| `stable_deref_trait` | `1.2.1` | MIT OR Apache-2.0 | https://github.com/storyyeller/stable_deref_trait |
| `static_vcruntime` | `3.0.0` | MIT OR Apache-2.0 OR Zlib | https://github.com/ChrisDenton/static_vcruntime |
| `string_cache` | `0.11.0` | MIT OR Apache-2.0 | https://github.com/servo/string-cache |
| `string_cache_codegen` | `0.11.2` | MIT OR Apache-2.0 | https://github.com/servo/string-cache |
| `strsim` | `0.11.1` | MIT | https://github.com/rapidfuzz/strsim-rs |
| `subtle` | `2.6.1` | BSD-3-Clause | https://github.com/dalek-cryptography/subtle |
| `swift-rs` | `1.0.9` | MIT OR Apache-2.0 | https://github.com/Brendonovich/swift-rs |
| `syn` | `2.0.119` | MIT OR Apache-2.0 | https://github.com/dtolnay/syn |
| `syn` | `3.0.10` | MIT OR Apache-2.0 | https://github.com/dtolnay/syn |
| `sync_wrapper` | `1.0.3` | Apache-2.0 | https://github.com/Actyx/sync_wrapper |
| `synstructure` | `0.14.0` | MIT | https://github.com/mystor/synstructure |
| `system-configuration` | `0.8.0` | MIT OR Apache-2.0 | https://github.com/mullvad/system-configuration-rs |
| `system-configuration-sys` | `0.6.0` | MIT OR Apache-2.0 | https://github.com/mullvad/system-configuration-rs |
| `system-deps` | `7.0.8` | MIT OR Apache-2.0 | https://github.com/gdesmott/system-deps |
| `system-deps` | `9.0.1` | MIT OR Apache-2.0 | https://github.com/gdesmott/system-deps |
| `tao` | `0.38.0` | Apache-2.0 | https://github.com/tauri-apps/tao |
| `tao-macros` | `0.1.4` | MIT OR Apache-2.0 | https://github.com/tauri-apps/tao |
| `tar` | `0.4.47` | MIT OR Apache-2.0 | https://github.com/composefs/tar-rs |
| `target-lexicon` | `0.13.5` | Apache-2.0 WITH LLVM-exception | https://github.com/bytecodealliance/target-lexicon |
| `tauri` | `2.13.1` | Apache-2.0 OR MIT | https://github.com/tauri-apps/tauri |
| `tauri-build` | `2.8.1` | Apache-2.0 OR MIT | https://github.com/tauri-apps/tauri |
| `tauri-codegen` | `2.8.1` | Apache-2.0 OR MIT | https://github.com/tauri-apps/tauri |
| `tauri-macros` | `2.8.1` | Apache-2.0 OR MIT | https://github.com/tauri-apps/tauri |
| `tauri-plugin` | `2.8.1` | Apache-2.0 OR MIT | https://github.com/tauri-apps/tauri |
| `tauri-plugin-autostart` | `2.7.0` | Apache-2.0 OR MIT | https://github.com/tauri-apps/plugins-workspace |
| `tauri-plugin-single-instance` | `2.5.5` | Apache-2.0 OR MIT | https://github.com/tauri-apps/plugins-workspace |
| `tauri-plugin-updater` | `2.14.1` | Apache-2.0 OR MIT | https://github.com/tauri-apps/plugins-workspace |
| `tauri-runtime` | `2.13.1` | Apache-2.0 OR MIT | https://github.com/tauri-apps/tauri |
| `tauri-runtime-wry` | `2.14.0` | Apache-2.0 OR MIT | https://github.com/tauri-apps/tauri |
| `tauri-utils` | `2.11.1` | Apache-2.0 OR MIT | https://github.com/tauri-apps/tauri |
| `tauri-winres` | `0.3.7` | MIT | https://github.com/tauri-apps/winres |
| `tempfile` | `3.27.0` | MIT OR Apache-2.0 | https://github.com/Stebalien/tempfile |
| `tendril` | `0.5.1` | MIT OR Apache-2.0 | https://github.com/servo/html5ever |
| `thiserror` | `1.0.69` | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| `thiserror` | `2.0.24` | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| `thiserror-impl` | `1.0.69` | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| `thiserror-impl` | `2.0.24` | MIT OR Apache-2.0 | https://github.com/dtolnay/thiserror |
| `time` | `0.3.55` | MIT OR Apache-2.0 | https://github.com/time-rs/time |
| `time-core` | `0.1.9` | MIT OR Apache-2.0 | https://github.com/time-rs/time |
| `time-macros` | `0.2.32` | MIT OR Apache-2.0 | https://github.com/time-rs/time |
| `tinystr` | `0.8.5` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `tinyvec` | `1.13.3` | Zlib OR Apache-2.0 OR MIT | https://github.com/Lokathor/tinyvec |
| `tokio` | `1.55.1` | MIT | https://github.com/tokio-rs/tokio |
| `tokio-rustls` | `0.26.6` | MIT OR Apache-2.0 | https://github.com/rustls/tokio-rustls |
| `tokio-util` | `0.7.20` | MIT | https://github.com/tokio-rs/tokio |
| `toml` | `1.2.3+spec-1.1.0` | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `toml_datetime` | `1.1.3+spec-1.1.0` | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `toml_edit` | `0.25.22+spec-1.1.0` | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `toml_parser` | `1.1.7+spec-1.1.0` | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `toml_writer` | `1.2.0+spec-1.1.0` | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| `tower` | `0.5.3` | MIT | https://github.com/tower-rs/tower |
| `tower-http` | `0.6.11` | MIT | https://github.com/tower-rs/tower-http |
| `tower-layer` | `0.3.3` | MIT | https://github.com/tower-rs/tower |
| `tower-service` | `0.3.3` | MIT | https://github.com/tower-rs/tower |
| `tracing` | `0.1.45` | MIT | https://github.com/tokio-rs/tracing |
| `tracing-attributes` | `0.1.32` | MIT | https://github.com/tokio-rs/tracing |
| `tracing-core` | `0.1.37` | MIT | https://github.com/tokio-rs/tracing |
| `tray-icon` | `0.27.0` | MIT OR Apache-2.0 | https://github.com/tauri-apps/tray-icon |
| `try-lock` | `0.2.5` | MIT | https://github.com/seanmonstar/try-lock |
| `typed-path` | `0.13.0` | MIT OR Apache-2.0 | https://github.com/chipsenkbeil/typed-path |
| `typeid` | `1.0.3` | MIT OR Apache-2.0 | https://github.com/dtolnay/typeid |
| `typenum` | `1.20.1` | MIT OR Apache-2.0 | https://github.com/paholg/typenum |
| `uds_windows` | `1.2.1` | MIT | https://github.com/haraldh/rust_uds_windows |
| `unicode-ident` | `1.0.27` | (MIT OR Apache-2.0) AND Unicode-3.0 | https://github.com/dtolnay/unicode-ident |
| `unicode-segmentation` | `1.14.0` | MIT OR Apache-2.0 | https://github.com/unicode-rs/unicode-segmentation |
| `untrusted` | `0.9.0` | ISC | https://github.com/briansmith/untrusted |
| `url` | `2.5.9` | MIT OR Apache-2.0 | https://github.com/servo/rust-url |
| `urlpattern` | `0.6.0` | MIT | https://github.com/denoland/rust-urlpattern |
| `utf8_iter` | `1.1.0` | Apache-2.0 OR MIT | https://github.com/hsivonen/utf8_iter |
| `utf_types` | `1.0.0` | Apache-2.0 OR MIT | https://github.com/hsivonen/utf_types |
| `uuid` | `1.30.0` | Apache-2.0 OR MIT | https://github.com/uuid-rs/uuid |
| `vcpkg` | `0.2.15` | MIT/Apache-2.0 | https://github.com/mcgoo/vcpkg-rs |
| `version-compare` | `0.2.2` | MIT | https://gitlab.com/timvisee/version-compare |
| `version_check` | `0.9.5` | MIT/Apache-2.0 | https://github.com/SergioBenitez/version_check |
| `vswhom` | `0.1.0` | MIT | https://github.com/nabijaczleweli/vswhom.rs |
| `vswhom-sys` | `0.1.3` | MIT | https://github.com/nabijaczleweli/vswhom-sys.rs |
| `walkdir` | `2.5.1` | Unlicense/MIT | https://github.com/BurntSushi/walkdir |
| `want` | `0.3.2` | MIT | https://github.com/seanmonstar/want |
| `wasi` | `0.11.1+wasi-snapshot-preview1` | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wasi |
| `wasip2` | `1.0.4+wasi-0.2.12` | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wasi-rs |
| `wasm-bindgen` | `0.2.130` | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen |
| `wasm-bindgen-futures` | `0.4.80` | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/futures |
| `wasm-bindgen-macro` | `0.2.130` | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/macro |
| `wasm-bindgen-macro-support` | `0.2.130` | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/main/crates/macro-support |
| `wasm-bindgen-shared` | `0.2.130` | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/shared |
| `wasm-streams` | `0.5.0` | MIT OR Apache-2.0 | https://github.com/MattiasBuelens/wasm-streams/ |
| `web-sys` | `0.3.107` | MIT OR Apache-2.0 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/web-sys |
| `web-time` | `1.1.0` | MIT OR Apache-2.0 | https://github.com/daxpedda/web-time |
| `web_atoms` | `0.3.0` | MIT OR Apache-2.0 | https://github.com/servo/html5ever |
| `webkit2gtk` | `3.1.0` | MIT | https://github.com/tauri-apps/webkit2gtk-rs |
| `webkit2gtk-sys` | `3.1.0` | MIT | https://github.com/tauri-apps/webkit2gtk-rs |
| `webpki-root-certs` | `1.0.12` | CDLA-Permissive-2.0 | https://github.com/rustls/webpki-roots |
| `webview2-com` | `0.39.1` | MIT | https://github.com/wravery/webview2-rs |
| `webview2-com-macros` | `0.8.1` | MIT | https://github.com/wravery/webview2-rs |
| `webview2-com-sys` | `0.39.1` | MIT | https://github.com/wravery/webview2-rs |
| `winapi` | `0.3.9` | MIT/Apache-2.0 | https://github.com/retep998/winapi-rs |
| `winapi-i686-pc-windows-gnu` | `0.4.0` | MIT/Apache-2.0 | https://github.com/retep998/winapi-rs |
| `winapi-util` | `0.1.11` | Unlicense OR MIT | https://github.com/BurntSushi/winapi-util |
| `winapi-x86_64-pc-windows-gnu` | `0.4.0` | MIT/Apache-2.0 | https://github.com/retep998/winapi-rs |
| `window-vibrancy` | `0.8.1` | Apache-2.0 OR MIT | https://github.com/tauri-apps/tauri-plugin-vibrancy |
| `windows` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows` | `0.62.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-collections` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-collections` | `0.3.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-core` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-core` | `0.62.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-future` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-future` | `0.3.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-implement` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-implement` | `0.60.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-interface` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-interface` | `0.59.3` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-link` | `0.100.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-link` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-link` | `0.2.1` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-numerics` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-numerics` | `0.3.1` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-reference` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-registry` | `0.6.1` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-result` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-result` | `0.4.1` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-strings` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-strings` | `0.5.1` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-sys` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-sys` | `0.45.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-sys` | `0.52.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-sys` | `0.61.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-targets` | `0.42.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-targets` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-threading` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-threading` | `0.2.1` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-time` | `0.101.0` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-version` | `0.1.7` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_aarch64_gnullvm` | `0.42.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_aarch64_gnullvm` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_aarch64_msvc` | `0.42.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_aarch64_msvc` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_i686_gnu` | `0.42.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_i686_gnu` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_i686_gnullvm` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_i686_msvc` | `0.42.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_i686_msvc` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_x86_64_gnu` | `0.42.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_x86_64_gnu` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_x86_64_gnullvm` | `0.42.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_x86_64_gnullvm` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_x86_64_msvc` | `0.42.2` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows_x86_64_msvc` | `0.52.6` | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `winnow` | `1.0.5` | MIT | https://github.com/winnow-rs/winnow |
| `winreg` | `0.56.0` | MIT | https://github.com/gentoo90/winreg-rs |
| `wit-bindgen` | `0.57.1` | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | https://github.com/bytecodealliance/wit-bindgen |
| `writeable` | `0.6.4` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `wry` | `0.58.2` | Apache-2.0 OR MIT | https://github.com/tauri-apps/wry |
| `x11` | `2.21.0` | MIT | https://github.com/AltF02/x11-rs.git |
| `x11-dl` | `2.21.0` | MIT | https://github.com/AltF02/x11-rs.git |
| `xattr` | `1.7.0` | MIT OR Apache-2.0 | https://github.com/Stebalien/xattr |
| `yoke` | `0.8.4` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `yoke-derive` | `0.8.4` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `zbus` | `5.19.0` | MIT | https://github.com/z-galaxy/zbus/ |
| `zbus_macros` | `5.19.0` | MIT | https://github.com/z-galaxy/zbus/ |
| `zbus_names` | `4.3.5` | MIT | https://github.com/z-galaxy/zbus/ |
| `zcheapstr` | `1.4.0` | MIT | https://github.com/z-galaxy/zcheapstr/ |
| `zerofrom` | `0.1.8` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `zerofrom-derive` | `0.1.8` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `zeroize` | `1.9.2` | Apache-2.0 OR MIT | https://github.com/RustCrypto/utils |
| `zeroize_derive` | `1.5.0` | Apache-2.0 OR MIT | https://github.com/RustCrypto/utils |
| `zerotrie` | `0.2.5` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `zerovec` | `0.11.9` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `zerovec-derive` | `0.11.7` | Unicode-3.0 | https://github.com/unicode-org/icu4x |
| `zip` | `9.10.1` | MIT | https://github.com/zip-rs/zip2 |
| `zlib-rs` | `0.6.10` | Zlib | https://github.com/trifectatechfoundation/zlib-rs |
| `zmij` | `1.0.23` | MIT | https://github.com/dtolnay/zmij |
| `zvariant` | `5.15.1` | MIT | https://github.com/z-galaxy/zbus/ |
| `zvariant_derive` | `5.15.1` | MIT | https://github.com/z-galaxy/zbus/ |
| `zvariant_utils` | `4.2.0` | MIT | https://github.com/z-galaxy/zbus/ |

## 3. Desktop npm Dependencies (`apps/desktop/package-lock.json`)

| Package | Version | Scope | License |
| --- | --- | --- | --- |
| `@babel/code-frame` | `7.29.20` | dev | MIT |
| `@babel/compat-data` | `7.29.17` | dev | MIT |
| `@babel/core` | `7.29.21` | dev | MIT |
| `@babel/generator` | `7.29.21` | dev | MIT |
| `@babel/helper-compilation-targets` | `7.29.17` | dev | MIT |
| `@babel/helper-globals` | `7.29.17` | dev | MIT |
| `@babel/helper-module-imports` | `7.18.6` | dev | MIT |
| `@babel/helper-module-imports` | `7.29.17` | dev | MIT |
| `@babel/helper-module-transforms` | `7.29.20` | dev | MIT |
| `@babel/helper-plugin-utils` | `7.29.17` | dev | MIT |
| `@babel/helper-string-parser` | `7.29.20` | dev | MIT |
| `@babel/helper-validator-identifier` | `7.29.20` | dev | MIT |
| `@babel/helper-validator-option` | `7.29.17` | dev | MIT |
| `@babel/helpers` | `7.29.20` | dev | MIT |
| `@babel/parser` | `7.29.21` | dev | MIT |
| `@babel/plugin-syntax-jsx` | `7.29.17` | dev | MIT |
| `@babel/template` | `7.29.17` | dev | MIT |
| `@babel/traverse` | `7.29.20` | dev | MIT |
| `@babel/types` | `7.29.20` | dev | MIT |
| `@corvu/utils` | `0.4.2` | runtime | MIT |
| `@emnapi/core` | `1.11.3` | dev | MIT |
| `@emnapi/runtime` | `1.11.3` | dev | MIT |
| `@emnapi/wasi-threads` | `1.2.3` | dev | MIT |
| `@esbuild/aix-ppc64` | `0.28.2` | dev | MIT |
| `@esbuild/android-arm` | `0.28.2` | dev | MIT |
| `@esbuild/android-arm64` | `0.28.2` | dev | MIT |
| `@esbuild/android-x64` | `0.28.2` | dev | MIT |
| `@esbuild/darwin-arm64` | `0.28.2` | dev | MIT |
| `@esbuild/darwin-x64` | `0.28.2` | dev | MIT |
| `@esbuild/freebsd-arm64` | `0.28.2` | dev | MIT |
| `@esbuild/freebsd-x64` | `0.28.2` | dev | MIT |
| `@esbuild/linux-arm` | `0.28.2` | dev | MIT |
| `@esbuild/linux-arm64` | `0.28.2` | dev | MIT |
| `@esbuild/linux-ia32` | `0.28.2` | dev | MIT |
| `@esbuild/linux-loong64` | `0.28.2` | dev | MIT |
| `@esbuild/linux-mips64el` | `0.28.2` | dev | MIT |
| `@esbuild/linux-ppc64` | `0.28.2` | dev | MIT |
| `@esbuild/linux-riscv64` | `0.28.2` | dev | MIT |
| `@esbuild/linux-s390x` | `0.28.2` | dev | MIT |
| `@esbuild/linux-x64` | `0.28.2` | dev | MIT |
| `@esbuild/netbsd-arm64` | `0.28.2` | dev | MIT |
| `@esbuild/netbsd-x64` | `0.28.2` | dev | MIT |
| `@esbuild/openbsd-arm64` | `0.28.2` | dev | MIT |
| `@esbuild/openbsd-x64` | `0.28.2` | dev | MIT |
| `@esbuild/openharmony-arm64` | `0.28.2` | dev | MIT |
| `@esbuild/sunos-x64` | `0.28.2` | dev | MIT |
| `@esbuild/win32-arm64` | `0.28.2` | dev | MIT |
| `@esbuild/win32-ia32` | `0.28.2` | dev | MIT |
| `@esbuild/win32-x64` | `0.28.2` | dev | MIT |
| `@floating-ui/core` | `1.8.1` | runtime | MIT |
| `@floating-ui/dom` | `1.8.1` | runtime | MIT |
| `@floating-ui/utils` | `0.2.13` | runtime | MIT |
| `@internationalized/number` | `3.6.10` | runtime | Apache-2.0 |
| `@jridgewell/gen-mapping` | `0.3.13` | dev | MIT |
| `@jridgewell/remapping` | `2.3.5` | dev | MIT |
| `@jridgewell/resolve-uri` | `3.1.3` | dev | MIT |
| `@jridgewell/sourcemap-codec` | `1.6.0` | dev | MIT |
| `@jridgewell/trace-mapping` | `0.3.31` | dev | MIT |
| `@kobalte/core` | `0.13.15` | runtime | MIT |
| `@kobalte/utils` | `0.9.3` | runtime | MIT |
| `@napi-rs/wasm-runtime` | `1.2.2` | dev | MIT |
| `@rollup/rollup-android-arm-eabi` | `4.71.1` | dev | MIT |
| `@rollup/rollup-android-arm64` | `4.71.1` | dev | MIT |
| `@rollup/rollup-android-x64` | `4.71.1` | dev | MIT |
| `@rollup/rollup-darwin-arm64` | `4.71.1` | dev | MIT |
| `@rollup/rollup-darwin-x64` | `4.71.1` | dev | MIT |
| `@rollup/rollup-freebsd-arm64` | `4.71.1` | dev | MIT |
| `@rollup/rollup-freebsd-x64` | `4.71.1` | dev | MIT |
| `@rollup/rollup-linux-arm-gnueabihf` | `4.71.1` | dev | MIT |
| `@rollup/rollup-linux-arm-musleabihf` | `4.71.1` | dev | MIT |
| `@rollup/rollup-linux-arm64-gnu` | `4.71.1` | dev | MIT |
| `@rollup/rollup-linux-arm64-musl` | `4.71.1` | dev | MIT |
| `@rollup/rollup-linux-loong64-gnu` | `4.71.1` | dev | MIT |
| `@rollup/rollup-linux-loong64-musl` | `4.71.1` | dev | MIT |
| `@rollup/rollup-linux-ppc64-gnu` | `4.71.1` | dev | MIT |
| `@rollup/rollup-linux-ppc64-musl` | `4.71.1` | dev | MIT |
| `@rollup/rollup-linux-riscv64-gnu` | `4.71.1` | dev | MIT |
| `@rollup/rollup-linux-riscv64-musl` | `4.71.1` | dev | MIT |
| `@rollup/rollup-linux-s390x-gnu` | `4.71.1` | dev | MIT |
| `@rollup/rollup-linux-x64-gnu` | `4.71.1` | dev | MIT |
| `@rollup/rollup-linux-x64-musl` | `4.71.1` | dev | MIT |
| `@rollup/rollup-openbsd-x64` | `4.71.1` | dev | MIT |
| `@rollup/rollup-openharmony-arm64` | `4.71.1` | dev | MIT |
| `@rollup/rollup-win32-arm64-msvc` | `4.71.1` | dev | MIT |
| `@rollup/rollup-win32-ia32-msvc` | `4.71.1` | dev | MIT |
| `@rollup/rollup-win32-x64-gnu` | `4.71.1` | dev | MIT |
| `@rollup/rollup-win32-x64-msvc` | `4.71.1` | dev | MIT |
| `@solid-primitives/event-listener` | `2.4.8` | runtime | MIT |
| `@solid-primitives/keyed` | `1.5.3` | runtime | MIT |
| `@solid-primitives/map` | `0.4.13` | runtime | MIT |
| `@solid-primitives/media` | `2.3.8` | runtime | MIT |
| `@solid-primitives/props` | `3.2.6` | runtime | MIT |
| `@solid-primitives/refs` | `1.1.6` | runtime | MIT |
| `@solid-primitives/resize-observer` | `2.2.2` | runtime | MIT |
| `@solid-primitives/rootless` | `1.5.6` | runtime | MIT |
| `@solid-primitives/static-store` | `0.1.6` | runtime | MIT |
| `@solid-primitives/trigger` | `1.2.6` | runtime | MIT |
| `@solid-primitives/utils` | `6.4.3` | runtime | MIT |
| `@swc/helpers` | `0.5.24` | runtime | Apache-2.0 |
| `@tailwindcss/node` | `4.3.5` | dev | MIT |
| `@tailwindcss/oxide` | `4.3.5` | dev | MIT |
| `@tailwindcss/oxide-android-arm64` | `4.3.5` | dev | MIT |
| `@tailwindcss/oxide-darwin-arm64` | `4.3.5` | dev | MIT |
| `@tailwindcss/oxide-darwin-x64` | `4.3.5` | dev | MIT |
| `@tailwindcss/oxide-freebsd-x64` | `4.3.5` | dev | MIT |
| `@tailwindcss/oxide-linux-arm-gnueabihf` | `4.3.5` | dev | MIT |
| `@tailwindcss/oxide-linux-arm64-gnu` | `4.3.5` | dev | MIT |
| `@tailwindcss/oxide-linux-arm64-musl` | `4.3.5` | dev | MIT |
| `@tailwindcss/oxide-linux-x64-gnu` | `4.3.5` | dev | MIT |
| `@tailwindcss/oxide-linux-x64-musl` | `4.3.5` | dev | MIT |
| `@tailwindcss/oxide-wasm32-wasi` | `4.3.5` | dev | MIT |
| `@tailwindcss/oxide-win32-arm64-msvc` | `4.3.5` | dev | MIT |
| `@tailwindcss/oxide-win32-x64-msvc` | `4.3.5` | dev | MIT |
| `@tailwindcss/vite` | `4.3.5` | dev | MIT |
| `@tauri-apps/api` | `2.13.0` | runtime | Apache-2.0 OR MIT |
| `@tauri-apps/cli` | `2.13.1` | dev | Apache-2.0 OR MIT |
| `@tauri-apps/cli-darwin-arm64` | `2.13.1` | dev | Apache-2.0 OR MIT |
| `@tauri-apps/cli-darwin-x64` | `2.13.1` | dev | Apache-2.0 OR MIT |
| `@tauri-apps/cli-linux-arm-gnueabihf` | `2.13.1` | dev | Apache-2.0 OR MIT |
| `@tauri-apps/cli-linux-arm64-gnu` | `2.13.1` | dev | Apache-2.0 OR MIT |
| `@tauri-apps/cli-linux-arm64-musl` | `2.13.1` | dev | Apache-2.0 OR MIT |
| `@tauri-apps/cli-linux-riscv64-gnu` | `2.13.1` | dev | Apache-2.0 OR MIT |
| `@tauri-apps/cli-linux-x64-gnu` | `2.13.1` | dev | Apache-2.0 OR MIT |
| `@tauri-apps/cli-linux-x64-musl` | `2.13.1` | dev | Apache-2.0 OR MIT |
| `@tauri-apps/cli-win32-arm64-msvc` | `2.13.1` | dev | Apache-2.0 OR MIT |
| `@tauri-apps/cli-win32-ia32-msvc` | `2.13.1` | dev | Apache-2.0 OR MIT |
| `@tauri-apps/cli-win32-x64-msvc` | `2.13.1` | dev | Apache-2.0 OR MIT |
| `@tybys/wasm-util` | `0.10.3` | dev | MIT |
| `@types/babel__core` | `7.20.5` | dev | MIT |
| `@types/babel__generator` | `7.27.1` | dev | MIT |
| `@types/babel__template` | `7.4.4` | dev | MIT |
| `@types/babel__traverse` | `7.28.0` | dev | MIT |
| `@types/estree` | `1.0.11` | dev | MIT |
| `babel-plugin-jsx-dom-expressions` | `0.40.14` | dev | MIT |
| `babel-preset-solid` | `1.9.19` | dev | MIT |
| `baseline-browser-mapping` | `2.11.46` | dev | Apache-2.0 |
| `browserslist` | `4.30.0` | dev | MIT |
| `caniuse-lite` | `1.0.30001835` | dev | CC-BY-4.0 |
| `convert-source-map` | `2.0.0` | dev | MIT |
| `csstype` | `3.2.4` | runtime | MIT |
| `debug` | `4.4.3` | dev | MIT |
| `detect-libc` | `2.1.2` | dev | Apache-2.0 |
| `electron-to-chromium` | `1.5.514` | dev | ISC |
| `enhanced-resolve` | `5.27.3` | dev | MIT |
| `entities` | `6.0.1` | dev | BSD-2-Clause |
| `esbuild` | `0.28.2` | dev | MIT |
| `escalade` | `3.2.0` | dev | MIT |
| `fdir` | `6.5.0` | dev | MIT |
| `fsevents` | `2.3.3` | dev | MIT |
| `gensync` | `1.0.0-beta.2` | dev | MIT |
| `graceful-fs` | `4.2.12` | dev | BlueOak-1.0.0 |
| `html-entities` | `2.3.3` | dev | MIT |
| `is-what` | `4.1.16` | dev | MIT |
| `jiti` | `2.7.0` | dev | MIT |
| `js-tokens` | `4.0.0` | dev | MIT |
| `jsesc` | `3.1.0` | dev | MIT |
| `json5` | `2.2.3` | dev | MIT |
| `lightningcss` | `1.33.0` | dev | MPL-2.0 |
| `lightningcss-android-arm64` | `1.33.0` | dev | MPL-2.0 |
| `lightningcss-darwin-arm64` | `1.33.0` | dev | MPL-2.0 |
| `lightningcss-darwin-x64` | `1.33.0` | dev | MPL-2.0 |
| `lightningcss-freebsd-x64` | `1.33.0` | dev | MPL-2.0 |
| `lightningcss-linux-arm-gnueabihf` | `1.33.0` | dev | MPL-2.0 |
| `lightningcss-linux-arm64-gnu` | `1.33.0` | dev | MPL-2.0 |
| `lightningcss-linux-arm64-musl` | `1.33.0` | dev | MPL-2.0 |
| `lightningcss-linux-x64-gnu` | `1.33.0` | dev | MPL-2.0 |
| `lightningcss-linux-x64-musl` | `1.33.0` | dev | MPL-2.0 |
| `lightningcss-win32-arm64-msvc` | `1.33.0` | dev | MPL-2.0 |
| `lightningcss-win32-x64-msvc` | `1.33.0` | dev | MPL-2.0 |
| `lru-cache` | `5.1.1` | dev | ISC |
| `lucide-solid` | `1.96.0` | runtime | ISC |
| `magic-string` | `1.5.3` | dev | MIT |
| `merge-anything` | `5.1.7` | dev | MIT |
| `ms` | `2.1.3` | dev | MIT |
| `nanoid` | `3.3.20` | dev | MIT |
| `node-releases` | `2.0.71` | dev | MIT |
| `parse5` | `7.3.0` | dev | MIT |
| `picocolors` | `1.1.1` | dev | ISC |
| `picomatch` | `4.0.7` | dev | MIT |
| `postcss` | `8.5.35` | dev | MIT |
| `rollup` | `4.71.1` | dev | MIT |
| `semver` | `6.3.2` | dev | ISC |
| `seroval` | `1.6.12` | runtime | MIT |
| `seroval-plugins` | `1.6.12` | runtime | MIT |
| `solid-js` | `1.9.21` | runtime | MIT |
| `solid-presence` | `0.2.0` | runtime | MIT |
| `solid-prevent-scroll` | `0.1.11` | runtime | MIT |
| `solid-refresh` | `0.6.3` | dev | MIT |
| `source-map-js` | `1.3.0` | dev | BSD-3-Clause |
| `tailwindcss` | `4.3.5` | dev | MIT |
| `tapable` | `2.3.6` | dev | MIT |
| `tinyglobby` | `0.2.17` | dev | MIT |
| `tslib` | `2.8.1` | dev | 0BSD |
| `typescript` | `5.9.3` | dev | Apache-2.0 |
| `update-browserslist-db` | `1.4.1` | dev | MIT |
| `vite` | `7.3.8` | dev | MIT |
| `vite-plugin-solid` | `2.11.17` | dev | MIT |
| `vitefu` | `1.1.4` | dev | MIT |
| `yallist` | `3.1.1` | dev | ISC |

## 4. Bundled Third-Party Assets

| Asset | Source / Version | License | Notice / License File |
| --- | --- | --- | --- |
| Google Cursor rasterized PNG assets (18 files in apps/desktop/public/cursors/) | [ful1e5/Google_Cursor](https://github.com/ful1e5/Google_Cursor) | **GPL-3.0** | `apps/desktop/public/cursors/ATTRIBUTION.txt`, `apps/desktop/public/cursors/LICENSE-GPL3.txt` |
| JetBrains Mono font files (4 `.woff2` files in apps/desktop/public/fonts/) | [2.304](https://github.com/JetBrains/JetBrainsMono) | **OFL-1.1** | `apps/desktop/public/fonts/OFL.txt` |

The rasterized cursor PNGs remain under **GPL-3.0** and the JetBrains Mono font files remain under **SIL OFL 1.1**, separate from HellDive's Apache-2.0 source code.
