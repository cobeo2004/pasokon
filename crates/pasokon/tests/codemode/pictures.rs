use std::time::Duration;

use cua_spacesd_client::SpacesdClient;
use cua_spacesd_client::testing::{Fault, FaultProxy};
use serde_json::json;

use super::support::desk;

const JPEG: &str = "/9j/";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn attach_image_returns_its_number_and_lists_the_picture() {
    let desk = desk().await;
    let value = desk
        .json(
            "const n = await pasokon.attachImage({ image: '/9j/', mimeType: 'image/jpeg', width: 12, height: 34 }); return n;",
            5,
        )
        .await;
    assert_eq!(value["ok"], json!(true), "{value}");
    assert_eq!(value["result"], json!(1), "{value}");
    assert_eq!(
        value["images"],
        json!([{"width": 12, "height": 34, "mimeType": "image/jpeg"}]),
        "{value}"
    );
    assert_eq!(value["callsMade"], json!(0), "{value}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_returned_screenshot_is_attached() {
    let desk = desk().await;
    let value = desk
        .json(
            "return { image: '/9j/', mimeType: 'image/jpeg', width: 12, height: 34 };",
            5,
        )
        .await;
    assert_eq!(value["ok"], json!(true), "{value}");
    assert_eq!(value["result"], json!({"attachedImage": 1}), "{value}");
    assert_eq!(
        value["images"],
        json!([{"width": 12, "height": 34, "mimeType": "image/jpeg"}]),
        "{value}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn not_a_jpeg_and_bad_shapes_are_invalid_input() {
    let desk = desk().await;
    for shot in [
        "{ image: 'AAAA', mimeType: 'image/jpeg', width: 1, height: 1 }",
        "{ image: '/9j/', mimeType: 'image/png', width: 1, height: 1 }",
        "{ image: '/9j/', mimeType: 'image/jpeg', width: 1, height: 1, extra: 1 }",
        "{ image: 1, mimeType: 'image/jpeg', width: 1, height: 1 }",
    ] {
        let script = format!(
            "let code = ''; try {{ await pasokon.attachImage({shot}); }} catch (e) {{ code = e.code; }} return code;"
        );
        let value = desk.json(&script, 5).await;
        assert_eq!(value["ok"], json!(true), "{shot}: {value}");
        assert_eq!(value["result"], json!("invalid_input"), "{shot}: {value}");
        assert_eq!(value["images"], json!([]), "{shot}: {value}");
    }
    let value = desk
        .json(
            "return await pasokon.attachImage({ image: 'AAAA', mimeType: 'image/jpeg', width: 1, height: 1 });",
            5,
        )
        .await;
    assert_eq!(value["error"]["code"], json!("invalid_input"), "{value}");
    assert_eq!(
        value["error"]["message"],
        json!("The image is not valid."),
        "{value}"
    );
    assert_eq!(value["images"], json!([]), "{value}");

    let value = desk
        .json(
            "return { image: 'AAAA', mimeType: 'image/jpeg', width: 1, height: 1 };",
            5,
        )
        .await;
    assert_eq!(value["error"]["code"], json!("invalid_input"), "{value}");
    assert_eq!(value["images"], json!([]), "{value}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_fifth_picture_is_refused_and_the_script_goes_on() {
    let desk = desk().await;
    let value = desk
        .json(
            "const shot = { image: '/9j/', mimeType: 'image/jpeg', width: 1, height: 1 };\nfor (let i = 0; i < 4; i++) await pasokon.attachImage(shot);\nlet code = '';\ntry { await pasokon.attachImage(shot); } catch (e) { code = e.code; }\nreturn [code, await pasokon.attachImage(shot).catch(e => e.code)];",
            5,
        )
        .await;
    assert_eq!(value["ok"], json!(true), "{value}");
    assert_eq!(
        value["result"],
        json!(["image_limit_exceeded", "image_limit_exceeded"]),
        "{value}"
    );
    assert_eq!(value["images"].as_array().map(Vec::len), Some(4), "{value}");

    let value = desk
        .json(
            "const shot = { image: '/9j/', mimeType: 'image/jpeg', width: 1, height: 1 };\nfor (let i = 0; i < 4; i++) await pasokon.attachImage(shot);\nreturn await pasokon.attachImage(shot);",
            5,
        )
        .await;
    assert_eq!(
        value["error"]["code"],
        json!("image_limit_exceeded"),
        "{value}"
    );
    assert_eq!(
        value["error"]["message"],
        json!("A script can attach at most 4 pictures."),
        "{value}"
    );
    assert_eq!(value["images"].as_array().map(Vec::len), Some(4), "{value}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pictures_attached_before_a_stop_are_kept() {
    let desk = desk().await;
    let value = desk
        .json(
            &format!("await pasokon.attachImage({{ image: '{JPEG}', mimeType: 'image/jpeg', width: 4, height: 5 }});\nwhile (true) {{}}"),
            1,
        )
        .await;
    assert_eq!(value["error"]["code"], json!("script_timeout"), "{value}");
    assert_eq!(
        value["images"],
        json!([{"width": 4, "height": 5, "mimeType": "image/jpeg"}]),
        "{value}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_screenshot_on_its_way_at_a_stop_is_not_kept() {
    let desk = desk().await;
    let proxy = FaultProxy::start(desk.h.mock.addr).await;
    let client = SpacesdClient::connect_url(&proxy.url(), None)
        .await
        .expect("proxy client");
    desk.h.fake.set_client(desk.id, client);
    proxy.set(Fault::Latency(Duration::from_millis(1500)));
    let value = desk
        .json(
            "const shot = await pasokon.screenshot();\nawait pasokon.attachImage(shot);\nreturn 1;",
            1,
        )
        .await;
    assert_eq!(value["error"]["code"], json!("script_timeout"), "{value}");
    assert_eq!(value["callsMade"], json!(1), "{value}");
    assert_eq!(value["images"], json!([]), "{value}");
}
