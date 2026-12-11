//! T-SS-PROTO (`docs/specs/session-server.md` section 5): frame codec, caps, unknown kinds,
//! version negotiation (AC-3.1, AC-3.5).

use std::collections::BTreeMap;

use inkterm_mux_proto::{
    ClientKind, Control, DataFrame, Decoder, Env, ErrCode, ExitStatus, Facts, Frame, FrameError,
    FrameType, Incoming, KeyedFacts, MAX_CONTROL_PAYLOAD, MAX_DATA_PAYLOAD, ModelSnapshot,
    PaneEventKind, Px, Redacted, RefuseReason, Resize, Resume, Size, SizedMarker, Subscribe,
    answer_hello, chunked, ct_eq, decode_control, decode_frame, encode_frame, encode_replay,
    negotiate,
};
use serde_json::json;

const TOKEN: &str = "s3cr3t-pane-token-0123456789abcdef";

#[allow(clippy::too_many_lines)]
fn all_controls() -> Vec<Control> {
    let mut env = BTreeMap::new();
    env.insert("INKTERM_PANE_TOKEN".to_owned(), TOKEN.to_owned());
    env.insert("TERM".to_owned(), "xterm-256color".to_owned());
    let facts = Facts {
        alive: Some(true),
        exit_status: Some(ExitStatus {
            code: Some(0),
            signal: None,
        }),
        cwd: Some("/tmp".into()),
        foreground: Some("vim".into()),
        agent_note: Some(false),
        status: Some(serde_json::json!({ "result": 0 })),
    };
    vec![
        Control::Hello {
            proto_min: 1,
            proto_max: 2,
            build: "b1".into(),
            kind: ClientKind::Gui,
        },
        Control::Hello {
            proto_min: 1,
            proto_max: 1,
            build: "b1".into(),
            kind: ClientKind::Note,
        },
        Control::Hello {
            proto_min: 1,
            proto_max: 1,
            build: "b1".into(),
            kind: ClientKind::Attach,
        },
        Control::Welcome {
            proto: 1,
            build: "b2".into(),
            server_pid: 42,
            started: 1_700_000_000,
            caps: vec!["a".into(), "b".into()],
        },
        Control::Refuse {
            reason: "no_common_protocol".into(),
            proto_min: 1,
            proto_max: 1,
        },
        Control::Bye {
            reason: "replaced".into(),
        },
        Control::Ok {
            id: 1,
            data: serde_json::Value::Null,
        },
        Control::Ok {
            id: 2,
            data: json!({"x": [1, 2]}),
        },
        Control::Err {
            id: 3,
            code: ErrCode::STALE_REV.into(),
        },
        Control::ModelGet { id: 4 },
        Control::ModelPut {
            id: 5,
            rev: 9,
            doc: json!({"version": 1, "windows": []}),
        },
        Control::PaneSpawn {
            id: 6,
            key: Some(7),
            options: json!({"cwd": "/"}),
            env: Env(env),
            config: json!({"scrollback": 100}),
            size: Size { cols: 80, rows: 24 },
            resume: Some(Resume {
                agent: "claude".into(),
                session_id: "00000000-0000-0000-0000-000000000000".into(),
                cwd: Some("/w".into()),
            }),
        },
        Control::PaneSpawn {
            id: 7,
            key: None,
            options: serde_json::Value::Null,
            env: Env::default(),
            config: serde_json::Value::Null,
            size: Size { cols: 2, rows: 1 },
            resume: None,
        },
        Control::PaneKill {
            id: 8,
            keys: vec![1, 2, 3],
        },
        Control::PaneProcs {
            id: 9,
            keys: vec![],
        },
        Control::PaneConfig {
            id: 10,
            key: 1,
            config: json!({"a": 1}),
        },
        Control::PaneSeen { id: 11, key: 1 },
        Control::ServerShutdown {
            id: 12,
            end_sessions: true,
        },
        Control::ServerFreeze { id: 13 },
        Control::AgentNote {
            id: 14,
            pane: 1,
            token: Redacted::new(TOKEN.to_owned()),
            agent: "claude".into(),
            event: "SessionStart".into(),
            session_id: Some("id".into()),
            cwd: Some("/w".into()),
        },
        Control::PaneEvent {
            key: 1,
            event: PaneEventKind::Title { title: "t".into() },
        },
        Control::PaneEvent {
            key: 1,
            event: PaneEventKind::Cwd { cwd: "/c".into() },
        },
        Control::PaneEvent {
            key: 1,
            event: PaneEventKind::Bell,
        },
        Control::PaneEvent {
            key: 1,
            event: PaneEventKind::CommandRunning { running: true },
        },
        Control::PaneEvent {
            key: 1,
            event: PaneEventKind::CommandFinished {
                exit: Some(2),
                ran: true,
                duration_ms: Some(1_500),
            },
        },
        Control::PaneEvent {
            key: 1,
            event: PaneEventKind::Output,
        },
        Control::PaneEvent {
            key: 1,
            event: PaneEventKind::Exit {
                status: ExitStatus {
                    code: None,
                    signal: Some(9),
                },
            },
        },
        Control::PaneEvent {
            key: 1,
            event: PaneEventKind::Fault {
                code: ErrCode::FAULT_PANIC.into(),
            },
        },
        Control::PaneFacts { key: 1, facts },
        Control::PaneFacts {
            key: 2,
            facts: Facts::default(),
        },
    ]
}

