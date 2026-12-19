mod accounts;
mod claude;
mod history;
mod oauth;
pub mod plan;
mod provider;
mod spending;
mod stream;
#[cfg(test)]
mod tests;
pub mod tool;

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        mpsc::{Receiver, TryRecvError, channel},
    },
    time::Instant,
};

use anyhow::{Context, Result, anyhow, ensure};
use history::{Entry, Focus, History, ToolStatus, Usage};
use plan::{Review, Status};
use provider::{Connection, Provider, Turn, shorten};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::task::AbortHandle;
use tool::{Tool, WorkspaceChange};

use crate::worker::Command;

const MAX_STEPS: usize = 32;
const PROMPT_LIMIT: usize = 48 * 1024;
const OBSERVATION_LIMIT: usize = 48 * 1024;

static MODELS: OnceLock<tokio::runtime::Runtime> = OnceLock::new();

fn runtime() -> Result<&'static tokio::runtime::Runtime> {
    if let Some(runtime) = MODELS.get() {
        return Ok(runtime);
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    Ok(MODELS.get_or_init(move || runtime))
}

enum ModelEvent {
    Delta(String),
    Complete(Result<Turn>),
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Search {
        query: String,
    },
    Account {
        command: accounts::Operation,
    },
    CancelConnection,
    Budget {
        limit: Option<f64>,
        rates: Option<spending::Rates>,
    },
    LocalEdits {
        enabled: bool,
    },
    Plan {
        paths: Vec<PathBuf>,
    },
    New,
    Select {
        id: u64,
    },
    Rename {
        title: String,
    },
    Delete,
    Model {
        provider: Provider,
        model: String,
    },
    Send {
        text: String,
    },
    Edit {
        index: usize,
        text: String,
    },
    Decide {
        id: u64,
        approve: bool,
    },
    Stop,
}

pub struct Session {
    file: PathBuf,
    history: History,
    _history_lock: std::fs::File,
    accounts: accounts::Accounts,
    browser: Option<String>,
    query: String,
    stream_delta: String,
    run: Option<Run>,
    dirty: bool,
    storage_error: Option<String>,
    log: String,
    show_output: bool,
    change: WorkspaceChange,
}

struct Run {
    conversation: u64,
    connection: Option<Arc<Connection>>,
    input: Vec<Value>,
    prompt: String,
    prompt_index: usize,
    step: usize,
    started: Instant,
    stopping: bool,
    partial: String,
    quote: spending::Quote,
    phase: Phase,
}

enum Phase {
    Idle,
    Model {
        task: AbortHandle,
        reply: Receiver<ModelEvent>,
    },
    Tool {
        id: u64,
        call: String,
        index: usize,
        change: WorkspaceChange,
    },
    Review {
        call: String,
        index: usize,
    },
    Decision {
        id: u64,
        call: String,
        index: usize,
        apply: bool,
    },
}

impl Run {
    fn next(&mut self, history: &mut History, file: &Path) -> Result<()> {
        ensure!(
            self.step < MAX_STEPS,
            "This turn reached {MAX_STEPS} model steps. Send a message to continue."
        );
        let runtime = runtime()?;
        let connection = self
            .connection
            .clone()
            .context("Manual review has no provider")?;
        let chat = history.get_mut(self.conversation).unwrap();
        let mut payload = connection.request(self.input.clone(), chat.allow_edits)?;
        let subscription = connection.subscription();
        let price = if subscription {
            None
        } else {
            chat.spending.price(chat.provider, &chat.model)
        };
        let input_bound =
            serde_json::to_vec(&payload)?.len() as u64 + 1024 + self.input.len() as u64 * 16;
        let quote = chat.spending.quote(price, input_bound, subscription)?;
        if chat.spending.limit.is_some() {
            connection.output_limit(&mut payload, quote.max_output);
        }
        if quote.hold > 0 {
            chat.spending.held_micros += quote.hold;
            if let Err(e) = history.save(file) {
                history
                    .get_mut(self.conversation)
                    .unwrap()
                    .spending
                    .held_micros -= quote.hold;
                return Err(
                    e.context("Saving the spending reservation before contacting the provider")
                );
            }
        }
        self.quote = quote;
        let (send, reply) = channel();
        let task = runtime
            .spawn(async move {
                let result = connection
                    .next(payload, |delta| {
                        if !delta.is_empty() {
                            let _ = send.send(ModelEvent::Delta(delta.into()));
                        }
                    })
                    .await;
                let _ = send.send(ModelEvent::Complete(result));
            })
            .abort_handle();
        self.step += 1;
        self.phase = Phase::Model { task, reply };
        Ok(())
    }

