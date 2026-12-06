//! Cards shown in the agent's chat (MCP Apps, extension `io.modelcontextprotocol/ui`): hosts that
//! support it (Claude, Cursor, VS Code…) draw a small page of GEDRoots under `propose_record` and
//! `read_visualization`; the others keep the text answer, which stays complete.
//!
//! - **Proposal card**: the record's image, what saving it will write (contradictions first) and
//!   where it stands; it follows the decision taken in GEDRoots (saved, rejected…). Its only
//!   action opens the proposal in To Review: reviewing stays in the app, in one place.
//! - **Visualization card**: the drawing itself, in the host's light or dark theme.
//!
//! The pages read their data through tools only they can call (`visibility: ["app"]`), listed to
//! hosts that declared the extension: the data never goes through the model.

use rmcp::model::{JsonObject, MetaObject};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The extension hosts declare in their capabilities.
pub const EXTENSION: &str = "io.modelcontextprotocol/ui";
pub const MIME: &str = "text/html;profile=mcp-app";
pub const PROPOSAL_URI: &str = "ui://gedroots/proposal.html";
pub const VIZ_URI: &str = "ui://gedroots/visualization.html";

/// Tools only the cards call.
pub const APP_TOOLS: [&str; 3] = ["proposal_card", "visualization_card", "open_in_gedroots"];

const SCRIPT: &str = include_str!("apps/app.js");
const STYLE: &str = include_str!("apps/app.css");
const PROPOSAL: &str = include_str!("apps/proposal.html");
const VIZ: &str = include_str!("apps/visualization.html");

fn object(v: serde_json::Value) -> MetaObject {
    match v {
        serde_json::Value::Object(map) => MetaObject(JsonObject::from_iter(map)),
        _ => MetaObject::default(),
    }
}

/// `_meta` of a tool whose result a card shows (the flat key is still read by some hosts).
pub fn card(uri: &str) -> MetaObject {
    object(serde_json::json!({ "ui": { "resourceUri": uri }, "ui/resourceUri": uri }))
}

/// `_meta` of a tool only the cards call, hidden from the model.
pub fn app_only() -> MetaObject {
    object(serde_json::json!({ "ui": { "visibility": ["app"] } }))
}

/// Whether a client declared the extension when it connected.
pub fn supported(caps: &rmcp::model::ClientCapabilities) -> bool {
    caps.extensions.as_ref().is_some_and(|e| e.contains_key(EXTENSION))
}

/// The cards, as resources.
pub fn resources() -> Vec<rmcp::model::Resource> {
    [(PROPOSAL_URI, "proposal_card", "Proposal"), (VIZ_URI, "visualization_card", "Visualization")]
        .into_iter()
        .map(|(uri, name, title)| rmcp::model::Resource::new(uri, name).with_title(title).with_mime_type(MIME))
        .collect()
}

/// The page of a card, with its script and style inlined (the cards load nothing).
pub fn page(uri: &str) -> Option<rmcp::model::ResourceContents> {
    let html = match uri {
        PROPOSAL_URI => PROPOSAL,
        VIZ_URI => VIZ,
        _ => return None,
    };
    let html = html.replace("/*STYLE*/", STYLE).replace("/*SCRIPT*/", SCRIPT);
    Some(
        rmcp::model::ResourceContents::text(html, uri)
            .with_mime_type(MIME)
            .with_meta(object(serde_json::json!({ "ui": { "prefersBorder": true } }))),
    )
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ProposalCardParams {
    pub tree: Option<String>,
    /// The proposal (`P3`).
    pub id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct VizCardParams {
    #[serde(flatten)]
    pub viz: super::viz::ReadVizParams,
    /// The host's theme is dark.
    #[serde(default)]
    pub dark: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct OpenParams {
    pub tree: Option<String>,
    /// A proposal to show in To Review (`P3`).
    pub proposal: Option<String>,
    /// A visualization to show (`fan`…), for `person` (default: the root person), with its
    /// `line` and `generations`.
    pub visualization: Option<String>,
    pub person: Option<String>,
    pub line: Option<String>,
    pub generations: Option<u32>,
}

/// What a card asks GEDRoots to show.
pub enum Show {
    Proposal(String),
    Visualization { kind: String, person: Option<String>, line: Option<gedroots_viz::Line>, generations: Option<u32> },
}

/// A line of the proposal card.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Row {
    /// “Date”, “Father”, “Occupation”.
    pub label: String,
    /// Whose fact it is, when it is a person's.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub value: String,
    /// What the tree has instead, when it differs.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tree: String,
    /// “+ Add”, “≠ Different”…
    pub tag: String,
    /// `same`, `new`, `refined` or `differs`: its colour.
    pub tone: String,
}

/// The proposal card, in the app's language.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ProposalCard {
    pub id: String,
    /// `waiting`, `saved`, `rejected`, `changes_requested`, `edited`, `withdrawn` or `replaced`.
    pub status: String,
    pub status_label: String,
    pub title: String,
    /// Date and place of the record.
    pub meta: String,
    /// What saving it writes, contradictions first, at most [`ROWS`].
    pub rows: Vec<Row>,
    /// “+ 3 more”, when there are more.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub more: String,
    /// The user's reason, when they rejected it or asked for changes.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// The record's image, small (`data:` URL), while it waits.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    pub image_alt: String,
    /// Label of the button that shows it in GEDRoots, while it waits.
    pub open: String,
    #[serde(skip)]
    pub image_path: Option<std::path::PathBuf>,
}

/// Lines a card shows before “+ n more”.
pub const ROWS: usize = 4;

/// The visualization card.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct VizCard {
    pub title: String,
    /// Whose, how many generations, how many people.
    pub meta: String,
    pub svg: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub caption: String,
    pub legend: Vec<LegendChip>,
    pub open: String,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct LegendChip {
    pub label: String,
    pub color: String,
    pub count: usize,
    pub unknown: bool,
}

/// What `open_in_gedroots` answers.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Opened {
    pub shown: bool,
}

/// The record's image as a small JPEG `data:` URL (the cards load nothing from outside).
pub fn thumbnail(path: &std::path::Path) -> Option<String> {
    use base64::Engine;
    let img = image::open(path).ok()?.thumbnail(320, 480).to_rgb8();
    let mut out = std::io::Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 78).encode_image(&img).ok()?;
    Some(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(out.into_inner())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_are_whole_and_tools_point_to_them() {
        for uri in [PROPOSAL_URI, VIZ_URI] {
            let Some(rmcp::model::ResourceContents::TextResourceContents { text, mime_type, .. }) = page(uri) else {
                panic!()
            };
            assert_eq!(mime_type.as_deref(), Some(MIME));
            assert!(text.starts_with("<!DOCTYPE html>"));
            assert!(!text.contains("/*SCRIPT*/") && !text.contains("/*STYLE*/"));
            assert!(text.contains("ui/initialize"));
        }
        assert_eq!(card(VIZ_URI).0["ui"]["resourceUri"], VIZ_URI);
        assert_eq!(app_only().0["ui"]["visibility"][0], "app");
    }
}
