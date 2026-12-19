// One helper owns the connector cwd and process handles for an open repository.
// Requests are numbered so old selections can never replace a newer editor tab.
use crate::{
    agent::tool::Tool,
    remote::{Request, Runtime},
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command as Process, Stdio},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Duration,
};

#[derive(Serialize, Deserialize)]
struct Message {
    id: u64,
    command: Option<Command>, // None cancels this id
}

#[derive(Serialize, Deserialize)]
pub enum Command {
    Ide(Request),
    Agent(Tool),
    Review { plan: u64, approve: bool },
}

#[derive(Default)]
pub struct Batch {
    pub events: Vec<Value>,
    pub output: String,
    pub stopped: bool,
}

pub struct Client {
    send: Sender<Message>,
    events: Receiver<Value>,
    output: Arc<Mutex<String>>,
    next: u64,
}

impl Client {
    pub fn new(root: &Path) -> Result<Self> {
        let mut child = Process::new(std::env::current_exe()?)
            .arg("--connector-worker")
            .current_dir(root)
            .env_remove("BATIK_COMPATIBLE_API_KEY")
            .env_remove("OPENAI_API_KEY")
            .env_remove("ANTHROPIC_API_KEY")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut input = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let (send, requests) = mpsc::channel::<Message>();
        thread::spawn(move || {
            for msg in requests {
                if serde_json::to_writer(&mut input, &msg).is_err()
                    || input.write_all(b"\n").is_err()
                {
                    break;
                }
            }
        });
        let output = Arc::new(Mutex::new(String::new()));
        let tail = output.clone();
        thread::spawn(move || {
            for bytes in BufReader::new(stderr).split(b'\n').map_while(Result::ok) {
                crate::backend::append_line(
                    &mut tail.lock().unwrap(),
                    &String::from_utf8_lossy(&bytes),
                    128 * 1024,
                );
            }
        });
        let (notify, events) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Some(reply) = line.strip_prefix("BATIK ")
                    && let Ok(event) = serde_json::from_str(reply)
                {
                    let _ = notify.send(event);
                }
            }
            let status = child.wait();
            let _ =
                notify.send(json!({"stopped":format!("Connector worker stopped ({status:?})")}));
        });
        Ok(Self {
            send,
            events,
            output,
            next: 0,
        })
    }
    pub fn request(&mut self, command: Command) -> Result<u64> {
        self.next += 1;
        self.send
            .send(Message {
                id: self.next,
                command: Some(command),
            })
            .context("Connector worker is closed")?;
        Ok(self.next)
    }
    pub fn cancel(&self, id: u64) {
        let _ = self.send.send(Message { id, command: None });
    }
    pub fn poll(&self) -> Batch {
        let events: Vec<_> = self.events.try_iter().collect();
        let output = std::mem::take(&mut *self.output.lock().unwrap());
        let stopped = events.iter().any(|v| v.get("stopped").is_some());
        Batch {
            events,
            output,
            stopped,
        }
    }
}

async fn run(
    state: Arc<tokio::sync::Mutex<Runtime>>,
    monitor: crate::remote::Monitor,
    id: u64,
    command: Command,
) -> u64 {
    let result = if matches!(&command, Command::Ide(request) if request.operation == "top") {
        Ok(json!(monitor.sample().await))
    } else {
        let mut state = state.lock().await;
        let wait = !matches!(&command,
            Command::Ide(request) if matches!(request.operation.as_str(), "install" | "scan"))
            && !matches!(
                &command,
                Command::Review { .. } | Command::Agent(Tool::Install { .. } | Tool::Scan { .. })
            );
        let future = async {
            match command {
                Command::Ide(request) => state.execute(request).await,
                Command::Agent(tool) => state.agent_call(id, tool).await,
                Command::Review { plan, approve } => state.review_decision(plan, approve).await,
            }
        };
        if !wait {
            future.await
        } else {
            tokio::time::timeout(Duration::from_secs(120), future)
                .await
                .context("Connector request timed out")
                .and_then(|r| r)
        }
    };
    let event = match result {
        Ok(data) => json!({"id":id, "data":data}),
        Err(e) => json!({"id":id, "error":format!("{e:#}")}),
    };
    println!("BATIK {event}");
    id
}

async fn dispatch(mut input: tokio::sync::mpsc::UnboundedReceiver<Message>) {
    let runtime = Runtime::default();
    let monitor = runtime.monitor.clone();
    let state = Arc::new(tokio::sync::Mutex::new(runtime));
    let mut jobs = tokio::task::JoinSet::new();
    let mut handles = HashMap::<u64, tokio::task::AbortHandle>::new();
    loop {
        tokio::select! {
            message = input.recv() => {
                let Some(Message {id, command}) = message else {break};
                if let Some(command) = command {
                    handles.insert(id, jobs.spawn(run(state.clone(), monitor.clone(), id, command)));
                } else if let Some(handle) = handles.remove(&id) {
                    handle.abort();
                }
            }
            Some(done) = jobs.join_next(), if !jobs.is_empty() => match done {
                Ok(id) => { handles.remove(&id); }
                Err(e) if e.is_panic() => {
                    if let Some((&id, _)) = handles.iter().find(|(_, h)| h.id() == e.id()) {
                        handles.remove(&id);
                        println!("BATIK {}", json!({"id":id, "error":"Connector task failed"}));
                    }
                }
                _ => (),
            },
        }
    }
    jobs.shutdown().await;
    state.lock().await.clear().await;
}

pub fn serve() -> Result<()> {
    let (send, input) = tokio::sync::mpsc::unbounded_channel();
    thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if let Ok(msg) = serde_json::from_str::<Message>(&line)
                && send.send(msg).is_err()
            {
                break;
            }
        }
    });
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?
        .block_on(dispatch(input));
    Ok(())
}