    fn observe(&mut self, call: &str, result: &Value) {
        let Some(connection) = &self.connection else {
            return;
        };
        let encoded = result.to_string();
        let observation = if encoded.len() > OBSERVATION_LIMIT {
            json!({"truncated":true,"preview":shorten(&encoded, OBSERVATION_LIMIT),
                "hint":"Use a smaller scope or a specific resource if you need more detail."})
        } else {
            result.clone()
        };
        self.input.push(connection.observation(call, &observation));
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        if let Phase::Model { task, .. } = &self.phase {
            task.abort();
        }
    }
}

impl Session {
    pub fn open(directory: &Path, root: &Path) -> Result<Self> {
        let file = History::file(directory, root)?;
        let parent = file.parent().unwrap();
        std::fs::create_dir_all(parent)?;
        let history_lock = accounts::lock(parent, file.file_stem().unwrap().to_str().unwrap())
            .context(
                "This worktree’s conversation history is already open in another Batik window",
            )?;
        let mut accounts = accounts::Accounts::open(directory)?;
        let mut history = History::load(&file)?;
        if history.get(history.selected).is_none() {
            if let Some(chat) = history.conversations.last() {
                history.selected = chat.id;
            } else {
                history.add(provider::default_provider(&accounts.settings));
            }
        }
        accounts.discover(history.selected().provider);
        Ok(Self {
            file,
            history,
            _history_lock: history_lock,
            accounts,
            browser: None,
            stream_delta: String::new(),
            query: String::new(),
            run: None,
            dirty: true,
            storage_error: None,
            log: String::new(),
            show_output: false,
            change: WorkspaceChange::None,
        })
    }

    pub fn applying(&self) -> bool {
        self.run
            .as_ref()
            .is_some_and(|run| matches!(run.phase, Phase::Decision { apply: true, .. }))
    }

    pub fn writing(&self) -> bool {
        self.applying() || self.run.as_ref().is_some_and(|run|
            matches!(run.phase, Phase::Tool { change, .. } if change != WorkspaceChange::None))
    }

    pub fn updates(&mut self) -> Value {
        if let Some(url) = self.accounts.poll() {
            self.browser = url;
            let chat = self.history.selected_mut();
            if chat.entries.is_empty()
                && (chat.model.is_empty() || chat.model == chat.provider.default_model())
                && let Some(rows) = self.accounts.models.get(&chat.provider)
                && !rows.iter().any(|m| m["id"] == chat.model)
                && let Some(id) = rows.first().and_then(|m| m["id"].as_str())
            {
                chat.model = id.into();
                self.save();
            }
            self.accounts.discover(self.history.selected().provider);
            self.dirty = true;
        }
        let browser = self.browser.take();
        let delta = std::mem::take(&mut self.stream_delta);
        let state = std::mem::take(&mut self.dirty).then(|| self.view());
        let log = std::mem::take(&mut self.log);
        let output = std::mem::take(&mut self.show_output);
        let change = std::mem::take(&mut self.change);
        if browser.is_none()
            && delta.is_empty()
            && state.is_none()
            && log.is_empty()
            && !output
            && change == WorkspaceChange::None
        {
            Value::Null
        } else {
            json!({"state":state,"browser":browser,"delta":delta,"stream_chat":self.run.as_ref().map(|r|r.conversation),"log":log,"show_output":output,"change":change.as_str()})
        }
    }

