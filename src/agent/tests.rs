use super::*;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::Duration,
};

fn request(listener: &TcpListener) -> Result<(TcpStream, String, Value)> {
    let (socket, _) = listener.accept()?;
    socket.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = BufReader::new(socket.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let target = line
        .split_whitespace()
        .nth(1)
        .context("Missing HTTP target")?
        .to_owned();
    let mut length = 0;
    loop {
        line.clear();
        ensure!(reader.read_line(&mut line)? > 0, "Incomplete HTTP headers");
        if line == "\r\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse()?;
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    Ok((
        socket,
        target,
        if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body)?
        },
    ))
}

fn stream_headers(socket: &mut TcpStream) -> Result<()> {
    write!(
        socket,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
    )?;
    Ok(())
}
fn event(socket: &mut TcpStream, data: Value) -> Result<()> {
    write!(socket, "data: {data}\r\n\r\n")?;
    socket.flush()?;
    Ok(())
}

fn wait_until(mut check: impl FnMut() -> bool) {
    let start = Instant::now();
    while !check() {
        assert!(
            start.elapsed() < Duration::from_secs(8),
            "Timed out waiting for chat"
        );
        thread::sleep(Duration::from_millis(4));
    }
}

#[test]
fn streamed_chat_waits_for_review_and_persists_the_meter_and_searchable_plan() -> Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let base = format!("http://{}/v1", listener.local_addr()?);
    let (release, gate) = channel();
    let server = thread::spawn(move || -> Result<()> {
        let (mut socket, target, _) = request(&listener)?;
        assert_eq!(target, "/v1/models");
        let catalog = r#"{"data":[{"id":"fixture","display_name":"Fixture model"}]}"#;
        write!(
            socket,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{catalog}",
            catalog.len()
        )?;
        drop(socket);
        let (mut socket, target, body) = request(&listener)?;
        assert_eq!(target, "/v1/chat/completions");
        assert_eq!(body["stream"], true);
        assert_eq!(body["tools"].as_array().unwrap().len(), 1);
        assert_eq!(body["tools"][0]["function"]["name"], "autoschematic");
        assert_eq!(body["stream_options"]["include_usage"], true);
        let actions = body["tools"][0]["function"]["parameters"]["properties"]["action"]["enum"]
            .as_array()
            .unwrap();
        assert!(!actions.contains(&json!("write")));
        assert!(!actions.contains(&json!("install")));
        assert!(actions.contains(&json!("plan")));
        stream_headers(&mut socket)?;
        event(
            &mut socket,
            json!({"choices":[{"delta":{"content":"Planning café."}}]}),
        )?;
        event(
            &mut socket,
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call","type":"function","function":{"name":"autoschematic","arguments":"{\"action\":\"plan\""}}]}}]}),
        )?;
        gate.recv_timeout(Duration::from_secs(8))?;
        event(
            &mut socket,
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":",\"paths\":[\"dev/route.tf\"]}"}}]},"finish_reason":"tool_calls"}]}),
        )?;
        event(
            &mut socket,
            json!({"choices":[],"usage":{"prompt_tokens":55,"completion_tokens":10}}),
        )?;
        write!(socket, "data: [DONE]\r\n\r\n")?;
        drop(socket);
        let (mut socket, _, body) = request(&listener)?;
        let result = body["messages"].as_array().unwrap().last().unwrap();
        assert_eq!(result["role"], "tool");
        assert_eq!(result["tool_call_id"], "call");
        assert!(result["content"].as_str().unwrap().contains("denied"));
        // Even a provider that ignores the schema must not be able to edit files.
        stream_headers(&mut socket)?;
        event(
            &mut socket,
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"write","type":"function",
            "function":{"name":"autoschematic","arguments":json!({"action":"write","path":"dev/route.tf","content":"changed"}).to_string()}}]},
            "finish_reason":"tool_calls"}],"usage":{"prompt_tokens":10,"completion_tokens":2}}),
        )?;
        write!(socket, "data: [DONE]\r\n\r\n")?;
        drop(socket);
        let (mut socket, _, body) = request(&listener)?;
        let result = body["messages"].as_array().unwrap().last().unwrap();
        assert_eq!(result["tool_call_id"], "write");
        assert!(result["content"].as_str().unwrap().contains("disabled"));
        stream_headers(&mut socket)?;
        event(
            &mut socket,
            json!({"choices":[{"delta":{"content":"Left unchanged."},"finish_reason":"stop"}],"usage":{"prompt_tokens":90,"completion_tokens":3}}),
        )?;
        write!(socket, "data: [DONE]\r\n\r\n")?;
        Ok(())
    });
    let temp = tempfile::tempdir()?;
    let directory = temp.path();
    let root = directory.join("worktree");
    let file = History::file(directory, &root)?;
    let mut history = History::default();
    history.add(Provider::Compatible);
    history.save(&file)?;
    std::fs::write(
        directory.join("agent-accounts.json"),
        json!({"compatible_base":base}).to_string(),
    )?;
    let mut chat = Session::open(directory, &root)?;
    wait_until(|| {
        chat.updates();
        chat.history.selected().model == "fixture"
    });
    let id = chat.history.selected;
    chat.action(
        Action::Budget {
            limit: Some(1.),
            rates: Some(spending::Rates {
                input: 1.,
                output: 2.,
            }),
        },
        |_| unreachable!(),
    )?;
    chat.action(
        Action::Send {
            text: "Inspect the route".into(),
        },
        |_| unreachable!(),
    )?;
    wait_until(|| {
        chat.poll_model(|_| panic!("Dispatched unfinished tool arguments"));
        chat.view()["partial"] == "Planning café."
    });
    assert!(chat.history.selected().spending.held_micros > 0);
    release.send(())?;
    let mut dispatches = 0;
    wait_until(|| {
        chat.poll_model(|c| {
            assert!(matches!(c,Command::Agent(Tool::Plan{paths}) if paths == [Path::new("dev/route.tf")]));
            dispatches += 1;
            Ok(71)
        });
        dispatches == 1
    });
    assert!(chat.worker_event(&json!({"id":71,"data":{"review":{"id":71,"status":"pending","message":"One change","rows":[
        {"path":"dev/route.tf","prefix":"dev","connector":"fixture","change":"Update","diff":"-old\n+planned destination","operations":[]}
    ]}}})));
    assert_eq!(chat.view()["phase"], "review");
    chat.action(
        Action::Decide {
            id: 71,
            approve: false,
        },
        |c| {
            assert!(matches!(
                c,
                Command::Review {
                    plan: 71,
                    approve: false
                }
            ));
            Ok(72)
        },
    )?;
    assert!(chat.worker_event(
        &json!({"id":72,"data":{"status":"denied","message":"Kept live configuration."}})
    ));
    wait_until(|| {
        chat.poll_model(|_| unreachable!());
        chat.run.is_none()
    });
    server.join().unwrap()?;
    assert_eq!(chat.history.selected().usage.steps, 3);
    assert_eq!(chat.history.selected().spending.held_micros, 0);
    assert_eq!(chat.history.selected().spending.spent_micros, 185);
    chat.action(Action::New, |_| unreachable!())?;
    chat.action(
        Action::Search {
            query: "Planned Destination".into(),
        },
        |_| unreachable!(),
    )?;
    assert_eq!(chat.view()["results"][0]["id"], id);
    assert_eq!(chat.view()["results"][0]["index"], 2);
    let saved = History::load(&file)?;
    let prior = saved.get(id).unwrap();
    assert!(matches!(&prior.entries[1],Entry::Assistant{text} if text=="Planning café."));
    assert!(matches!(&prior.entries[2],Entry::Plan{review} if review.status==Status::Denied));
    assert_eq!(prior.spending.spent_micros, 185);
    Ok(())
}

