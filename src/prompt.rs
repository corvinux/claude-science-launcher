//! Questions the SSH layer has to ask the user while connecting: the passphrase of an encrypted
//! key, and whether to trust a server whose host key is not yet in `known_hosts`.
//!
//! In a terminal they are asked on the TTY. In the GUI worker they travel as one JSON line each
//! way: the worker prints `CSL-PROMPT {question}` on stdout and the GUI answers with
//! `CSL-ANSWER {answer}` on the worker's stdin. Without a terminal or the GUI, every question
//! is refused.

use serde::{Deserialize, Serialize};
use std::io::{IsTerminal, Write};
use std::path::Path;
use std::sync::Arc;
use tokio::sync::{Mutex, mpsc};
use zeroize::Zeroizing;

/// Prefix of a question line the worker prints on stdout.
pub const QUESTION_PREFIX: &str = "CSL-PROMPT ";
/// Prefix of an answer line the GUI writes to the worker's stdin.
pub const ANSWER_PREFIX: &str = "CSL-ANSWER ";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Question {
    /// The SSH key at `key` is encrypted.
    Passphrase { key: String },
    /// `host` (a display label: "the jump server" for the jump hop) presented an unknown key.
    TrustHost {
        host: String,
        key_type: String,
        fingerprint: String,
    },
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Answer {
    /// `None` means the user cancelled.
    Passphrase {
        passphrase: Option<String>,
    },
    TrustHost {
        trust: bool,
    },
}

impl std::fmt::Debug for Answer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Passphrase { passphrase } => f
                .debug_struct("Passphrase")
                .field("given", &passphrase.is_some())
                .finish(),
            Self::TrustHost { trust } => f.debug_struct("TrustHost").field("trust", trust).finish(),
        }
    }
}

/// How questions reach the user.
#[derive(Debug, Clone)]
pub enum Prompter {
    /// Ask on the controlling terminal (CLI use); refuses when there is none.
    Terminal,
    /// Ask the GUI over the worker's stdout/stdin; answers arrive on this channel.
    Worker(Arc<Mutex<mpsc::UnboundedReceiver<Answer>>>),
}

impl Prompter {
    /// Asks for the passphrase of `key`; `None` if the user cancelled or cannot be asked.
    pub async fn passphrase(&self, key: &Path) -> Option<Zeroizing<String>> {
        let question = Question::Passphrase {
            key: key.display().to_string(),
        };
        match self {
            Self::Terminal => {
                let prompt = format!("SSH key passphrase for {}: ", key.display());
                tokio::task::spawn_blocking(move || rpassword::prompt_password(prompt).ok())
                    .await
                    .ok()
                    .flatten()
                    .map(Zeroizing::new)
            }
            Self::Worker(answers) => match ask_gui(answers, &question).await? {
                Answer::Passphrase { passphrase } => passphrase.map(Zeroizing::new),
                Answer::TrustHost { .. } => None,
            },
        }
    }

    /// Asks whether to trust `host`'s unknown key; `false` unless the user explicitly agrees.
    pub async fn trust_host(&self, host: &str, key_type: &str, fingerprint: &str) -> bool {
        match self {
            Self::Terminal => {
                if !std::io::stdin().is_terminal() {
                    return false;
                }
                let question = format!(
                    "The authenticity of {host} can't be established.\n\
                     {key_type} key fingerprint is {fingerprint}.\n\
                     Trust this host and add it to known_hosts? [y/N] "
                );
                tokio::task::spawn_blocking(move || {
                    eprint!("{question}");
                    let _ = std::io::stderr().flush();
                    let mut line = String::new();
                    std::io::stdin().read_line(&mut line).is_ok()
                        && matches!(line.trim(), "y" | "Y" | "yes" | "Yes")
                })
                .await
                .unwrap_or(false)
            }
            Self::Worker(answers) => {
                let question = Question::TrustHost {
                    host: host.to_owned(),
                    key_type: key_type.to_owned(),
                    fingerprint: fingerprint.to_owned(),
                };
                matches!(
                    ask_gui(answers, &question).await,
                    Some(Answer::TrustHost { trust: true })
                )
            }
        }
    }
}

/// Prints `question` for the GUI and waits for its answer; `None` if the GUI went away.
async fn ask_gui(
    answers: &Mutex<mpsc::UnboundedReceiver<Answer>>,
    question: &Question,
) -> Option<Answer> {
    let line = serde_json::to_string(question).ok()?;
    let mut answers = answers.lock().await;
    // Drop answers to questions that are no longer pending.
    while answers.try_recv().is_ok() {}
    println!("{QUESTION_PREFIX}{line}");
    let _ = std::io::stdout().flush();
    answers.recv().await
}

/// Parses an answer line from the GUI (`CSL-ANSWER {…}`); `None` for any other line.
pub fn parse_answer(line: &str) -> Option<Answer> {
    serde_json::from_str(line.strip_prefix(ANSWER_PREFIX)?).ok()
}

/// Formats an answer as the line the GUI writes to the worker.
pub fn answer_line(answer: &Answer) -> serde_json::Result<Zeroizing<String>> {
    Ok(Zeroizing::new(format!(
        "{ANSWER_PREFIX}{}",
        serde_json::to_string(answer)?
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn questions_and_answers_round_trip() {
        let question = Question::TrustHost {
            host: "the jump server".to_owned(),
            key_type: "ssh-ed25519".to_owned(),
            fingerprint: "SHA256:abc".to_owned(),
        };
        let json = serde_json::to_string(&question).unwrap();
        assert_eq!(serde_json::from_str::<Question>(&json).unwrap(), question);

        let answer = Answer::Passphrase {
            passphrase: Some("se cret".to_owned()),
        };
        let line = answer_line(&answer).unwrap();
        assert!(line.starts_with(ANSWER_PREFIX));
        assert_eq!(parse_answer(&line), Some(answer));
        assert_eq!(parse_answer("refresh"), None);
    }

    #[test]
    fn debug_never_shows_the_passphrase() {
        let answer = Answer::Passphrase {
            passphrase: Some("hunter2".to_owned()),
        };
        assert!(!format!("{answer:?}").contains("hunter2"));
    }

    #[tokio::test]
    async fn worker_receives_the_gui_answer() {
        let (tx, rx) = mpsc::unbounded_channel();
        let prompter = Prompter::Worker(Arc::new(Mutex::new(rx)));
        tx.send(Answer::TrustHost { trust: true }).unwrap();
        // A stale answer sent before the question is discarded.
        let pending = tokio::spawn({
            let prompter = prompter.clone();
            async move { prompter.trust_host("h", "t", "f").await }
        });
        tokio::task::yield_now().await;
        tx.send(Answer::TrustHost { trust: false }).unwrap();
        assert!(!pending.await.unwrap());
    }
}