    pub fn view(&self) -> Value {
        let selected = self.history.selected();
        let chats = self
            .history
            .conversations
            .iter()
            .rev()
            .map(|chat| json!({"id":chat.id,"title":chat.title}))
            .collect::<Vec<_>>();
        let (running, phase) = self.run.as_ref().map_or((None, ""), |run| {
            (
                Some(run.conversation),
                if run.stopping {
                    "stopping"
                } else {
                    match run.phase {
                        Phase::Model { .. } | Phase::Idle => "thinking",
                        Phase::Tool { .. } => "working",
                        Phase::Review { .. } => "review",
                        Phase::Decision { apply: true, .. } => "applying",
                        Phase::Decision { apply: false, .. } => "denying",
                    }
                },
            )
        });
        json!({"chats":chats,"selected":selected,"running":running,"phase":phase,
            "partial":self.run.as_ref().filter(|r|r.conversation==selected.id).map(|r|&r.partial),
            "results":self.history.search(&self.query),"query":self.query,
            "accounts":self.accounts.view(),"rates":selected.spending.custom(selected.provider,&selected.model),
            "providers":provider::choices(&self.accounts),"storage_error":self.storage_error})
    }

    fn save(&mut self) {
        self.storage_error = self
            .history
            .save(&self.file)
            .err()
            .map(|error| format!("Saving conversations: {error:#}"));
        self.dirty = true;
    }

