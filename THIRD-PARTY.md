# Third-party software

The Rust list includes build and transitive dependencies from `Cargo.lock`.
Licenses come from the matching Cargo manifests. The pi adapter is optional.
Its packages and licenses come from `adapters/pi/package-lock.json`.

Harewire uses the copy of SQLite 3.55.0 bundled with `libsqlite3-sys`. SQLite is in the public domain.

## Rust dependencies for Windows (36)

| Package | Version | License |
|---|---|---|
| `bitflags` | 2.13.2 | MIT OR Apache-2.0 |
| `cc` | 1.15.0 | MIT OR Apache-2.0 |
| `equivalent` | 1.0.3 | Apache-2.0 OR MIT |
| `fallible-iterator` | 0.3.0 | MIT/Apache-2.0 |
| `fallible-streaming-iterator` | 0.1.9 | MIT/Apache-2.0 |
| `find-msvc-tools` | 0.1.18 | MIT OR Apache-2.0 |
| `foldhash` | 0.2.0 | Zlib |
| `hashbrown` | 0.17.2 | MIT OR Apache-2.0 |
| `hashlink` | 0.12.3 | MIT OR Apache-2.0 |
| `indexmap` | 2.15.0 | Apache-2.0 OR MIT |
| `itoa` | 1.0.19 | MIT OR Apache-2.0 |
| `libsqlite3-sys` | 0.41.0 | MIT |
| `memchr` | 2.8.4 | Unlicense OR MIT |
| `pkg-config` | 0.3.34 | MIT OR Apache-2.0 |
| `proc-macro2` | 1.0.107 | MIT OR Apache-2.0 |
| `quote` | 1.0.47 | MIT OR Apache-2.0 |
| `regex-lite` | 0.1.9 | MIT OR Apache-2.0 |
| `rusqlite` | 0.44.0 | MIT |
| `serde` | 1.0.230 | MIT OR Apache-2.0 |
| `serde_core` | 1.0.230 | MIT OR Apache-2.0 |
| `serde_derive` | 1.0.230 | MIT OR Apache-2.0 |
| `serde_json` | 1.0.157 | MIT OR Apache-2.0 |
| `serde_spanned` | 1.1.3 | MIT OR Apache-2.0 |
| `shlex` | 2.0.1 | MIT OR Apache-2.0 |
| `smallvec` | 1.16.7 | MIT OR Apache-2.0 |
| `syn` | 3.0.10 | MIT OR Apache-2.0 |
| `toml` | 1.2.3+spec-1.1.0 | MIT OR Apache-2.0 |
| `toml_datetime` | 1.1.3+spec-1.1.0 | MIT OR Apache-2.0 |
| `toml_parser` | 1.1.7+spec-1.1.0 | MIT OR Apache-2.0 |
| `toml_writer` | 1.2.0+spec-1.1.0 | MIT OR Apache-2.0 |
| `unicode-ident` | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| `vcpkg` | 0.2.15 | MIT/Apache-2.0 |
| `windows-link` | 0.101.0 | MIT OR Apache-2.0 |
| `windows-sys` | 0.101.0 | MIT OR Apache-2.0 |
| `winnow` | 1.0.5 | MIT |
| `zmij` | 1.0.23 | MIT |

## WebAssembly only (4)

| Package | Version | License |
|---|---|---|
| `rsqlite-vfs` | 0.2.0 | Unverified (manifest absent from the offline cache) |
| `sqlite-wasm-rs` | 0.7.1 | Unverified (manifest absent from the offline cache) |
| `thiserror` | 2.0.21 | Unverified (manifest absent from the offline cache) |
| `thiserror-impl` | 2.0.21 | Unverified (manifest absent from the offline cache) |

These entries reach the lockfile through `sqlite-wasm-rs`. The Windows build does not use them.

## Node packages for the pi adapter (85)

