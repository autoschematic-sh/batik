use std::{
    fs::{self, File},
    io::{BufReader, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use git2::{ObjectType, Oid};
use serde::{Deserialize, Serialize};

use super::{
    plan::{Review, Status},
    provider::Provider,
};

#[derive(Default, Deserialize, Serialize)]
pub struct History {
    pub next: u64,
    pub selected: u64,
    pub conversations: Vec<Conversation>,
}

#[derive(Deserialize, Serialize)]
pub struct Conversation {
    pub id: u64,
    pub title: String,
    pub provider: Provider,
    pub model: String,
    pub entries: Vec<Entry>,
    #[serde(default)]
    pub allow_edits: bool,
    #[serde(default)]
    pub usage: Usage,
    #[serde(default)]
    pub spending: super::spending::Spending,
    #[serde(default)]
    pub focus: Option<Focus>,
}

#[derive(Deserialize, Serialize)]
pub struct Focus {
    pub start: usize,
    pub summary: String,
}

#[derive(Default, Deserialize, Serialize)]
pub struct Usage {
    pub steps: usize,
    pub input: u64,
    pub output: u64,
    pub elapsed: u64,
    #[serde(default)]
    pub context: u64,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Entry {
    User {
        text: String,
    },
    Assistant {
        text: String,
    },
    Tool {
        label: String,
        status: ToolStatus,
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        arguments: Option<serde_json::Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        result: Option<serde_json::Value>,
    },
    Plan {
        review: Review,
    },
    Notice {
        text: String,
    },
}

#[derive(Clone, Copy, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolStatus {
    Running,
    Done,
    Failed,
    Interrupted,
}

impl History {
    pub fn search(&self, query: &str) -> Vec<serde_json::Value> {
        let needle = query.trim().to_lowercase();
        let mut hits = Vec::new();
        if needle.is_empty() {
            return hits;
        }
        for chat in self.conversations.iter().rev() {
            if chat.title.to_lowercase().contains(&needle) {
                hits.push(serde_json::json!({"id":chat.id,"title":chat.title,"index":null,"snippet":chat.title}));
            }
            if hits.len() >= 100 {
                return hits;
            }
            for (index, entry) in chat.entries.iter().enumerate() {
                let body = match entry {
                    Entry::User { text } | Entry::Assistant { text } | Entry::Notice { text } => {
                        std::borrow::Cow::Borrowed(text.as_str())
                    }
                    Entry::Tool { .. } => serde_json::to_string_pretty(entry)
                        .unwrap_or_default()
                        .into(),
                    Entry::Plan { review } => serde_json::to_string_pretty(review)
                        .unwrap_or_default()
                        .into(),
                };
                if let Some(line) = body
                    .lines()
                    .find(|line| line.to_lowercase().contains(&needle))
                {
                    // Use character offsets for snippets, including case mappings which change UTF-8 length.
                    let start = line
                        .to_lowercase()
                        .find(&needle)
                        .map(|i| line.to_lowercase()[..i].chars().count().saturating_sub(35))
                        .unwrap_or(0);
                    let snippet: String = line.chars().skip(start).take(148).collect();
                    hits.push(serde_json::json!({"id":chat.id,"title":chat.title,"index":index,"snippet":snippet}));
                }
                if hits.len() >= 100 {
                    return hits;
                }
            }
        }
        hits
    }

    pub fn file(directory: &Path, root: &Path) -> Result<PathBuf> {
        let id = Oid::hash_object(ObjectType::Blob, root.as_os_str().as_encoded_bytes())?;
        Ok(directory.join("agent").join(format!("{id}.json")))
    }

    pub fn load(path: &Path) -> Result<Self> {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => return Err(error.into()),
        };
        let mut book: Self = serde_json::from_reader(BufReader::new(file))
            .context("Reading agent conversation history")?;
        for conversation in &mut book.conversations {
            for entry in &mut conversation.entries {
                match entry {
                    Entry::Tool {
                        status, message, ..
                    } if *status == ToolStatus::Running => {
                        *status = ToolStatus::Interrupted;
                        *message =
                            "This action was interrupted. Check the working tree before retrying."
                                .into();
                    }
                    Entry::Plan { review } if review.status == Status::Applying => {
                        review.status = Status::Expired;
                        review.message = "Apply was interrupted. Check live state before generating another plan.".into();
                    }
                    Entry::Plan { review } if review.status == Status::Pending => {
                        review.status = Status::Expired;
                        review.message = "Generate a fresh plan to apply changes.".into();
                    }
                    _ => {}
                }
            }
        }
        Ok(book)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let directory = path
            .parent()
            .context("Missing conversation history folder")?;
        fs::create_dir_all(directory)?;
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer(file.as_file_mut(), self)?;
        file.flush()?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }

    pub fn add(&mut self, provider: Provider) {
        self.next += 1;
        self.selected = self.next;
        self.conversations.push(Conversation {
            id: self.next,
            title: "New conversation".into(),
            provider,
            model: provider.default_model().into(),
            entries: Vec::new(),
            allow_edits: false,
            usage: Usage::default(),
            spending: Default::default(),
            focus: None,
        });
    }

    pub fn get(&self, id: u64) -> Option<&Conversation> {
        self.conversations.iter().find(|chat| chat.id == id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Conversation> {
        self.conversations.iter_mut().find(|chat| chat.id == id)
    }

    pub fn selected(&self) -> &Conversation {
        self.get(self.selected).expect("selected conversation")
    }

    pub fn selected_mut(&mut self) -> &mut Conversation {
        self.get_mut(self.selected).expect("selected conversation")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_reopens_per_worktree_without_reviving_approval() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let file = History::file(temp.path(), &temp.path().join("project"))?;
        let other = History::file(temp.path(), &temp.path().join("worktree"))?;
        let mut history = History::default();
        history.add(Provider::Anthropic);
        let entries = &mut history.selected_mut().entries;
        entries.push(Entry::User {
            text: "Review my changes".into(),
        });
        for (id, status) in [
            (1, Status::Applied),
            (2, Status::Pending),
            (3, Status::Applying),
        ] {
            entries.push(Entry::Plan {
                review: Review {
                    id,
                    status,
                    rows: vec![],
                    message: String::new(),
                },
            });
        }
        history.save(&file)?;

        assert!(History::load(&other)?.conversations.is_empty());
        let restored = History::load(&file)?;
        assert_eq!(restored.selected().provider, Provider::Anthropic);
        assert!(
            matches!(&restored.selected().entries[0], Entry::User { text } if text == "Review my changes")
        );
        let states = restored
            .selected()
            .entries
            .iter()
            .filter_map(|entry| match entry {
                Entry::Plan { review } => Some(review.status),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(states, [Status::Applied, Status::Expired, Status::Expired]);
        Ok(())
    }
}