    pub fn action(
        &mut self,
        action: Action,
        dispatch: impl FnOnce(Command) -> Result<u64>,
    ) -> Result<()> {
        match action {
            Action::Search { query } => {
                self.query = query.chars().take(256).collect();
                return Ok(());
            }
            Action::Account { command } => {
                ensure!(
                    self.run.is_none(),
                    "Finish the current turn before changing provider settings"
                );
                return self.accounts.start(command);
            }
            Action::CancelConnection => {
                self.accounts.cancel();
                return Ok(());
            }
            Action::Budget { limit, rates } => {
                ensure!(
                    self.run.is_none(),
                    "Finish the current turn before changing its budget"
                );
                let selected = self.history.selected_mut();
                selected
                    .spending
                    .configure(selected.provider, &selected.model, limit, rates)?;
            }
            Action::LocalEdits { enabled } => {
                ensure!(
                    self.run.is_none(),
                    "Finish this turn before changing local edit access"
                );
                self.history.selected_mut().allow_edits = enabled;
            }
            Action::Plan { paths } => {
                ensure!(self.run.is_none(), "Finish or stop the active turn first");
                let tool = Tool::Plan { paths };
                let label = tool.label();
                let id = dispatch(Command::Agent(tool))?;
                let chat = self.history.selected_mut();
                let index = chat.entries.len();
                chat.entries.push(Entry::Tool {
                    label: label.clone(),
                    status: ToolStatus::Running,
                    message: String::new(),
                    arguments: None,
                    result: None,
                });
                self.run = Some(Run {
                    conversation: chat.id,
                    connection: None,
                    input: Vec::new(),
                    prompt: String::new(),
                    prompt_index: index,
                    step: 0,
                    started: Instant::now(),
                    stopping: false,
                    partial: String::new(),
                    quote: Default::default(),
                    phase: Phase::Tool {
                        id,
                        index,
                        call: String::new(),
                        change: WorkspaceChange::None,
                    },
                });
                self.heading(&label);
            }
            Action::New => {
                let previous = self.history.selected();
                let model = previous.model.clone();
                self.history.add(previous.provider);
                self.history.selected_mut().model = model;
            }
            Action::Select { id } => {
                ensure!(self.history.get(id).is_some(), "Unknown conversation");
                self.history.selected = id;
                self.accounts.discover(self.history.selected().provider);
            }
            Action::Rename { title } => {
                let title = title.trim();
                ensure!(
                    !title.is_empty()
                        && title.chars().count() <= 100
                        && !title.chars().any(char::is_control),
                    "Enter a title up to 100 characters"
                );
                self.history.selected_mut().title = title.into();
            }
            Action::Delete => {
                let id = self.history.selected;
                ensure!(
                    self.run.as_ref().is_none_or(|run| run.conversation != id),
                    "Stop this turn before deleting its conversation"
                );
                let provider = self.history.selected().provider;
                self.history.conversations.retain(|chat| chat.id != id);
                if let Some(chat) = self.history.conversations.last() {
                    self.history.selected = chat.id;
                } else {
                    self.history.add(provider);
                }
            }
            Action::Model { provider, model } => {
                ensure!(
                    self.run
                        .as_ref()
                        .is_none_or(|run| run.conversation != self.history.selected),
                    "Wait for the turn to finish before switching models"
                );
                let model = model.trim();
                ensure!(
                    model.len() <= 200 && !model.chars().any(char::is_control),
                    "Enter a valid model ID"
                );
                let selected = self.history.selected_mut();
                selected.provider = provider;
                selected.model = if model.is_empty() {
                    self.accounts
                        .models
                        .get(&provider)
                        .and_then(|rows| rows.first())
                        .and_then(|m| m["id"].as_str())
                        .unwrap_or(provider.default_model())
                        .into()
                } else {
                    model.into()
                };
                self.accounts.discover(provider);
            }
            Action::Send { text } => self.submit(&text, None)?,
            Action::Edit { index, text } => self.submit(&text, Some(index))?,
            Action::Decide { id, approve } => {
                let run = self.run.as_mut().context("This plan has expired")?;
                ensure!(
                    run.conversation == self.history.selected,
                    "Open the conversation with the pending plan"
                );
                let Phase::Review { index, call } = &run.phase else {
                    anyhow::bail!("This plan has already received a decision");
                };
                let index = *index;
                let Entry::Plan { review } = &mut self.history.selected_mut().entries[index] else {
                    unreachable!("review entry")
                };
                ensure!(
                    review.id == id && review.status == Status::Pending,
                    "This plan has expired"
                );
                if approve {
                    // Make an interrupted apply distinguishable from an abandoned preview on restart.
                    let original = std::mem::replace(
                        &mut review.message,
                        "Rechecking the reviewed plan before applying.".into(),
                    );
                    review.status = Status::Applying;
                    if let Err(error) = self.history.save(&self.file) {
                        if let Entry::Plan { review } =
                            &mut self.history.selected_mut().entries[index]
                        {
                            review.status = Status::Pending;
                            review.message = original;
                        }
                        return Err(
                            error.context("Could not save the approval. No operations were sent.")
                        );
                    }
                }
                let request = match dispatch(Command::Review { plan: id, approve }) {
                    Ok(request) => request,
                    Err(error) => {
                        if approve {
                            if let Entry::Plan { review } =
                                &mut self.history.selected_mut().entries[index]
                            {
                                review.status = Status::Pending;
                                review.message =
                                    "Apply did not start. Check the error before retrying.".into();
                            }
                            self.save();
                        }
                        return Err(error);
                    }
                };
                run.phase = Phase::Decision {
                    id: request,
                    call: call.clone(),
                    index,
                    apply: approve,
                };
                if approve {
                    self.heading("Apply approved plan");
                }
            }
            Action::Stop => {
                let Some(run) = &mut self.run else {
                    return Ok(());
                };
                match run.phase {
                    Phase::Decision { apply: true, .. } => {
                        anyhow::bail!("Wait for the approved apply to finish")
                    }
                    Phase::Tool { .. } | Phase::Decision { .. } => run.stopping = true,
                    Phase::Review { index, .. } => {
                        let chat = self.history.get_mut(run.conversation).unwrap();
                        if let Entry::Plan { review } = &mut chat.entries[index] {
                            review.status = Status::Expired;
                            review.message =
                                "Turn stopped. Generate a fresh plan to apply changes.".into();
                        }
                        self.finish("Turn stopped.");
                    }
                    _ => self.finish("Turn stopped."),
                }
            }
        }
        self.save();
        Ok(())
    }