| Package | Version | License |
|---|---|---|
| `@anthropic-ai/sdk` | 0.129.0 | MIT |
| `@aws-sdk/client-bedrock-runtime` | 3.1127.0 | Apache-2.0 |
| `@aws-sdk/core` | 3.982.2 | Apache-2.0 |
| `@aws-sdk/credential-provider-env` | 3.972.91 | Apache-2.0 |
| `@aws-sdk/credential-provider-http` | 3.973.2 | Apache-2.0 |
| `@aws-sdk/credential-provider-ini` | 3.974.2 | Apache-2.0 |
| `@aws-sdk/credential-provider-login` | 3.973.2 | Apache-2.0 |
| `@aws-sdk/credential-provider-node` | 3.972.82 | Apache-2.0 |
| `@aws-sdk/credential-provider-process` | 3.972.91 | Apache-2.0 |
| `@aws-sdk/credential-provider-sso` | 3.974.2 | Apache-2.0 |
| `@aws-sdk/credential-provider-web-identity` | 3.973.2 | Apache-2.0 |
| `@aws-sdk/eventstream-handler-node` | 3.972.46 | Apache-2.0 |
| `@aws-sdk/middleware-eventstream` | 3.972.42 | Apache-2.0 |
| `@aws-sdk/middleware-websocket` | 3.972.73 | Apache-2.0 |
| `@aws-sdk/nested-clients` | 3.998.10 | Apache-2.0 |
| `@aws-sdk/signature-v4-multi-region` | 3.996.53 | Apache-2.0 |
| `@aws-sdk/token-providers` | 3.1127.0 | Apache-2.0 |
| `@aws-sdk/token-providers` | 3.1196.0 | Apache-2.0 |
| `@aws-sdk/types` | 3.975.2 | Apache-2.0 |
| `@aws-sdk/xml-builder` | 3.972.45 | Apache-2.0 |
| `@aws/lambda-invoke-store` | 0.3.0 | Apache-2.0 |
| `@babel/runtime` | 7.29.20 | MIT |
| `@earendil-works/pi-agent-core` | 1.11.0 | MIT |
| `@earendil-works/pi-ai` | 1.11.0 | MIT |
| `@earendil-works/pi-schema` | 1.11.0 | MIT |
| `@earendil-works/pi-telemetry` | 1.11.0 | MIT |
| `@google/genai` | 3.6.1 | Apache-2.0 |
| `@protobufjs/aspromise` | 1.1.2 | BSD-3-Clause |
| `@protobufjs/base64` | 1.1.2 | BSD-3-Clause |
| `@protobufjs/codegen` | 2.0.5 | BSD-3-Clause |
| `@protobufjs/eventemitter` | 1.1.1 | BSD-3-Clause |
| `@protobufjs/fetch` | 1.1.1 | BSD-3-Clause |
| `@protobufjs/float` | 1.0.2 | BSD-3-Clause |
| `@protobufjs/path` | 1.1.2 | BSD-3-Clause |
| `@protobufjs/pool` | 1.1.0 | BSD-3-Clause |
| `@protobufjs/utf8` | 1.1.2 | BSD-3-Clause |
| `@smithy/core` | 3.43.3 | Apache-2.0 |
| `@smithy/credential-provider-imds` | 4.6.0 | Apache-2.0 |
| `@smithy/fetch-http-handler` | 5.8.1 | Apache-2.0 |
| `@smithy/node-http-handler` | 4.12.1 | Apache-2.0 |
| `@smithy/node-http-handler` | 4.14.2 | Apache-2.0 |
| `@smithy/signature-v4` | 5.7.6 | Apache-2.0 |
| `@smithy/types` | 4.21.0 | Apache-2.0 |
| `@types/node` | 26.6.12 | MIT |
| `@types/retry` | 0.12.0 | MIT |
| `agent-base` | 7.1.4 | MIT |
| `agent-base` | 9.0.0 | MIT |
| `base64-js` | 1.5.1 | MIT |
| `bignumber.js` | 9.3.1 | MIT |
| `bowser` | 2.15.1 | MIT |
| `buffer-equal-constant-time` | 1.0.1 | BSD-3-Clause |
| `data-uri-to-buffer` | 4.0.1 | MIT |
| `debug` | 4.4.3 | MIT |
| `ecdsa-sig-formatter` | 1.0.11 | Apache-2.0 |
| `extend` | 3.0.2 | MIT |
| `fetch-blob` | 3.2.0 | MIT |
| `formdata-polyfill` | 4.0.10 | MIT |
| `gaxios` | 7.3.1 | Apache-2.0 |
| `gcp-metadata` | 8.1.2 | Apache-2.0 |
| `google-auth-library` | 10.9.1 | Apache-2.0 |
| `google-logging-utils` | 1.1.3 | Apache-2.0 |
| `http-proxy-agent` | 9.1.0 | MIT |
| `https-proxy-agent` | 7.0.6 | MIT |
| `https-proxy-agent` | 9.1.0 | MIT |
| `json-bigint` | 1.0.0 | MIT |
| `json-schema-to-ts` | 3.1.1 | MIT |
| `jwa` | 2.0.2 | MIT |
| `jws` | 4.0.1 | MIT |
| `long` | 5.3.2 | Apache-2.0 |
| `ms` | 2.1.3 | MIT |
| `node-domexception` | 1.0.0 | MIT |
| `node-fetch` | 3.3.2 | MIT |
| `openai` | 7.59.0 | Apache-2.0 |
| `p-retry` | 4.6.2 | MIT |
| `partial-json` | 0.1.7 | MIT |
| `protobufjs` | 7.6.6 | BSD-3-Clause |
| `proxy-agent-negotiate` | 1.1.0 | MIT |
| `retry` | 0.13.1 | MIT |
| `safe-buffer` | 5.2.1 | MIT |
| `standardwebhooks` | 1.4.2 | MIT |
| `ts-algebra` | 2.0.0 | MIT |
| `tslib` | 2.9.1 | 0BSD |
| `undici-types` | 8.9.0 | MIT |
| `web-streams-polyfill` | 3.3.3 | MIT |
| `ws` | 8.23.4 | MIT |

## Data (1)

| Data | Version | License |
|---|---|---|
| [models.dev](https://github.com/anomalyco/models.dev) | 2026-12-23 | MIT |

`crates/harewire/src/models.json` holds a part of that list. Copyright (c) 2025 models.dev. The terms are those
in [LICENSE](LICENSE), with that copyright line. `harewire models --refresh` fetches the list of today.

## Regenerate this list

Use Python 3.11 or later. From the repository root, point the script at the Cargo registry
that holds the unpacked crates. It reads local files only. Add `--check` to compare without writing.

```powershell
python scripts/third_party.py --registry "$HOME\.cargo\registry"
```