#[test]
fn manual_review_needs_no_provider_and_retains_results() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let root = directory.path().join("worktree");
    let mut chat = Session::open(directory.path(), &root)?;
    assert!(!chat.history.selected().allow_edits);
    chat.action(Action::LocalEdits { enabled: true }, |_| unreachable!())?;
    chat.action(Action::New, |_| unreachable!())?;
    assert!(!chat.history.selected().allow_edits);
    chat.action(
        Action::Plan {
            paths: vec!["dev/app.ron".into()],
        },
        |cmd| {
            assert!(matches!(cmd, Command::Agent(Tool::Plan { .. })));
            Ok(12)
        },
    )?;
    assert!(
        chat.action(Action::LocalEdits { enabled: true }, |_| unreachable!())
            .is_err()
    );
    assert!(chat.worker_event(&json!({"id":12,"data":{"review":{
        "id":12,"status":"pending","message":"Review this change",
        "rows":[{"path":"dev/app.ron","prefix":"dev","connector":"app","change":"Update",
                 "operations":[{"op_definition":"update","writes_outputs":[]}]}]
    }}})));
    assert_eq!(chat.view()["phase"], "review");
    chat.action(
        Action::Decide {
            id: 12,
            approve: true,
        },
        |cmd| {
            assert!(matches!(
                cmd,
                Command::Review {
                    plan: 12,
                    approve: true
                }
            ));
            Ok(13)
        },
    )?;
    assert!(chat.applying());
    assert!(chat.worker_event(
        &json!({"id":13,"data":{"status":"applied","message":"Complete",
        "outcomes":{"dev/app.ron":{"state":"applied","completed":1}}}})
    ));
    assert!(chat.run.is_none());
    let restored = History::load(&chat.file)?;
    let saved = serde_json::to_value(restored.selected())?;
    assert_eq!(
        saved["entries"][0]["review"]["rows"][0]["outcome"]["completed"],
        1
    );
    assert_eq!(saved["usage"]["steps"], 0);
    assert!(restored.conversations[0].allow_edits);
    Ok(())
}