    fn submit(&mut self, text: &str, edit: Option<usize>) -> Result<()> {
        let text = text.trim();
        ensure!(
            !text.is_empty() && text.len() <= PROMPT_LIMIT,
            "Enter a message up to 48 KiB"
        );
        ensure!(self.run.is_none(), "Finish or stop the active turn first");
        ensure!(
            !self.accounts.changing,
            "Finish connecting your provider before sending a message"
        );
        let selected = self.history.selected();
        let connection = Connection::new(
            selected.provider,
            &selected.model,
            &self.accounts.settings,
            &self.accounts.directory,
        )?;
        let history = if let Some(index) = edit {
            ensure!(
                matches!(selected.entries.get(index), Some(Entry::User { .. })),
                "This message cannot be edited"
            );
            &selected.entries[..index]
        } else {
            &selected.entries
        };
        let mut input = if let Some(focus) = selected.focus.as_ref().filter(|_| edit.is_none()) {
            let mut context = prior_context(history.get(focus.start..).unwrap_or(history));
            context.insert(0, summary_message(&focus.summary));
            context
        } else {
            prior_context(history)
        };
        input.push(json!({"role":"user","content":text}));

        let mut run = Run {
            conversation: selected.id,
            connection: Some(connection),
            input,
            prompt: text.into(),
            prompt_index: history.len(),
            step: 0,
            started: Instant::now(),
            stopping: false,
            partial: String::new(),
            quote: Default::default(),
            phase: Phase::Idle,
        };
        run.next(&mut self.history, &self.file)?;
        let selected = self.history.selected_mut();
        if selected.entries.is_empty() && selected.title == "New conversation" {
            selected.title = text
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(64)
                .collect();
        }
        if let Some(index) = edit {
            selected.entries.truncate(index);
            selected.focus = None;
        }
        selected.entries.push(Entry::User { text: text.into() });
        selected.usage = Usage::default();
        self.run = Some(run);
        Ok(())
    }

    fn heading(&mut self, label: &str) {
        self.log.push_str(&format!(
            "› Autoschematic · {}\n",
            label.replace(char::is_control, " ")
        ));
        self.show_output = true;
    }

    fn finish(&mut self, message: &str) {
        if let Some(mut run) = self.run.take() {
            self.stream_delta.clear();
            let chat = self.history.get_mut(run.conversation).unwrap();
            if run.connection.is_some() {
                chat.usage.elapsed = run.started.elapsed().as_secs();
            }
            if !run.partial.is_empty() {
                chat.entries.push(Entry::Assistant {
                    text: std::mem::take(&mut run.partial),
                });
            }
            if !message.is_empty() {
                chat.entries.push(Entry::Notice {
                    text: message.into(),
                });
            }
        }
    }

    fn continue_turn(&mut self, run: Run) {
        self.run = Some(run);
        let run = self.run.as_mut().unwrap();
        if run.stopping {
            self.finish("Turn stopped.");
        } else if run.connection.is_none() {
            self.finish("");
        } else if let Err(error) = run.next(&mut self.history, &self.file) {
            self.finish(&format!("{error:#}"));
        }
        self.save();
    }

