//! Known agents and the shortest way to connect each one to the MCP server: terminal command,
//! editor install link, block to paste into a configuration file, or address and header for another
//! client.

use base64::Engine;
use std::path::PathBuf;

/// Name of the server in the agents' configuration.
const NAME: &str = "gedroots";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Client {
    ClaudeCode,
    Codex,
    Gemini,
    ClaudeDesktop,
    Cursor,
    VsCode,
    Other,
}

/// Family of agents, to group the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Terminal,
    App,
    Editor,
    Other,
}

/// Comment brancher l'agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Setup {
    /// Command to run in a terminal.
    Command(String),
    /// Block that GEDRoots adds to the `file` configuration file, with the block as a fallback.
    Write { file: String, text: String },
    /// Link that opens the editor on its install, with the configuration as a fallback.
    Link { url: String, file: String, text: String },
    /// Extension file (`.mcpb`) opened with the app, with the configuration as a fallback.
    Bundle { file: String, text: String },
    /// Address and header to enter in the client.
    Generic,
}

impl Client {
    pub const ALL: [Client; 7] = [
        Client::ClaudeCode,
        Client::Codex,
        Client::Gemini,
        Client::ClaudeDesktop,
        Client::Cursor,
        Client::VsCode,
        Client::Other,
    ];

    /// Identifier saved in the machine's setting.
    pub fn id(self) -> &'static str {
        match self {
            Client::ClaudeCode => "claude-code",
            Client::Codex => "codex",
            Client::Gemini => "gemini",
            Client::ClaudeDesktop => "claude-desktop",
            Client::Cursor => "cursor",
            Client::VsCode => "vscode",
            Client::Other => "other",
        }
    }

    pub fn from_id(id: &str) -> Option<Client> {
        Client::ALL.into_iter().find(|c| c.id() == id)
    }

    /// Product name (not translated), except “Other MCP Client”, translated by the caller.
    pub fn product(self) -> Option<&'static str> {
        Some(match self {
            Client::ClaudeCode => "Claude Code",
            Client::Codex => "Codex",
            Client::Gemini => "Gemini CLI",
            Client::ClaudeDesktop => "Claude Desktop",
            Client::Cursor => "Cursor",
            Client::VsCode => "VS Code",
            Client::Other => return None,
        })
    }

    pub fn kind(self) -> Kind {
        match self {
            Client::ClaudeCode | Client::Codex | Client::Gemini => Kind::Terminal,
            Client::ClaudeDesktop => Kind::App,
            Client::Cursor | Client::VsCode => Kind::Editor,
            Client::Other => Kind::Other,
        }
    }

    /// Does the agent show MCP prompts as `/mcp__gedroots__…` commands?
    pub fn shows_prompts(self) -> bool {
        self == Client::ClaudeCode
    }

    /// Link that opens the agent on a new conversation with `prompt` typed in, never sent: the user
    /// reads it and presses Enter. `None` for agents with no such link (the request is copied).
    ///
    /// - Claude Code: `claude-cli://open?q=` opens a terminal (5,000 characters at most);
    /// - Claude Desktop: `claude://claude.ai/new?q=` opens a new chat;
    /// - Codex: `codex://new?prompt=` opens the Codex app;
    /// - Cursor: `cursor://anysphere.cursor-deeplink/prompt?text=` asks before filling the chat.
    pub fn ask_link(self, prompt: &str) -> Option<String> {
        let q = percent(prompt);
        Some(match self {
            Client::ClaudeCode if prompt.chars().count() <= 5_000 => format!("claude-cli://open?q={q}"),
            Client::ClaudeDesktop => format!("claude://claude.ai/new?q={q}"),
            Client::Codex => format!("codex://new?prompt={q}"),
            Client::Cursor => format!("cursor://anysphere.cursor-deeplink/prompt?text={q}"),
            _ => return None,
        })
    }

    /// Agent from the name it gives when opening the MCP session (`clientInfo.name`).
    pub fn from_client_info(name: &str) -> Client {
        let n = name.to_lowercase();
        if n.contains("claude-code") || n.contains("claude code") {
            Client::ClaudeCode
        } else if n.contains("codex") {
            Client::Codex
        } else if n.contains("gemini") {
            Client::Gemini
        } else if n.contains("cursor") {
            Client::Cursor
        } else if n.contains("visual studio code") || n.contains("vscode") || n.contains("vs code") {
            Client::VsCode
        } else if n.contains("claude") || n.contains("mcp-remote") {
            Client::ClaudeDesktop
        } else {
            Client::Other
        }
    }

    /// Steps to follow, with the real token (the display masks it).
    pub fn setup(self, url: &str, token: &str) -> Setup {
        let auth = format!("Bearer {token}");
        let header = format!("Authorization: {auth}");
        match self {
            Client::ClaudeCode => {
                Setup::Command(format!("claude mcp add --transport http {NAME} {url} --header \"{header}\""))
            }
            Client::Gemini => {
                Setup::Command(format!("gemini mcp add --transport http {NAME} {url} --header \"{header}\""))
            }
            Client::Codex => Setup::Write {
                file: "~/.codex/config.toml".into(),
                text: format!(
                    "[mcp_servers.{NAME}]\nurl = \"{url}\"\nhttp_headers = {{ \"Authorization\" = \"{auth}\" }}"
                ),
            },
            Client::ClaudeDesktop => {
                let cfg = serde_json::json!({ "mcpServers": { NAME: {
                    "command": "npx",
                    "args": ["-y", "mcp-remote", url, "--header", header],
                }}});
                Setup::Bundle { file: "claude_desktop_config.json".into(), text: pretty(&cfg) }
            }
            Client::Cursor => {
                let server = serde_json::json!({ "url": url, "headers": { "Authorization": auth } });
                let config = base64::engine::general_purpose::STANDARD.encode(server.to_string());
                Setup::Link {
                    url: format!(
                        "cursor://anysphere.cursor-deeplink/mcp/install?name={NAME}&config={}",
                        percent(&config)
                    ),
                    file: "~/.cursor/mcp.json".into(),
                    text: pretty(&serde_json::json!({ "mcpServers": { NAME: server } })),
                }
            }
            Client::VsCode => {
                let server = serde_json::json!({ "type": "http", "url": url, "headers": { "Authorization": auth } });
                let mut named = server.clone();
                named["name"] = NAME.into();
                Setup::Link {
                    url: format!("vscode:mcp/install?{}", percent(&named.to_string())),
                    file: "mcp.json".into(),
                    text: pretty(&serde_json::json!({ "servers": { NAME: server } })),
                }
            }
            Client::Other => Setup::Generic,
        }
    }

    /// Configuration file to show in the file manager, if it exists (Claude Desktop: macOS and
    /// Windows).
    pub fn config_file(self) -> Option<PathBuf> {
        match self {
            Client::ClaudeDesktop => {
                let dir = dirs::config_dir()?.join("Claude");
                dir.is_dir().then(|| dir.join("claude_desktop_config.json"))
            }
            _ => None,
        }
    }
}

