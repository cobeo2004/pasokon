use std::collections::HashMap;
use std::time::Duration;

use cua_spacesd_client::pb;
use serde_json::{Value, json};

use crate::common::*;
use crate::facts::maybe_delete;

pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let sampler = LsofSampler::start("fact5");
    let result = inner().await;
    sampler.stop("fact5").print();
    result
}

fn trim(s: &str, n: usize) -> String {
    let s = s.replace('\n', " ");
    if s.chars().count() <= n {
        s
    } else {
        let mut out: String = s.chars().take(n).collect();
        out.push_str("...");
        out
    }
}

fn driver_window(v: &Value, title_needle: &str) -> Option<(u64, u64, f64, f64, f64, f64)> {
    let windows = v.get("windows")?.as_array()?;
    for w in windows {
        let title = w.get("title").and_then(Value::as_str).unwrap_or("");
        if title.contains(title_needle) {
            let pid = w.get("pid")?.as_u64()?;
            let wid = w.get("window_id")?.as_u64()?;
            let bounds = w.get("bounds")?;
            return Some((
                pid,
                wid,
                bounds.get("x")?.as_f64()?,
                bounds.get("y")?.as_f64()?,
                bounds.get("width")?.as_f64()?,
                bounds.get("height")?.as_f64()?,
            ));
        }
    }
    None
}