fn all_data() -> Vec<DataFrame> {
    vec![
        DataFrame::Subscribe(Subscribe {
            key: 3,
            cols: 80,
            rows: 24,
        }),
        DataFrame::Sized(SizedMarker {
            cols: 100,
            rows: 30,
            resync: false,
            digest: None,
        }),
        DataFrame::Sized(SizedMarker {
            cols: 100,
            rows: 30,
            resync: true,
            digest: None,
        }),
        DataFrame::Resync,
        DataFrame::Replay(vec![0, 1, 2, 255]),
        DataFrame::Replay(Vec::new()),
        DataFrame::Live,
        DataFrame::Bytes(b"hello\x1b[0m".to_vec()),
        DataFrame::Exit(ExitStatus {
            code: Some(1),
            signal: None,
        }),
        DataFrame::Input(vec![b'a'; 1000]),
        DataFrame::Resize(Resize {
            cols: 10,
            rows: 5,
            px: Some(Px { w: 100, h: 50 }),
        }),
        DataFrame::Resize(Resize {
            cols: 10,
            rows: 5,
            px: None,
        }),
        DataFrame::Focus { focused: true },
        DataFrame::Focus { focused: false },
    ]
}

#[test]
fn every_control_message_round_trips() {
    for msg in all_controls() {
        let frame = msg.to_frame().unwrap();
        let mut wire = Vec::new();
        frame.encode(&mut wire).unwrap();
        let (back, used) = decode_frame(&wire).unwrap();
        assert_eq!(used, wire.len());
        assert_eq!(back.ty, FrameType::Control);
        match decode_control(&back.payload).unwrap() {
            Incoming::Message(m) => assert_eq!(m, msg),
            other @ Incoming::Unsupported { .. } => panic!("{other:?}"),
        }
    }
}

#[test]
fn every_data_frame_round_trips_through_the_decoder() {
    let mut wire = Vec::new();
    for d in all_data() {
        d.to_frame().unwrap().encode(&mut wire).unwrap();
    }
    let mut dec = Decoder::new();
    dec.push(&wire);
    for d in all_data() {
        let f = dec.next_frame().unwrap().unwrap();
        assert_eq!(DataFrame::from_frame(&f).unwrap(), d);
    }
    assert_eq!(dec.next_frame(), Ok(None));
    assert_eq!(dec.finish(), Ok(()));
}

#[test]
fn model_snapshot_round_trips_through_ok_data() {
    let snap = ModelSnapshot {
        rev: 3,
        doc: json!({"windows": []}),
        facts: vec![KeyedFacts {
            key: 1,
            facts: Facts {
                alive: Some(true),
                ..Facts::default()
            },
        }],
    };
    let data = serde_json::to_value(&snap).unwrap();
    let back: ModelSnapshot = serde_json::from_value(data).unwrap();
    assert_eq!(back, snap);
}

#[test]
fn type_bytes_are_stable() {
    let expect = [
        (FrameType::Control, 1u8),
        (FrameType::Subscribe, 2),
        (FrameType::Sized, 3),
        (FrameType::Replay, 4),
        (FrameType::Live, 5),
        (FrameType::Bytes, 6),
        (FrameType::Exit, 7),
        (FrameType::Input, 8),
        (FrameType::Resize, 9),
        (FrameType::Focus, 10),
        (FrameType::Resync, 11),
    ];
    for (ty, b) in expect {
        assert_eq!(ty.byte(), b);
        assert_eq!(FrameType::from_byte(b), Some(ty));
    }
    assert_eq!(FrameType::from_byte(0), None);
    assert_eq!(FrameType::from_byte(12), None);
}