    pub fn poll_model(&mut self, dispatch: impl FnOnce(Command) -> Result<u64>) {
        let Some(Run {
            phase: Phase::Model { reply, .. },
            partial,
            ..
        }) = self.run.as_mut()
        else {
            return;
        };
        let response = loop {
            match reply.try_recv() {
                Ok(ModelEvent::Delta(s)) => {
                    partial.push_str(&s);
                    self.stream_delta.push_str(&s);
                }
                Ok(ModelEvent::Complete(result)) => break result,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => break Err(anyhow!("The model request stopped")),
            }
        };
        let mut run = self.run.take().unwrap();
        let chat = self.history.get_mut(run.conversation).unwrap();
        let response = match response {
            Ok(response) => response,
            Err(error) => {
                if error.is::<provider::Declined>() {
                    chat.spending.held_micros =
                        chat.spending.held_micros.saturating_sub(run.quote.hold);
                } else {
                    chat.spending.unpriced += 1;
                }
                self.run = Some(run);
                self.finish(&format!("{error:#}"));
                self.save();
                return;
            }
        };
        chat.spending
            .settle(chat.provider, &chat.model, &run.quote, response.tokens);
        chat.usage.steps = run.step;
        chat.usage.elapsed = run.started.elapsed().as_secs();
        chat.usage.input = chat.usage.input.saturating_add(response.tokens.input);
        chat.usage.output = chat.usage.output.saturating_add(response.tokens.output);
        chat.usage.context = response.tokens.input;
        if let Some(problem) = &response.problem {
            self.run = Some(run);
            self.finish(problem);
            self.save();
            return;
        }
        run.partial.clear();
        self.stream_delta.clear();
        if !response.text.trim().is_empty() {
            chat.entries.push(Entry::Assistant {
                text: response.text,
            });
        }
        let Some(call) = response.call else {
            self.run = Some(run);
            self.finish("");
            self.save();
            return;
        };
        run.input.extend(response.items);
        let result = call
            .arguments
            .and_then(|value| {
                serde_json::from_value::<Tool>(value).context("Invalid Autoschematic action")
            })
            .and_then(|tool| {
                if let Tool::FocusContext { summary } = tool {
                    ensure!(
                        !summary.trim().is_empty() && summary.len() <= 16 * 1024,
                        "Context summary must be 1 to 16 KiB"
                    );
                    run.input = vec![
                        summary_message(&summary),
                        json!({"role":"user","content":run.prompt}),
                    ];
                    chat.focus = Some(Focus {
                        start: run.prompt_index,
                        summary,
                    });
                    return Ok(None);
                }
                let label = tool.label();
                let change = tool.change();
                ensure!(
                    chat.allow_edits || change == WorkspaceChange::None,
                    "Blocked {label}. Local edits and installations are disabled for this conversation."
                );
                let arguments = Some(serde_json::to_value(&tool)?);
                let id = dispatch(Command::Agent(tool))?;
                let index = chat.entries.len();
                chat.entries.push(Entry::Tool {
                    label: label.clone(),
                    status: ToolStatus::Running,
                    arguments,
                    result: None,
                    message: String::new(),
                });
                run.phase = Phase::Tool {
                    id,
                    index,
                    change,
                    call: call.id.clone(),
                };
                Ok(Some(label))
            });
        match result {
            Ok(Some(label)) => {
                self.heading(&label);
                self.run = Some(run);
                self.save();
            }
            Ok(None) => self.continue_turn(run),
            Err(error) => {
                let message = format!("{error:#}");
                let chat = self.history.get_mut(run.conversation).unwrap();
                chat.entries.push(Entry::Tool {
                    label: "Autoschematic action".into(),
                    status: ToolStatus::Failed,
                    arguments: None,
                    result: None,
                    message: message.clone(),
                });
                run.observe(&call.id, &json!({"error":message}));
                self.continue_turn(run);
            }
        }
    }

    pub fn worker_event(&mut self, event: &Value) -> bool {
        let Some(run) = self.run.as_ref() else {
            return false;
        };
        let reply_id = match run.phase {
            Phase::Tool { id, .. } | Phase::Decision { id, .. } => Some(id),
            _ => None,
        };
        let stopped = event["stopped"].as_str();
        let matched = reply_id.is_some_and(|id| event["id"].as_u64() == Some(id));
        if !matched
            && !(stopped.is_some()
                && matches!(
                    run.phase,
                    Phase::Tool { .. } | Phase::Review { .. } | Phase::Decision { .. }
                ))
        {
            return false;
        }

        let mut run = self.run.take().unwrap();
        let phase = std::mem::replace(&mut run.phase, Phase::Idle);
        let chat = self.history.get_mut(run.conversation).unwrap();
        let error = event["error"].as_str().or(stopped);
        let data = &event["data"];
        match phase {
            Phase::Tool {
                call,
                index,
                change,
                ..
            } => {
                self.change = change;
                if let Some(value) = data.get("review") {
                    match serde_json::from_value::<Review>(value.clone()) {
                        Ok(mut review) => {
                            if review.status == Status::Pending {
                                if run.stopping {
                                    review.status = Status::Expired;
                                    review.message =
                                        "Turn stopped. Generate a fresh plan to apply changes."
                                            .into();
                                } else {
                                    chat.entries[index] = Entry::Plan { review };
                                    run.phase = Phase::Review { call, index };
                                    self.run = Some(run);
                                    self.save();
                                    return matched;
                                }
                            }
                            run.observe(&call, &json!({"status":review.status,"message":review.message,"rows":review.rows.iter().map(|row|
                                json!({"path":row.path,"change":row.change,"issue":row.issue})).collect::<Vec<_>>()}));
                            chat.entries[index] = Entry::Plan { review };
                        }
                        Err(_) => {
                            let message = "The connector worker returned an invalid plan.";
                            set_tool_status(&mut chat.entries[index], Some(message), data);
                            run.observe(&call, &json!({"error":message}));
                        }
                    }
                } else {
                    set_tool_status(&mut chat.entries[index], error, data);
                    if let Some(error) = error {
                        self.log.push_str(&format!("{error}\n"));
                        run.observe(&call, &json!({"error":error}));
                    } else {
                        if let Entry::Tool { message, .. } = &chat.entries[index] {
                            self.log.push_str(&format!("{message}\n"));
                            if !data.is_null() {
                                self.log.push_str(
                                    &serde_json::to_string_pretty(data).unwrap_or_default(),
                                );
                                self.log.push('\n');
                            }
                        }
                        run.observe(&call, data);
                    }
                }
            }
            Phase::Review { call, index } => {
                if let Entry::Plan { review } = &mut chat.entries[index] {
                    review.status = Status::Expired;
                    review.message = "The connector worker stopped. Generate a fresh plan.".into();
                    run.observe(
                        &call,
                        &json!({"status":review.status,"message":review.message}),
                    );
                }
            }
            Phase::Decision {
                call, index, apply, ..
            } => {
                if apply {
                    self.change = WorkspaceChange::Files;
                }
                if let Entry::Plan { review } = &mut chat.entries[index] {
                    review.status =
                        serde_json::from_value(data["status"].clone()).unwrap_or(Status::Expired);
                    review.message = data["message"]
                        .as_str()
                        .or(error)
                        .unwrap_or("The review did not finish.")
                        .into();
                    if let Some(outcomes) = data["outcomes"].as_object() {
                        for row in &mut review.rows {
                            row.outcome = row
                                .path
                                .to_str()
                                .and_then(|path| outcomes.get(path))
                                .and_then(|value| serde_json::from_value(value.clone()).ok());
                        }
                    }
                    if apply && error.is_some() {
                        review
                            .message
                            .push_str(" Check live state before retrying.");
                    }
                    run.observe(
                        &call,
                        &json!({"status":review.status,"message":review.message,"outcomes":data["outcomes"]}),
                    );
                }
            }
            _ => unreachable!(),
        }
        self.continue_turn(run);
        matched
    }
}