/// Codex's configuration file, shared by the Codex CLI, its editor extension and app
/// (`$CODEX_HOME/config.toml`, by default `~/.codex/config.toml`).
pub fn codex_config() -> Option<PathBuf> {
    let home = match std::env::var_os("CODEX_HOME") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => dirs::home_dir()?.join(".codex"),
    };
    Some(home.join("config.toml"))
}

/// `text` (a Codex configuration file) with the `gedroots` server set to `url` and `token`; the
/// other servers, settings and comments stay as they are.
pub fn with_codex_server(text: &str, url: &str, token: &str) -> Result<String, String> {
    use toml_edit::{DocumentMut, InlineTable, Item, Table, value};
    let mut doc: DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    let servers = doc.entry("mcp_servers").or_insert_with(|| {
        let mut t = Table::new();
        t.set_implicit(true);
        Item::Table(t)
    });
    let servers = servers.as_table_like_mut().ok_or("mcp_servers is not a table")?;
    let mut headers = InlineTable::new();
    headers.insert("Authorization", format!("Bearer {token}").into());
    let mut server = Table::new();
    server.insert("url", value(url));
    server.insert("http_headers", value(headers));
    servers.insert(NAME, Item::Table(server));
    Ok(doc.to_string())
}

/// Adds the server to Codex's configuration (created if needed), written through a temporary file.
pub fn add_to_codex(url: &str, token: &str) -> Result<PathBuf, String> {
    let path = codex_config().ok_or("no home folder")?;
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.to_string()),
    };
    let new = with_codex_server(&text, url, token)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("toml.gedroots");
    std::fs::write(&tmp, new).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok(path)
}