#[test]
fn byte_at_a_time_feed_decodes_the_same() {
    let mut wire = Vec::new();
    for m in all_controls() {
        m.to_frame().unwrap().encode(&mut wire).unwrap();
    }
    let mut dec = Decoder::new();
    let mut n = 0;
    for b in &wire {
        dec.push(std::slice::from_ref(b));
        while let Some(f) = dec.next_frame().unwrap() {
            decode_control(&f.payload).unwrap();
            n += 1;
        }
    }
    assert_eq!(n, all_controls().len());
    assert_eq!(dec.finish(), Ok(()));
}

#[test]
fn truncated_input() {
    let mut wire = Vec::new();
    encode_frame(FrameType::Bytes, b"abcdef", &mut wire).unwrap();
    for cut in 0..wire.len() {
        assert_eq!(
            decode_frame(&wire[..cut]),
            Err(FrameError::Truncated),
            "cut {cut}"
        );
        let mut dec = Decoder::new();
        dec.push(&wire[..cut]);
        assert_eq!(dec.next_frame(), Ok(None));
        if cut > 0 {
            assert_eq!(dec.finish(), Err(FrameError::Truncated));
        }
    }
}

#[test]
fn oversized_is_refused_from_the_header_without_a_body() {
    // Data frame declaring 64 KiB + 1 payload bytes; no body follows.
    let declared = u32::try_from(MAX_DATA_PAYLOAD + 2).unwrap();
    let mut wire = declared.to_be_bytes().to_vec();
    wire.push(FrameType::Bytes.byte());
    let want = FrameError::Oversized {
        len: MAX_DATA_PAYLOAD + 1,
        cap: MAX_DATA_PAYLOAD,
    };
    assert_eq!(decode_frame(&wire), Err(want.clone()));
    let mut dec = Decoder::new();
    dec.push(&wire);
    assert_eq!(dec.next_frame(), Err(want.clone()));
    // Sticky, and later input is dropped.
    dec.push(&[1, 2, 3]);
    assert_eq!(dec.next_frame(), Err(want.clone()));
    assert_eq!(dec.finish(), Err(want));
    assert_eq!(dec.buffered(), 0);

    // Control: cap 4 MiB.
    let declared = u32::try_from(MAX_CONTROL_PAYLOAD + 2).unwrap();
    let mut wire = declared.to_be_bytes().to_vec();
    wire.push(FrameType::Control.byte());
    assert_eq!(
        decode_frame(&wire),
        Err(FrameError::Oversized {
            len: MAX_CONTROL_PAYLOAD + 1,
            cap: MAX_CONTROL_PAYLOAD
        })
    );
    // Exactly at the caps is fine (header only checked here).
    let ok = u32::try_from(MAX_DATA_PAYLOAD + 1).unwrap();
    let mut wire = ok.to_be_bytes().to_vec();
    wire.push(FrameType::Bytes.byte());
    assert_eq!(decode_frame(&wire), Err(FrameError::Truncated));
}

#[test]
fn huge_length_before_the_type_byte_is_refused() {
    let wire = u32::MAX.to_be_bytes();
    let mut dec = Decoder::new();
    dec.push(&wire);
    assert!(matches!(
        dec.next_frame(),
        Err(FrameError::Oversized { .. })
    ));
}

#[test]
fn encode_refuses_oversized_payloads() {
    let mut out = vec![9];
    let big = vec![0u8; MAX_DATA_PAYLOAD + 1];
    assert!(matches!(
        encode_frame(FrameType::Bytes, &big, &mut out),
        Err(FrameError::Oversized { .. })
    ));
    assert_eq!(out, vec![9]);
    assert!(DataFrame::Bytes(big).to_frame().is_err());
    // A data-sized payload is fine on a control frame, exactly 64 KiB on a data frame too.
    encode_frame(FrameType::Bytes, &vec![0u8; MAX_DATA_PAYLOAD], &mut out).unwrap();
}

#[test]
fn unknown_type_and_empty_frames() {
    let wire = [0, 0, 0, 1, 0x7F];
    assert_eq!(decode_frame(&wire), Err(FrameError::UnknownType(0x7F)));
    let mut dec = Decoder::new();
    dec.push(&[0, 0, 0, 1, 0x00]);
    assert_eq!(dec.next_frame(), Err(FrameError::UnknownType(0)));
    assert_eq!(decode_frame(&[0, 0, 0, 0, 1]), Err(FrameError::Empty));
}

