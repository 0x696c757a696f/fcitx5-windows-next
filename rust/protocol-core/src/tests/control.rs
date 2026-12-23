#![forbid(unsafe_code)]

//! Configuration and status area messages.

use super::*;

#[test]
fn hello_request_notification_event_is_optional() {
    let plain = encode_hello_request(&hello_request_input()).expect("encoded");
    let with_event_input = HelloRequest {
        notification_event: 0x1234,
        ..hello_request_input()
    };
    let with_event = encode_hello_request(&with_event_input).expect("encoded");
    assert_eq!(with_event.len(), plain.len() + 8);
    let decoded = decode_hello_request(&decode_frame(&with_event).expect("frame")).expect("hello");
    assert_eq!(decoded, with_event_input);
    let decoded = decode_hello_request(&decode_frame(&plain).expect("frame")).expect("hello");
    assert_eq!(decoded.notification_event, 0);
}

#[test]
fn config_request_and_response_round_trip() {
    let metadata = Metadata {
        request_id: 21,
        response_to: 0,
        engine_epoch: 99,
        session_id: 3,
        context_id: 0,
        composition_id: 0,
        revision: 0,
    };
    let get = ConfigRequest {
        metadata,
        operation: ConfigOperation::Get,
        uri: b"fcitx://config/inputmethod/shuangpin".to_vec(),
        value: Vec::new(),
    };
    let bytes = encode_config_request(&get).expect("encoded");
    let frame = decode_frame(&bytes).expect("frame");
    assert_eq!(frame.message_type, MessageType::ConfigRequest);
    assert_eq!(decode_config_request(&frame).expect("decoded"), get);

    let set = ConfigRequest {
        operation: ConfigOperation::Set,
        value: br#"{"ShuangpinProfile":"Xiaohe"}"#.to_vec(),
        ..get.clone()
    };
    let bytes = encode_config_request(&set).expect("encoded");
    let frame = decode_frame(&bytes).expect("frame");
    assert_eq!(decode_config_request(&frame).expect("decoded"), set);

    // Only Fcitx configuration URIs, and no value on a get.
    let mut foreign = get.clone();
    foreign.uri = b"file:///C:/Windows".to_vec();
    assert!(encode_config_request(&foreign).is_none());
    let mut get_with_value = get.clone();
    get_with_value.value = b"{}".to_vec();
    assert!(encode_config_request(&get_with_value).is_none());
    let mut with_context = get.clone();
    with_context.metadata.context_id = 7;
    assert!(encode_config_request(&with_context).is_none());

    // A configuration tree may exceed the hot frame limit.
    let response = ConfigResponse {
        metadata: Metadata {
            request_id: 22,
            response_to: 21,
            ..metadata
        },
        status: Status::Ok,
        payload: vec![b'x'; MAX_HOT_FRAME_SIZE],
    };
    let bytes = encode_config_response(&response).expect("encoded");
    let frame = decode_frame(&bytes).expect("frame");
    assert_eq!(frame.message_type, MessageType::ConfigResponse);
    assert_eq!(decode_config_response(&frame).expect("decoded"), response);
}

#[test]
fn status_area_request_and_response_round_trip() {
    let metadata = Metadata {
        request_id: 31,
        response_to: 0,
        engine_epoch: 99,
        session_id: 3,
        context_id: 7,
        composition_id: 0,
        revision: 0,
    };
    let request = StatusAreaRequest {
        metadata,
        activate: 12,
    };
    let bytes = encode_status_area_request(&request).expect("encoded");
    let frame = decode_frame(&bytes).expect("frame");
    assert_eq!(frame.message_type, MessageType::StatusAreaRequest);
    assert_eq!(
        decode_status_area_request(&frame).expect("decoded"),
        request
    );
    let mut without_context = request.clone();
    without_context.metadata.context_id = 0;
    assert!(encode_status_area_request(&without_context).is_none());

    let response = StatusAreaResponse {
        metadata: Metadata {
            request_id: 32,
            response_to: 31,
            context_id: 0,
            ..metadata
        },
        status: Status::Ok,
        payload: "im\trime\tRime\t中州韻\t白\n".as_bytes().to_vec(),
    };
    let bytes = encode_status_area_response(&response).expect("encoded");
    let frame = decode_frame(&bytes).expect("frame");
    assert_eq!(
        decode_status_area_response(&frame).expect("decoded"),
        response
    );
    assert_eq!(decode_and_reencode(&bytes).expect("round trip"), bytes);

    let mut oversized = response.clone();
    oversized.payload = vec![b'a'; MAX_STATUS_AREA_PAYLOAD_UTF8 + 1];
    assert!(encode_status_area_response(&oversized).is_none());
    let mut not_utf8 = response;
    not_utf8.payload = vec![0xff];
    assert!(encode_status_area_response(&not_utf8).is_none());
}

#[test]
fn status_area_payload_parses_what_it_writes() {
    let area = StatusArea {
        input_method_id: "rime".to_owned(),
        input_method_name: "Rime".to_owned(),
        input_method_native_name: "中州韻".to_owned(),
        short_label: "白".to_owned(),
        sub_mode: "白霜\t拼音".to_owned(),
        latin: true,
        hint_off: true,
        icon: "C:\\Users\\me\\Rime\\icons\\frost.ico".to_owned(),
        states: vec![StatusAreaState {
            text: "简体".to_owned(),
            common: true,
        }],
        task: StatusTask::Running,
        items: vec![
            StatusAreaItem {
                id: 4,
                text: "西文模式".to_owned(),
                checked: true,
                separator: false,
                task: false,
            },
            StatusAreaItem {
                separator: true,
                ..StatusAreaItem::default()
            },
            StatusAreaItem {
                id: 9,
                text: "重新部署".to_owned(),
                checked: false,
                separator: false,
                task: true,
            },
        ],
    };
    let parsed = StatusArea::parse(&area.to_payload());
    assert_eq!(parsed.sub_mode, "白霜 拼音");
    assert_eq!(parsed.items, area.items);
    assert_eq!(parsed.states, area.states);
    assert_eq!(parsed.task, StatusTask::Running);
    assert!(parsed.latin);
    assert_eq!(parsed.icon, area.icon);
    assert!(parsed.hint_off);
    assert!(!StatusArea::parse("im\tpinyin\tPinyin\t拼音\t拼\n").hint_off);
    assert!(StatusArea::parse("im\tpinyin\tPinyin\t拼音\t拼\n")
        .icon
        .is_empty());
    assert_eq!(parsed.input_method_native_name, "中州韻");

    // Unknown lines and entries without an id or text are skipped.
    let parsed =
        StatusArea::parse("future\tx\nitem\t0\t0\tNo id\nitem\t5\t0\t \nitem\tx\t0\tBad\n");
    assert!(parsed.items.is_empty());
}