fn pretty(v: &serde_json::Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default()
}

/// URL encoding (RFC 3986): everything except unreserved characters.
fn percent(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Replaces the token with dots for display.
pub fn mask(text: &str, token: &str) -> String {
    if token.is_empty() { text.to_string() } else { text.replace(token, "••••••••") }
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "http://127.0.0.1:47280/mcp";

    #[test]
    fn every_client_has_a_setup_with_the_token() {
        for c in Client::ALL {
            assert_eq!(Client::from_id(c.id()), Some(c));
            match c.setup(URL, "tok") {
                Setup::Command(s) => assert!(s.contains(URL) && s.contains("Authorization: Bearer tok"), "{s}"),
                Setup::Write { text, .. } | Setup::Link { text, .. } | Setup::Bundle { text, .. } => {
                    assert!(text.contains(URL) && text.contains("Bearer tok"), "{text}")
                }
                Setup::Generic => assert_eq!(c, Client::Other),
            }
        }
    }

    #[test]
    fn editor_links_carry_the_server() {
        let Setup::Link { url, .. } = Client::Cursor.setup(URL, "tok") else { panic!() };
        let config = url.split("config=").nth(1).unwrap().replace("%3D", "=").replace("%2B", "+").replace("%2F", "/");
        let json = String::from_utf8(base64::engine::general_purpose::STANDARD.decode(config).unwrap()).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["url"], URL);
        assert_eq!(v["headers"]["Authorization"], "Bearer tok");
        let Setup::Link { url, .. } = Client::VsCode.setup(URL, "tok") else { panic!() };
        assert!(url.starts_with("vscode:mcp/install?%7B"), "{url}");
        assert!(!url.contains(' ') && !url.contains('"'));
    }

    #[test]
    fn ask_links_carry_the_prompt_unsent() {
        let link = Client::ClaudeCode.ask_link("Find the birth of Jean & Marie?").unwrap();
        assert_eq!(link, "claude-cli://open?q=Find%20the%20birth%20of%20Jean%20%26%20Marie%3F");
        assert!(Client::ClaudeDesktop.ask_link("x").unwrap().starts_with("claude://claude.ai/new?q="));
        assert!(Client::ClaudeCode.ask_link(&"a".repeat(5_001)).is_none());
        for c in [Client::Gemini, Client::VsCode, Client::Other] {
            assert!(c.ask_link("x").is_none(), "{c:?}");
        }
    }

    #[test]
    fn codex_server_is_added_or_replaced_keeping_the_rest() {
        let before = "# my settings\nmodel = \"gpt-5\"\n\n[mcp_servers.other]\ncommand = \"x\"\n";
        let after = with_codex_server(before, URL, "tok").unwrap();
        assert!(after.starts_with("# my settings\nmodel = \"gpt-5\""), "{after}");
        assert!(after.contains("[mcp_servers.other]\ncommand = \"x\""), "{after}");
        assert!(after.contains("[mcp_servers.gedroots]"), "{after}");
        let again = with_codex_server(&after, URL, "new").unwrap();
        let v: toml_edit::DocumentMut = again.parse().unwrap();
        assert_eq!(v["mcp_servers"]["gedroots"]["http_headers"]["Authorization"].as_str(), Some("Bearer new"));
        assert_eq!(again.matches("[mcp_servers.gedroots]").count(), 1);
        let empty = with_codex_server("", URL, "tok").unwrap();
        assert!(!empty.contains("[mcp_servers]\n"), "{empty}");
        assert!(with_codex_server("not = = toml", URL, "tok").is_err());
    }

    #[test]
    fn recognizes_clients_and_masks_token() {
        assert_eq!(Client::from_client_info("claude-code"), Client::ClaudeCode);
        assert_eq!(Client::from_client_info("codex-mcp-client"), Client::Codex);
        assert_eq!(Client::from_client_info("Visual Studio Code"), Client::VsCode);
        assert_eq!(Client::from_client_info("mcp-remote"), Client::ClaudeDesktop);
        assert_eq!(Client::from_client_info("my-agent"), Client::Other);
        assert_eq!(mask("Bearer abc", "abc"), "Bearer ••••••••");
    }
}
