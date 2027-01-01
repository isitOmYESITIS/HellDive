//! Verifies that every event example in `protocol/helldive-protocol.v1.json`
//! round-trips cleanly against the Rust `ClientEvent` / `BrainEvent` types.

use std::fs;
use std::path::PathBuf;

use helldive_protocol::session::{BrainEvent, ClientEvent, Envelope};
use serde_json::Value;

fn schema_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("protocol")
        .join("helldive-protocol.v1.json")
}

#[test]
fn schema_metadata_and_examples_match_rust_types() {
    let raw = fs::read_to_string(schema_path()).expect("read helldive-protocol.v1.json");
    let doc: Value = serde_json::from_str(&raw).expect("valid JSON");

    assert_eq!(
        doc["$schema"],
        "https://json-schema.org/draft/2020-12/schema"
    );
    assert_eq!(doc["$id"], "urn:helldive:protocol:v1");

    let defs = doc["$defs"].as_object().expect("$defs object");

    let client_defs = [
        "SessionCreate",
        "InputTextAppend",
        "InputAudioEnd",
        "CommandResults",
        "InputNack",
        "TaskControl",
        "ConfirmReply",
        "ClientState",
        "MediaFrameMeta",
        "LiveControl",
        "AxElementsPayload",
        "MemorySet",
        "AnswerInsert",
        "DrawEvent",
        "RoutinesSet",
    ];
    for name in client_defs {
        let examples = defs[name]["examples"]
            .as_array()
            .unwrap_or_else(|| panic!("missing examples on $defs.{name}"));
        assert!(!examples.is_empty(), "empty examples on $defs.{name}");
        for ex in examples {
            let parsed: ClientEvent = serde_json::from_value(ex.clone())
                .unwrap_or_else(|e| panic!("$defs.{name} example failed ClientEvent parse: {e}"));
            let encoded = serde_json::to_value(&parsed).expect("serialize ClientEvent");
            let reparsed: ClientEvent = serde_json::from_value(encoded).expect("reparse");
            assert_eq!(reparsed, parsed, "$defs.{name} did not round-trip");
        }
    }

    let brain_defs = [
        "SessionCreated",
        "LabelUpdated",
        "ComputerCommands",
        "SafetyStarted",
        "SafetyFinished",
        "ConfirmRequestEvent",
        "SayEvent",
        "TaskUpdated",
        "ClockReportEvent",
        "ProtocolErrorEvent",
        "LiveStateEvent",
        "AxQueryEvent",
    ];
    for name in brain_defs {
        let examples = defs[name]["examples"]
            .as_array()
            .unwrap_or_else(|| panic!("missing examples on $defs.{name}"));
        assert!(!examples.is_empty(), "empty examples on $defs.{name}");
        for ex in examples {
            let parsed: BrainEvent = serde_json::from_value(ex.clone())
                .unwrap_or_else(|e| panic!("$defs.{name} example failed BrainEvent parse: {e}"));
            let encoded = serde_json::to_value(&parsed).expect("serialize BrainEvent");
            let reparsed: BrainEvent = serde_json::from_value(encoded).expect("reparse");
            assert_eq!(reparsed, parsed, "$defs.{name} did not round-trip");
        }
    }

    for ex in defs["ClientEnvelope"]["examples"].as_array().unwrap() {
        let _: Envelope<ClientEvent> = serde_json::from_value(ex.clone()).unwrap();
    }
    for ex in defs["BrainEnvelope"]["examples"].as_array().unwrap() {
        let _: Envelope<BrainEvent> = serde_json::from_value(ex.clone()).unwrap();
    }
}
