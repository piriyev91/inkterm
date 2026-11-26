# inkterm-mux-proto

Wire protocol of the session server (`docs/specs/session-server.md`, FR-SS-3, WP-SS1).
Pure and synchronous: it reads and writes byte slices, never a socket. Dependencies: `serde`,
`serde_json`. `#![forbid(unsafe_code)]`; no GUI, terminal or network crate.

| Module | Contents |
|---|---|
| `frame` | `length u32 BE` (counts type + payload) + `type u8` + payload; caps 4 MiB control / 64 KiB data; `Decoder` (incremental, sticky errors, header checked before any body is buffered), `decode_frame`, `encode_frame`, `FrameError` |
| `control` | `Control` (JSON, tag member `msg`), `decode_control` (unknown `msg` -> `Incoming::Unsupported`, never fatal), `PaneEventKind`, `Facts`, `ErrCode` |
| `data` | `DataFrame` (`Subscribe`, `Sized`, `Replay`, `Live`, `Bytes`, `Exit`, `Input`, `Resize`, `Focus`), `chunked`, `encode_replay` |
| `version` | `negotiate`, `answer_hello`, `PROTO_MIN` / `PROTO_MAX` |
| `secret` | `Redacted<T>` (no `Display`, `Debug` hides the value), `ct_eq` |

Frame type bytes: control 1; data 2 Subscribe, 3 Sized, 4 Replay, 5 Live, 6 Bytes, 7 Exit,
8 Input, 9 Resize, 10 Focus. The model document and the spawn options are opaque
`serde_json::Value`s (they live in `inkterm-app` / `inkterm-term`).

`cargo test -p inkterm-mux-proto --offline` runs T-SS-PROTO (`tests/t_ss_proto.rs`).
