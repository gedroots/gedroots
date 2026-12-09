//! Journal of the MCP tool calls: one JSON line per call, on this computer only, to see where
//! agents stumble (errors, slow tools, oversized answers) without reading their transcripts.
//!
//! By default a line holds nothing about the tree: the tool, the client, the duration, the size of
//! the answer, the names of the arguments given (not their values), and for an error its message
//! with names, quotes, addresses and numbers masked. `GEDROOTS_AGENT_LOG_DETAIL=1` adds the
//! arguments and the start of the answer, to debug one session. `GEDROOTS_AGENT_LOG` writes it
//! elsewhere (the bench does). The file is renamed `.1` past [`MAX_BYTES`], so at most two are kept.

use serde::Serialize;
use std::io::Write;
use std::path::PathBuf;

const FILE: &str = "agent-calls.jsonl";
/// Size past which the file is replaced by a new one (the old one is kept as `.1`).
const MAX_BYTES: u64 = 5 * 1024 * 1024;
/// Longest error message kept, and start of the answer kept in detail mode.
const ERROR_CHARS: usize = 200;
const DETAIL_CHARS: usize = 2000;

/// One tool call, as the journal keeps it.
#[derive(Debug, Serialize)]
pub struct Entry {
    /// When the call ended, UTC, RFC 3339.
    pub time: String,
    pub tool: String,
    /// The client, as it names itself (`claude-code`), and its version.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub client: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub client_version: String,
    /// MCP protocol version of the request.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub protocol: String,
    pub ms: u64,
    pub ok: bool,
    /// The error, masked (see [`mask`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Names of the arguments given.
    pub args: Vec<String>,
    /// Characters of text in the answer, and images.
    pub chars: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub images: usize,
    /// Proposal the call created (`P12`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proposal: Option<String>,
    /// Detail mode only: the arguments and the start of the answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// Where the journal is written: `GEDROOTS_AGENT_LOG`, else the system's folder for app logs.
pub fn path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("GEDROOTS_AGENT_LOG").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    let dir = if cfg!(target_os = "macos") {
        dirs::home_dir()?.join("Library").join("Logs").join("GEDRoots")
    } else if cfg!(windows) {
        dirs::data_local_dir()?.join("GEDRoots").join("Logs")
    } else {
        dirs::state_dir().or_else(dirs::data_local_dir)?.join("gedroots").join("logs")
    };
    Some(dir.join(FILE))
}

/// Detail mode: arguments and answers are kept too.
pub fn detailed() -> bool {
    std::env::var("GEDROOTS_AGENT_LOG_DETAIL").is_ok_and(|v| v == "1")
}

/// Appends `entry`; a journal that cannot be written is skipped silently.
pub fn write(entry: &Entry) {
    let Some(path) = path() else { return };
    let Ok(line) = serde_json::to_string(entry) else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let mut old = path.clone().into_os_string();
        old.push(".1");
        let _ = std::fs::rename(&path, old);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{line}");
    }
}

/// An error message without what could tell about the tree: quoted text, web addresses, record
/// ids, numbers and words with a capital or an accent (names, places) become placeholders.
pub fn mask(message: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut quote: Option<char> = None;
    for word in message.split(' ') {
        if let Some(q) = quote {
            if word.ends_with(q) || word.trim_end_matches([',', '.', ':', ';', ')']).ends_with(q) {
                quote = None;
            }
            continue;
        }
        let first = word.chars().next().unwrap_or(' ');
        if let Some(close) = match first {
            '`' => Some('`'),
            '"' => Some('"'),
            '\'' => Some('\''),
            '«' => Some('»'),
            '“' => Some('”'),
            _ => None,
        } {
            out.push("<text>".into());
            let rest = &word[first.len_utf8()..];
            if !rest.trim_end_matches([',', '.', ':', ';', ')']).ends_with(close) {
                quote = Some(close);
            }
            continue;
        }
        let bare = word.trim_matches(|c: char| !c.is_alphanumeric());
        let masked = if word.contains("://") {
            Some("<url>")
        } else if bare.is_empty() {
            None
        } else if bare.chars().all(|c| c.is_ascii_digit()) || is_id(bare) {
            Some("<id>")
        } else if (bare.chars().any(char::is_uppercase) && bare != "GEDRoots") || !bare.is_ascii() {
            Some("<name>")
        } else {
            None
        };
        match masked {
            Some(m) => out.push(word.replace(bare, m)),
            None => out.push(word.to_string()),
        }
    }
    out.join(" ").chars().take(ERROR_CHARS).collect()
}

/// A record or proposal id: I12, F3, S00042, P5, new-3, t2…
fn is_id(w: &str) -> bool {
    if let Some(n) = w.strip_prefix("new-") {
        return !n.is_empty() && n.chars().all(|c| c.is_ascii_digit());
    }
    let letters = w.chars().take_while(char::is_ascii_alphabetic).count();
    (1..=3).contains(&letters) && w.len() > letters && w[letters..].chars().all(|c| c.is_ascii_digit())
}

/// The start of an answer, for detail mode.
pub fn clip(text: &str) -> String {
    text.chars().take(DETAIL_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::{is_id, mask};

    #[test]
    fn masks_what_could_tell_about_the_tree() {
        assert_eq!(mask("no person F00197 in the tree"), "no person <id> in the tree");
        assert_eq!(
            mask("`Rahstorf` is a new place but does not follow the tree's place format"),
            "<text> is a new place but does not follow the tree's place format"
        );
        assert_eq!(
            mask("the gazetteer did not answer: https://photon.komoot.io/api/?q=Oberkolbach timed out"),
            "the gazetteer did not answer: <url> timed out"
        );
        assert_eq!(mask("tab t1 is still busy"), "tab <id> is still busy");
        assert_eq!(mask("Jean Marchand has no birth in Rennes"), "<name> <name> has no birth in <name>");
        assert_eq!(mask("« Saint Malo » is unknown"), "<text> is unknown");
        assert_eq!(mask("born in 1850, then Évreux"), "born in <id>, then <name>");
    }

    #[test]
    fn ids() {
        assert!(is_id("I12") && is_id("S00042") && is_id("new-3") && is_id("P5"));
        assert!(!is_id("tree") && !is_id("12") && !is_id("ABCD1"));
    }
}