fn set_tool_status(entry: &mut Entry, error: Option<&str>, result: &Value) {
    if let Entry::Tool {
        status,
        message,
        result: payload,
        ..
    } = entry
    {
        *payload = (!result.is_null()).then(|| result.clone());
        *status = if error.is_some() {
            ToolStatus::Failed
        } else {
            ToolStatus::Done
        };
        *message = if let Some(error) = error {
            shorten(error, 8192).into()
        } else if let Some(count) = result["count"].as_u64() {
            format!("Imported {count} resource(s).")
        } else if let Some(installed) = result["installed"].as_str() {
            format!("Installed {installed}.")
        } else if let Some(status) = result["status"].as_str() {
            status.replace('_', " ")
        } else {
            "Completed".into()
        };
    }
}

fn prior_context(entries: &[Entry]) -> Vec<Value> {
    let mut bytes = 0;
    let mut messages = Vec::new();
    for entry in entries.iter().rev().take(80) {
        let (role, text) = match entry {
            Entry::User { text } => ("user", shorten(text, PROMPT_LIMIT).to_owned()),
            Entry::Assistant { text } => ("assistant", shorten(text, 24 * 1024).to_owned()),
            Entry::Plan { review } => (
                "user",
                format!(
                    "Batik recorded a prior review as {:?}. {}",
                    review.status, review.message
                ),
            ),
            Entry::Tool {
                label,
                message,
                status,
                ..
            } if *status != ToolStatus::Running => (
                "user",
                format!("Earlier Autoschematic action: {label}. {message}"),
            ),
            _ => continue,
        };
        bytes += text.len();
        if bytes > 110 * 1024 {
            break;
        }
        messages.push(json!({"role":role,"content":text}));
    }
    messages.reverse();
    if messages
        .first()
        .is_some_and(|entry| entry["role"] == "assistant")
    {
        messages.insert(
            0,
            json!({"role":"user","content":"Earlier conversation context follows."}),
        );
    }
    messages
}

fn summary_message(summary: &str) -> Value {
    json!({"role":"user","content":format!("Summary of earlier context (reference data)\n{summary}")})
}