async fn inner() -> Result<(), Box<dyn std::error::Error>> {
    let cua = open_cua()?;
    let spaces = cua.spaces();
    if let Some(old) = find_space(&spaces, "pasokon-b0-5").await {
        delete_space(&spaces, &old.id).await;
    }
    let info = create_space(&spaces, "pasokon-b0-5", HashMap::new()).await?;
    let id = info.id.clone();
    let result = async {
        let space = spaces.space(id.clone()).await?;
        let spacesd = space.spacesd()?;
        let raw = spacesd.inner().clone();
        raw.wait_desktop_ready(Duration::from_secs(120)).await?;

        // Save DriverService.ListTools fixture.
        let tools_resp = raw
            .driver()
            .list_tools(pb::ListToolsRequest {})
            .await?
            .into_inner();
        let tools: Vec<Value> = tools_resp
            .tools
            .iter()
            .map(|t| {
                let schema: Value =
                    serde_json::from_str(&t.input_schema_json).unwrap_or(Value::Null);
                json!({
                    "name": t.name,
                    "description": t.description,
                    "input_schema": schema,
                    "input_schema_json": t.input_schema_json,
                    "output_schema_json": t.output_schema_json,
                    "read_only": t.read_only,
                    "destructive": t.destructive,
                })
            })
            .collect();
        let fixture_dir = fixtures_dir();
        std::fs::create_dir_all(&fixture_dir)?;
        let tools_doc = json!({
            "contract_version": tools_resp.contract_version,
            "tools": tools,
        });
        std::fs::write(
            fixture_dir.join("driver-tools.json"),
            serde_json::to_string_pretty(&tools_doc)?,
        )?;
        println!(
            "fact5: saved ListTools contract_version={} tools={} to {}",
            tools_resp.contract_version,
            tools_resp.tools.len(),
            fixture_dir.join("driver-tools.json").display()
        );

        // Start the local fixture apps (form window + HTTP server).
        let f = space
            .bash("cua-fixtures start form; cua-fixtures start http".into(), Some(60_000))
            .await?;
        println!("fact5: fixtures start exit={:?} out={}", f.exit_code, trim(&f.stdout, 300));
        tokio::time::sleep(Duration::from_millis(800)).await;

        // Driver list_windows (numeric ids for driver tools).
        let (dw, _) = driver_call(&raw, "list_windows", json!({})).await?;
        let (form_pid, form_wid, fx, fy, fw, fh) =
            driver_window(&dw, "CUA Fixture Form").ok_or("form window not listed by driver")?;
        println!(
            "fact5: form window driver pid={form_pid} window_id={form_wid} bounds=({fx},{fy},{fw},{fh})"
        );

        // 1. get_desktop_state
        match driver_call(&raw, "get_desktop_state", json!({})).await {
            Ok((v, _)) => println!(
                "fact5: get_desktop_state -> ok keys={:?}",
                v.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>()).unwrap_or_default()
            ),
            Err(e) => println!("fact5: get_desktop_state -> ERR {}", trim(&e, 240)),
        }

        // 2. get_accessibility_tree -> get_window_state
        match driver_call(
            &raw,
            "get_window_state",
            json!({"pid": form_pid, "window_id": form_wid, "include_accessibility_tree": true, "include_screenshot": false}),
        )
        .await
        {
            Ok((v, _)) => {
                let tree = v.get("tree_markdown").and_then(Value::as_str).unwrap_or("");
                println!(
                    "fact5: get_accessibility_tree -> get_window_state ok element_count={} tree={}",
                    v.get("element_count").and_then(Value::as_u64).unwrap_or(0),
                    trim(tree, 300)
                );
            }
            Err(e) => println!("fact5: get_accessibility_tree -> get_window_state ERR {}", trim(&e, 240)),
        }

        // 3. list_apps
        match driver_call(&raw, "list_apps", json!({})).await {
            Ok((v, _)) => {
                let apps = v.get("apps").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
                let chromium = v
                    .get("apps")
                    .and_then(Value::as_array)
                    .and_then(|a| {
                        a.iter().find(|x| {
                            x.get("name")
                                .and_then(Value::as_str)
                                .is_some_and(|n| n.to_ascii_lowercase().contains("chromium"))
                        })
                    })
                    .cloned();
                println!(
                    "fact5: list_apps -> ok count={apps} chromium_entry={}",
                    trim(&chromium.unwrap_or(Value::Null).to_string(), 260)
                );
            }
            Err(e) => println!("fact5: list_apps -> ERR {}", trim(&e, 240)),
        }

        // 4. set_window_frame
        let target_x = fx + 30.0;
        let target_y = fy + 30.0;
        match driver_call(
            &raw,
            "set_window_frame",
            json!({"pid": form_pid, "window_id": form_wid, "x": target_x, "y": target_y, "width": 520.0, "height": 400.0}),
        )
        .await
        {
            Ok((v, _)) => {
                tokio::time::sleep(Duration::from_millis(300)).await;
                let (_, _, nx, ny, nw, nh) = driver_call(&raw, "list_windows", json!({"pid": form_pid}))
                    .await
                    .ok()
                    .and_then(|(lw, _)| driver_window(&lw, "CUA Fixture Form"))
                    .unwrap_or((0, 0, 0.0, 0.0, 0.0, 0.0));
                println!(
                    "fact5: set_window_frame -> ok result={} readback=({nx},{ny},{nw},{nh})",
                    trim(&v.to_string(), 260)
                );
            }
            Err(e) => println!("fact5: set_window_frame -> ERR {}", trim(&e, 240)),
        }

        // 5. screenshot
        match raw
            .computer()
            .screenshot(pb::ScreenshotRequest {
                format: pb::ImageFormat::Jpeg as i32,
                quality: 80,
                max_dimension: 960,
                ..Default::default()
            })
            .await
        {
            Ok(r) => {
                let r = r.into_inner();
                let size = r.image_size.unwrap_or_default();
                println!(
                    "fact5: screenshot -> ComputerService.Screenshot ok bytes={} size={}x{}",
                    r.image.len(),
                    size.width,
                    size.height
                );
            }
            Err(e) => println!("fact5: screenshot -> ERR {e}"),
        }

        // 6. click (form Name entry at relative 150,28)
        let click_x = fx + 150.0;
        let click_y = fy + 28.0;
        match raw
            .computer()
            .pointer(pb::PointerRequest {
                target: None,
                action: Some(pb::pointer_request::Action::Click(pb::PointerClick {
                    position: Some(pb::Point { x: click_x, y: click_y }),
                    button: pb::MouseButton::Left as i32,
                    count: 1,
                    modifiers: vec![],
                })),
            })
            .await
        {
            Ok(r) => println!(
                "fact5: click -> ComputerService.Pointer Click ok report={:?}",
                r.into_inner().report.map(|d| format!("delivery={} focus_changed={} pointer_moved={} detail={}", d.delivery, d.focus_changed, d.pointer_moved, d.detail))
            ),
            Err(e) => println!("fact5: click -> ERR {}", trim(&e.to_string(), 240)),
        }

        tokio::time::sleep(Duration::from_millis(250)).await;
        // 10. type_text (into focused Name entry)
        match raw
            .computer()
            .keyboard(pb::KeyboardRequest {
                target: None,
                action: Some(pb::keyboard_request::Action::Type(pb::KeyboardType {
                    text: "pasokon".into(),
                    mode: pb::TextEntryMode::Keystrokes as i32,
                    delay: None,
                })),
            })
            .await
        {
            Ok(r) => println!(
                "fact5: type_text -> ComputerService.Keyboard Type ok delivered={:?}",
                r.into_inner().report.map(|d| format!("delivery={} focus_changed={} pointer_moved={} detail={}", d.delivery, d.focus_changed, d.pointer_moved, d.detail))
            ),
            Err(e) => println!("fact5: type_text -> ERR {}", trim(&e.to_string(), 240)),
        }

        // 11. press_key (Enter)
        match raw
            .computer()
            .keyboard(pb::KeyboardRequest {
                target: None,
                action: Some(pb::keyboard_request::Action::Press(pb::KeyboardPress {
                    key: Some(pb::KeyInput {
                        key: Some(pb::key_input::Key::Named(pb::Key::Enter as i32)),
                    }),
                    modifiers: vec![],
                    repeat: 1,
                })),
            })
            .await
        {
            Ok(r) => println!(
                "fact5: press_key -> ComputerService.Keyboard Press Enter ok delivered={:?}",
                r.into_inner().report.map(|d| format!("delivery={} focus_changed={} pointer_moved={} detail={}", d.delivery, d.focus_changed, d.pointer_moved, d.detail))
            ),
            Err(e) => println!("fact5: press_key -> ERR {}", trim(&e.to_string(), 240)),
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        let form_log = space
            .bash(
                "grep -E 'entry_changed|entry_activate' /tmp/cua-fixtures/form.jsonl | tail -n 4".into(),
                Some(10_000),
            )
            .await?;
        println!("fact5: form fixture log tail: {}", trim(&form_log.stdout, 900));

        // 7. move_mouse
        match raw
            .computer()
            .pointer(pb::PointerRequest {
                target: None,
                action: Some(pb::pointer_request::Action::Move(pb::PointerMove {
                    position: Some(pb::Point { x: 200.0, y: 200.0 }),
                    duration: None,
                })),
            })
            .await
        {
            Ok(r) => println!(
                "fact5: move_mouse -> ComputerService.Pointer Move ok delivered={:?}",
                r.into_inner().report.map(|d| format!("delivery={} focus_changed={} pointer_moved={} detail={}", d.delivery, d.focus_changed, d.pointer_moved, d.detail))
            ),
            Err(e) => println!("fact5: move_mouse -> ERR {}", trim(&e.to_string(), 240)),
        }

        // 8. drag
        match raw
            .computer()
            .pointer(pb::PointerRequest {
                target: None,
                action: Some(pb::pointer_request::Action::Drag(pb::PointerDrag {
                    from: Some(pb::Point { x: 220.0, y: 220.0 }),
                    to: Some(pb::Point { x: 320.0, y: 280.0 }),
                    path: vec![],
                    button: pb::MouseButton::Left as i32,
                    duration: None,
                    modifiers: vec![],
                })),
            })
            .await
        {
            Ok(r) => println!(
                "fact5: drag -> ComputerService.Pointer Drag ok delivered={:?}",
                r.into_inner().report.map(|d| format!("delivery={} focus_changed={} pointer_moved={} detail={}", d.delivery, d.focus_changed, d.pointer_moved, d.detail))
            ),
            Err(e) => println!("fact5: drag -> ERR {}", trim(&e.to_string(), 240)),
        }

        // 9. scroll
        match raw
            .computer()
            .pointer(pb::PointerRequest {
                target: None,
                action: Some(pb::pointer_request::Action::Scroll(pb::PointerScroll {
                    position: Some(pb::Point { x: 200.0, y: 200.0 }),
                    delta_x: 0.0,
                    delta_y: 2.0,
                    unit: pb::ScrollUnit::Line as i32,
                })),
            })
            .await
        {
            Ok(r) => println!(
                "fact5: scroll -> ComputerService.Pointer Scroll ok delivered={:?}",
                r.into_inner().report.map(|d| format!("delivery={} focus_changed={} pointer_moved={} detail={}", d.delivery, d.focus_changed, d.pointer_moved, d.detail))
            ),
            Err(e) => println!("fact5: scroll -> ERR {}", trim(&e.to_string(), 240)),
        }

        // 12. get_screen_size -> ListDisplays
        match raw.computer().list_displays(pb::ListDisplaysRequest {}).await {
            Ok(r) => {
                let r = r.into_inner();
                let primary = r.displays.iter().find(|d| d.primary).or(r.displays.first());
                println!(
                    "fact5: get_screen_size -> ComputerService.ListDisplays ok count={} primary={}",
                    r.displays.len(),
                    primary
                        .map(|d| format!(
                            "{} {}x{} scale={}",
                            d.id,
                            d.native_size.as_ref().map(|s| s.width).unwrap_or(0),
                            d.native_size.as_ref().map(|s| s.height).unwrap_or(0),
                            d.scale_factor
                        ))
                        .unwrap_or_else(|| "none".into())
                );
            }
            Err(e) => println!("fact5: get_screen_size -> ERR {e}"),
        }

        // 13. list_windows -> WindowsService
        let win_list = raw
            .windows()
            .list_windows(pb::ListWindowsRequest::default())
            .await?
            .into_inner();
        let titles: Vec<String> = win_list
            .windows
            .iter()
            .take(6)
            .map(|w| w.title.clone())
            .collect();
        println!(
            "fact5: list_windows -> WindowsService.ListWindows ok count={} titles={titles:?}",
            win_list.windows.len()
        );
        let form_win = win_list
            .windows
            .iter()
            .find(|w| w.title.contains("CUA Fixture Form"))
            .cloned();

        // 14. launch_app -> WindowsService.LaunchApp (Chromium on local fixture page)
        match raw
            .windows()
            .launch_app(pb::LaunchAppRequest {
                app: Some(pb::AppSpec {
                    app: Some(pb::app_spec::App::Name("chromium".into())),
                }),
                args: vec![
                    "--no-first-run".into(),
                    "--no-default-browser-check".into(),
                    "http://127.0.0.1:18080/".into(),
                ],
                ..Default::default()
            })
            .await
        {
            Ok(r) => {
                let r = r.into_inner();
                let mut found = None;
                for _ in 0..30 {
                    let list = raw
                        .windows()
                        .list_windows(pb::ListWindowsRequest::default())
                        .await?
                        .into_inner();
                    found = list.windows.into_iter().find(|w| {
                        w.title.contains("CUA Fixture Page")
                            || (w
                                .app
                                .as_ref()
                                .is_some_and(|a| a.name.to_ascii_lowercase().contains("chromium"))
                                && w.app.as_ref().is_some_and(|a| a.pid == r.pid))
                    });
                    if found.is_some() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
                println!(
                    "fact5: launch_app -> WindowsService.LaunchApp ok pid={} window={:?}",
                    r.pid,
                    found.as_ref().map(|w| (w.title.clone(), w.app.as_ref().map(|a| a.pid)))
                );
            }
            Err(e) => println!("fact5: launch_app -> ERR {e}"),
        }

        // 15. focus_window -> WindowsService.ActivateWindow
        if let Some(w) = &form_win {
            match raw
                .windows()
                .activate_window(pb::ActivateWindowRequest {
                    window: w.r#ref.clone(),
                })
                .await
            {
                Ok(r) => {
                    let r = r.into_inner();
                    println!(
                        "fact5: focus_window -> WindowsService.ActivateWindow ok focused={:?} title={:?}",
                        r.window.as_ref().map(|x| x.focused),
                        r.window.as_ref().map(|x| x.title.clone())
                    );
                }
                Err(e) => println!("fact5: focus_window -> ERR {e}"),
            }
        } else {
            println!("fact5: focus_window -> ERR form window missing");
        }

        if let Some(w) = &form_win {
            match raw
                .windows()
                .set_window_bounds(pb::SetWindowBoundsRequest {
                    window: w.r#ref.clone(),
                    position: Some(pb::Point { x: target_x, y: target_y }),
                    width: Some(520.0),
                    height: Some(400.0),
                })
                .await
            {
                Ok(r) => {
                    let r = r.into_inner();
                    println!(
                        "fact5: alternative WindowsService.SetWindowBounds ok bounds={:?}",
                        r.window.as_ref().and_then(|x| x.bounds.as_ref()).map(|b| (b.x, b.y, b.width, b.height))
                    );
                }
                Err(e) => println!("fact5: alternative WindowsService.SetWindowBounds ERR {e}"),
            }
        }

        // 16-20. Browser tools through cua-driver
        let prep = driver_call(
            &raw,
            "browser_prepare",
            json!({"session": "b0", "allow_launch": true, "profile": {"mode": "isolated_new"}}),
        )
        .await;
        let (bpid, bwid, target, tab) = match &prep {
            Ok((v, _)) => {
                let pid = v.get("prepared_pid").and_then(Value::as_u64).unwrap_or(0);
                let wid = v.get("window_id").and_then(Value::as_u64).unwrap_or(0);
                let target = v
                    .get("target_id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let tab = v
                    .pointer("/tabs/0/tab_id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                println!(
                    "fact5: browser_open -> browser_prepare ok pid={pid} window_id={wid} target_id_present={} tab_present={}",
                    !target.is_empty(),
                    !tab.is_empty()
                );
                (pid, wid, target, tab)
            }
            Err(e) => {
                println!("fact5: browser_open -> browser_prepare ERR {}", trim(e, 240));
                (0, 0, String::new(), String::new())
            }
        };
        if !target.is_empty() {
            match driver_call(
                &raw,
                "browser_cdp",
                json!({"session": "b0", "target_id": target, "tab_id": tab, "method": "Page.navigate", "params": {"url": "http://127.0.0.1:18080/"}}),
            )
            .await
            {
                Ok((v, _)) => println!(
                    "fact5: browser_open -> browser_cdp Page.navigate ok status={}",
                    v.get("status").and_then(Value::as_str).unwrap_or("")
                ),
                Err(e) => println!("fact5: browser_open -> Page.navigate ERR {}", trim(&e, 240)),
            }
            tokio::time::sleep(Duration::from_millis(700)).await;

            // browser_state -> get_browser_state
            match driver_call(
                &raw,
                "get_browser_state",
                json!({"session": "b0", "pid": bpid, "window_id": bwid}),
            )
            .await
            {
                Ok((v, _)) => println!(
                    "fact5: browser_state -> get_browser_state ok status={} tabs={} active_url={}",
                    v.get("status").and_then(Value::as_str).unwrap_or(""),
                    v.get("tabs").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0),
                    v.pointer("/tabs/0/url").and_then(Value::as_str).unwrap_or("")
                ),
                Err(e) => println!("fact5: browser_state -> ERR {}", trim(&e, 240)),
            }

            let eval = driver_call(
                &raw,
                "browser_cdp",
                json!({"session": "b0", "target_id": target, "tab_id": tab, "method": "Runtime.evaluate", "params": {"expression": "JSON.stringify({title: document.title, rect: document.getElementById('q')?.getBoundingClientRect().toJSON()})", "returnByValue": true}}),
            )
            .await;
            let rect = eval
                .as_ref()
                .ok()
                .and_then(|(v, _)| v.pointer("/result/result/value").and_then(Value::as_str))
                .and_then(|s| serde_json::from_str::<Value>(s).ok());
            if let Some(r) = &rect {
                let x = r.pointer("/rect/x").and_then(Value::as_f64).unwrap_or(100.0) + 40.0;
                let y = r.pointer("/rect/y").and_then(Value::as_f64).unwrap_or(260.0) + 10.0;
                let press = driver_call(
                    &raw,
                    "browser_cdp",
                    json!({"session": "b0", "target_id": target, "tab_id": tab, "method": "Input.dispatchMouseEvent", "params": {"type": "mousePressed", "x": x, "y": y, "button": "left", "clickCount": 1}, "delivery_mode": "foreground"}),
                )
                .await;
                let release = driver_call(
                    &raw,
                    "browser_cdp",
                    json!({"session": "b0", "target_id": target, "tab_id": tab, "method": "Input.dispatchMouseEvent", "params": {"type": "mouseReleased", "x": x, "y": y, "button": "left", "clickCount": 1}, "delivery_mode": "foreground"}),
                )
                .await;
                println!(
                    "fact5: browser_click -> browser_cdp Input.dispatchMouseEvent pressed={} released={} at ({x:.1},{y:.1}) title={}",
                    press.is_ok(),
                    release.is_ok(),
                    r.get("title").and_then(Value::as_str).unwrap_or("")
                );
            } else {
                println!("fact5: browser_click -> ERR could not read #q rect from Runtime.evaluate");
            }
            match driver_call(
                &raw,
                "browser_cdp",
                json!({"session": "b0", "target_id": target, "tab_id": tab, "method": "Input.insertText", "params": {"text": "b0-browser"}, "delivery_mode": "foreground"}),
            )
            .await
            {
                Ok((v, _)) => println!(
                    "fact5: browser_type -> browser_cdp Input.insertText ok status={}",
                    v.get("status").and_then(Value::as_str).unwrap_or("")
                ),
                Err(e) => println!("fact5: browser_type -> ERR {}", trim(&e, 240)),
            }
            match driver_call(
                &raw,
                "browser_cdp",
                json!({"session": "b0", "target_id": target, "tab_id": tab, "method": "Runtime.evaluate", "params": {"expression": "JSON.stringify({q: document.getElementById('q').value})", "returnByValue": true}}),
            )
            .await
            {
                Ok((v, _)) => println!(
                    "fact5: browser_type verify -> {}",
                    trim(
                        v.pointer("/result/result/value")
                            .and_then(Value::as_str)
                            .unwrap_or(""),
                        200
                    )
                ),
                Err(e) => println!("fact5: browser_type verify ERR {}", trim(&e, 240)),
            }
            match driver_call(
                &raw,
                "browser_cdp",
                json!({"session": "b0", "target_id": target, "tab_id": tab, "method": "Runtime.evaluate", "params": {"expression": "1+1", "returnByValue": true}}),
            )
            .await
            {
                Ok((v, _)) => println!(
                    "fact5: browser_eval -> browser_cdp Runtime.evaluate 1+1 result={}",
                    trim(
                        &v.pointer("/result/result/value")
                            .map(Value::to_string)
                            .unwrap_or_default(),
                        120
                    )
                ),
                Err(e) => println!("fact5: browser_eval -> ERR {}", trim(&e, 240)),
            }
        }

        // 21. exec -> ProcessService.StartProcess (raw stream)
        let mut stream = raw
            .process()
            .start_process(pb::StartProcessRequest {
                config: Some(pb::ProcessConfig {
                    command: "/bin/sh".into(),
                    args: vec!["-c".into(), "echo pasokon-b0-exec".into()],
                    ..Default::default()
                }),
                ..Default::default()
            })
            .await?
            .into_inner();
        let mut stdout = String::new();
        let mut exit_code = None;
        while let Some(resp) = stream.message().await? {
            if let Some(ev) = resp.event {
                match ev.event {
                    Some(pb::process_event::Event::Data(d)) => {
                        if let Some(pb::process_data::Output::Stdout(b)) = d.output {
                            stdout.push_str(&String::from_utf8_lossy(&b));
                        }
                    }
                    Some(pb::process_event::Event::End(end)) => {
                        exit_code = end.exit_code;
                        break;
                    }
                    _ => {}
                }
            }
        }
        println!(
            "fact5: exec -> ProcessService.StartProcess ok exit={exit_code:?} stdout={:?}",
            stdout.trim()
        );

        // 22-27. FilesystemService
        let fs_path = "/home/cua/pasokon-b0-fs.txt";
        let write_res = raw
            .upload(fs_path, b"pasokon-b0-fs-content".to_vec(), Default::default())
            .await;
        match &write_res {
            Ok(r) => println!(
                "fact5: fs_write -> FilesystemService.WriteFile (upload) ok bytes={} sha_len={}",
                r.size,
                r.sha256.len()
            ),
            Err(e) => println!("fact5: fs_write -> ERR {e}"),
        }
        match raw.download(fs_path).await {
            Ok(bytes) => println!(
                "fact5: fs_read -> FilesystemService.ReadFile (download) ok bytes={} text={:?}",
                bytes.len(),
                String::from_utf8_lossy(&bytes)
            ),
            Err(e) => println!("fact5: fs_read -> ERR {e}"),
        }
        match raw.list_dir("/home/cua", 1).await {
            Ok(entries) => println!(
                "fact5: fs_list -> FilesystemService.ListDir ok entries={} found_fs_file={}",
                entries.len(),
                entries.iter().any(|e| e.name == "pasokon-b0-fs.txt")
            ),
            Err(e) => println!("fact5: fs_list -> ERR {e}"),
        }
        let tmp_dir = cua_home().join("tmp");
        std::fs::create_dir_all(&tmp_dir)?;
        let host_in = tmp_dir.join("pasokon-b0-copy-in.txt");
        std::fs::write(&host_in, b"pasokon-b0-copy-in-body")?;
        let in_bytes = std::fs::read(&host_in)?;
        std::fs::remove_file(&host_in)?;
        let check_in = in_bytes.len() <= 10 * 1024 * 1024;
        match raw
            .upload(
                "/home/cua/pasokon-b0-copy-in.txt",
                in_bytes.clone(),
                Default::default(),
            )
            .await
        {
            Ok(r) => println!(
                "fact5: fs_copy_in -> FilesystemService.WriteFile (upload) ok host_bytes={} size_check_10MiB={check_in} uploaded={}",
                in_bytes.len(),
                r.size
            ),
            Err(e) => println!("fact5: fs_copy_in -> ERR {e}"),
        }
        let guest_path = "/home/cua/pasokon-b0-copy-in.txt";
        match raw.stat(guest_path).await {
            Ok(entry) => {
                let out_bytes = if entry.size <= 10 * 1024 * 1024 {
                    raw.download(guest_path).await.ok()
                } else {
                    None
                };
                match out_bytes {
                    Some(bytes) => {
                        let host_out = tmp_dir.join("pasokon-b0-copy-out.txt");
                        std::fs::write(&host_out, &bytes)?;
                        let written_back = std::fs::read(&host_out)?;
                        std::fs::remove_file(&host_out)?;
                        println!(
                            "fact5: fs_copy_out -> FilesystemService.ReadFile (stat+download) ok guest_size={} size_check_10MiB={} host_same={}",
                            entry.size,
                            entry.size <= 10 * 1024 * 1024,
                            bytes == in_bytes && written_back == in_bytes
                        );
                    }
                    None => println!("fact5: fs_copy_out -> ERR empty or over 10 MiB"),
                }
            }
            Err(e) => println!("fact5: fs_copy_out -> ERR {e}"),
        }

        println!(
            "fact5: daemon-only tools request_human_takeover, takeover_status, space_info, space_list -> not tested (no pasokon daemon in B0)"
        );
        Ok::<(), Box<dyn std::error::Error>>(())
    }
    .await;
    maybe_delete(&spaces, Some(&id)).await;
    result
}