#[test]
fn malformed_payloads() {
    assert_eq!(decode_control(b"not json"), Err(FrameError::BadPayload));
    assert_eq!(decode_control(b"[1,2]"), Err(FrameError::BadPayload));
    assert_eq!(decode_control(b"{}"), Err(FrameError::BadPayload));
    // Known kind, wrong field types: fatal.
    assert_eq!(
        decode_control(br#"{"msg":"Pane.Kill","id":1,"keys":"x"}"#),
        Err(FrameError::BadPayload)
    );
    let bad = Frame {
        ty: FrameType::Sized,
        payload: b"{".to_vec(),
    };
    assert_eq!(DataFrame::from_frame(&bad), Err(FrameError::BadPayload));
    let ctl = Frame {
        ty: FrameType::Control,
        payload: Vec::new(),
    };
    assert_eq!(DataFrame::from_frame(&ctl), Err(FrameError::WrongType));
}

#[test]
fn unknown_fields_are_ignored() {
    let m = decode_control(br#"{"msg":"Model.Get","id":4,"future":{"x":1}}"#).unwrap();
    assert_eq!(m, Incoming::Message(Control::ModelGet { id: 4 }));
    let m = decode_control(
        br#"{"msg":"Hello","proto_min":1,"proto_max":1,"build":"b","kind":"gui","new":true}"#,
    )
    .unwrap();
    assert!(matches!(m, Incoming::Message(Control::Hello { .. })));
    let f = Frame {
        ty: FrameType::Sized,
        payload: br#"{"cols":3,"rows":4,"extra":1}"#.to_vec(),
    };
    assert_eq!(
        DataFrame::from_frame(&f).unwrap(),
        DataFrame::Sized(SizedMarker {
            cols: 3,
            rows: 4,
            resync: false,
            digest: None,
        })
    );
}

#[test]
fn unknown_control_kind_is_unsupported_not_fatal() {
    let m = decode_control(br#"{"msg":"Pane.Teleport","id":77,"where":"mars"}"#).unwrap();
    assert_eq!(
        m,
        Incoming::Unsupported {
            id: Some(77),
            kind: "Pane.Teleport".into()
        }
    );
    assert_eq!(
        Control::unsupported(77),
        Control::Err {
            id: 77,
            code: "unsupported".into()
        }
    );
    // Without an id nothing can be answered, still not fatal.
    let m = decode_control(br#"{"msg":"Future"}"#).unwrap();
    assert_eq!(
        m,
        Incoming::Unsupported {
            id: None,
            kind: "Future".into()
        }
    );
    // The decoder keeps going after it.
    let mut wire = Vec::new();
    encode_frame(FrameType::Control, br#"{"msg":"Future","id":1}"#, &mut wire).unwrap();
    Control::ModelGet { id: 2 }
        .to_frame()
        .unwrap()
        .encode(&mut wire)
        .unwrap();
    let mut dec = Decoder::new();
    dec.push(&wire);
    let a = dec.next_frame().unwrap().unwrap();
    assert!(matches!(
        decode_control(&a.payload),
        Ok(Incoming::Unsupported { .. })
    ));
    let b = dec.next_frame().unwrap().unwrap();
    assert!(matches!(
        decode_control(&b.payload),
        Ok(Incoming::Message(_))
    ));
}

#[test]
fn every_message_kind_is_known_to_the_decoder() {
    // A variant added without a KNOWN_KINDS entry would decode as Unsupported: caught here.
    for msg in all_controls() {
        let payload = msg.to_frame().unwrap().payload;
        assert!(
            matches!(decode_control(&payload), Ok(Incoming::Message(_))),
            "{msg:?}"
        );
    }
}

#[test]
fn replay_larger_than_the_cap_is_chunked_and_ends_with_live() {
    // About 10 000 lines of 80 columns: ~800 KB, a dozen-plus frames.
    let image: Vec<u8> = (0..10_000)
        .flat_map(|i| format!("line {i:05} {}\r\n", "x".repeat(70)).into_bytes())
        .collect();
    assert!(image.len() > 10 * MAX_DATA_PAYLOAD);
    let mut wire = Vec::new();
    encode_replay(&image, &mut wire).unwrap();

    let mut dec = Decoder::new();
    let mut got = Vec::new();
    let (mut replays, mut live_at) = (0usize, None);
    // Feed in uneven pieces.
    for piece in wire.chunks(7919) {
        dec.push(piece);
        while let Some(f) = dec.next_frame().unwrap() {
            assert!(f.payload.len() <= MAX_DATA_PAYLOAD);
            match DataFrame::from_frame(&f).unwrap() {
                DataFrame::Replay(d) => {
                    assert!(live_at.is_none(), "Replay after Live");
                    got.extend_from_slice(&d);
                    replays += 1;
                }
                DataFrame::Live => live_at = Some(replays),
                other => panic!("{other:?}"),
            }
        }
    }
    assert_eq!(dec.finish(), Ok(()));
    assert_eq!(replays, image.len().div_ceil(MAX_DATA_PAYLOAD));
    assert!(replays > 10);
    assert_eq!(live_at, Some(replays));
    assert_eq!(got, image);

    // Empty image: just Live. Exact multiple: no empty trailing Replay.
    let mut w = Vec::new();
    encode_replay(&[], &mut w).unwrap();
    assert_eq!(decode_frame(&w).unwrap().0.ty, FrameType::Live);
    assert_eq!(
        chunked(FrameType::Replay, &vec![0u8; 2 * MAX_DATA_PAYLOAD]).count(),
        2
    );
}

#[test]
fn negotiate_table() {
    // (client range, server range, expected)
    let table = [
        ((1, 1), (1, 1), Ok(1)),
        ((1, 2), (1, 1), Ok(1)),
        ((1, 2), (2, 3), Ok(2)),
        ((2, 3), (1, 2), Ok(2)),
        ((3, 4), (1, 2), Err("no_common_protocol")),
        ((1, 2), (3, 4), Err("no_common_protocol")),
        ((2, 1), (1, 2), Err("invalid_range")),
    ];
    for ((cmin, cmax), (smin, smax), want) in table {
        let got = negotiate(cmin, cmax, smin, smax).map_err(RefuseReason::as_str);
        assert_eq!(got, want, "{cmin}-{cmax} vs {smin}-{smax}");
    }
}

#[test]
fn negotiate_exhaustive_small_range() {
    for cmin in 0..6u32 {
        for cmax in 0..6u32 {
            for smin in 0..6u32 {
                for smax in 0..6u32 {
                    let got = negotiate(cmin, cmax, smin, smax);
                    if cmin > cmax || smin > smax {
                        assert!(got.is_err());
                    } else if cmin.max(smin) <= cmax.min(smax) {
                        let p = got.unwrap();
                        assert_eq!(p, cmax.min(smax));
                        assert!((cmin..=cmax).contains(&p) && (smin..=smax).contains(&p));
                    } else {
                        assert!(got.is_err());
                    }
                }
            }
        }
    }
}

fn hello(min: u32, max: u32, kind: ClientKind) -> Control {
    Control::Hello {
        proto_min: min,
        proto_max: max,
        build: "c".into(),
        kind,
    }
}

#[test]
fn disjoint_hello_gets_refuse() {
    let a = answer_hello(&hello(5, 6, ClientKind::Gui), 1, 2, "s", 1, 0, &[]);
    assert_eq!(
        a,
        Control::Refuse {
            reason: "no_common_protocol".into(),
            proto_min: 1,
            proto_max: 2
        }
    );
    let a = answer_hello(&hello(2, 3, ClientKind::Gui), 1, 2, "s", 99, 5, &["x"]);
    assert_eq!(
        a,
        Control::Welcome {
            proto: 2,
            build: "s".into(),
            server_pid: 99,
            started: 5,
            caps: vec!["x".into()]
        }
    );
    let a = answer_hello(&hello(1, 1, ClientKind::Attach), 1, 1, "s", 1, 0, &[]);
    assert!(matches!(a, Control::Refuse { ref reason, .. } if reason == "attach_unsupported"));
    let a = answer_hello(&hello(1, 1, ClientKind::Note), 1, 1, "s", 1, 0, &[]);
    assert!(matches!(a, Control::Welcome { .. }));
}

#[test]
fn pane_token_is_never_printed() {
    for msg in all_controls() {
        let dbg = format!("{msg:?}");
        let pretty = format!("{msg:#?}");
        assert!(!dbg.contains(TOKEN) && !pretty.contains(TOKEN), "{msg:?}");
    }
    let note = all_controls()
        .into_iter()
        .find(|m| matches!(m, Control::AgentNote { .. }))
        .unwrap();
    assert!(format!("{note:?}").contains("Redacted(..)"));
    // Env prints names, not values.
    let spawn = all_controls()
        .into_iter()
        .find(|m| matches!(m, Control::PaneSpawn { key: Some(_), .. }))
        .unwrap();
    let dbg = format!("{spawn:?}");
    assert!(dbg.contains("INKTERM_PANE_TOKEN") && !dbg.contains("xterm-256color"));
    // An Incoming wrapper and a bare Redacted are covered too.
    let incoming = Incoming::Message(note.clone());
    assert!(!format!("{incoming:?}").contains(TOKEN));
    assert!(!format!("{:?}", Redacted::new(TOKEN.to_owned())).contains(TOKEN));
    // The wire form still carries it (it has to).
    let payload = note.to_frame().unwrap().payload;
    assert!(String::from_utf8(payload).unwrap().contains(TOKEN));
}

#[test]
fn constant_time_compare() {
    assert!(ct_eq(b"abc", b"abc"));
    assert!(ct_eq(b"", b""));
    assert!(!ct_eq(b"abc", b"abd"));
    assert!(!ct_eq(b"abc", b"abcd"));
    assert!(!ct_eq(b"", b"a"));
    let t = Redacted::new(TOKEN.to_owned());
    assert!(t.matches(TOKEN));
    assert!(!t.matches("other"));
}

#[test]
fn decoder_survives_arbitrary_garbage() {
    // Deterministic pseudo-random streams: never panics, errors are sticky.
    let mut x = 0x1234_5678_u32;
    for _ in 0..2000 {
        let mut dec = Decoder::new();
        let mut data = Vec::new();
        for _ in 0..64 {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            data.push(x.to_le_bytes()[0]);
        }
        for piece in data.chunks(1 + usize::from(data[0]) % 9) {
            dec.push(piece);
            while let Ok(Some(f)) = dec.next_frame() {
                let _ = DataFrame::from_frame(&f);
                let _ = decode_control(&f.payload);
            }
        }
        let _ = dec.finish();
    }
}

#[test]
fn sized_resync_field_is_optional_and_skipped_when_false() {
    // The old form (no field) decodes with resync = false.
    let old = Frame {
        ty: FrameType::Sized,
        payload: br#"{"cols":100,"rows":30}"#.to_vec(),
    };
    assert_eq!(
        DataFrame::from_frame(&old).unwrap(),
        DataFrame::Sized(SizedMarker {
            cols: 100,
            rows: 30,
            resync: false,
            digest: None,
        })
    );
    // resync = false encodes byte-identically to the old form; true is written.
    let plain = DataFrame::Sized(SizedMarker {
        cols: 100,
        rows: 30,
        resync: false,
        digest: None,
    });
    assert_eq!(plain.to_frame().unwrap().payload, old.payload);
    let marked = DataFrame::Sized(SizedMarker {
        cols: 100,
        rows: 30,
        resync: true,
        digest: None,
    });
    assert_eq!(
        marked.to_frame().unwrap().payload,
        br#"{"cols":100,"rows":30,"resync":true}"#
    );
    // D-SS-79: the digest round-trips as a JSON integer, all 64 bits.
    let digested = DataFrame::Sized(SizedMarker {
        cols: 100,
        rows: 30,
        resync: false,
        digest: Some(u64::MAX),
    });
    let wire = digested.to_frame().unwrap();
    assert_eq!(
        wire.payload,
        format!(r#"{{"cols":100,"rows":30,"digest":{}}}"#, u64::MAX).as_bytes()
    );
    assert_eq!(DataFrame::from_frame(&wire).unwrap(), digested);
}

#[test]
fn resync_frame_is_empty_and_capped_like_input() {
    let mut wire = Vec::new();
    DataFrame::Resync
        .to_frame()
        .unwrap()
        .encode(&mut wire)
        .unwrap();
    assert_eq!(wire, [0, 0, 0, 1, 0x0B]);
    let (f, _) = decode_frame(&wire).unwrap();
    assert_eq!(DataFrame::from_frame(&f).unwrap(), DataFrame::Resync);
    assert_eq!(FrameType::Resync.cap(), MAX_DATA_PAYLOAD);
    let full = Frame {
        ty: FrameType::Resync,
        payload: vec![1],
    };
    assert_eq!(DataFrame::from_frame(&full), Err(FrameError::BadPayload));
}
