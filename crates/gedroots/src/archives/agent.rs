//! Agents in the Archives window: the MCP tools `browse`, `record_image` and `hand_over`.
//!
//! An agent works in tabs of its own, marked ✦, that the user sees and can take over; it never
//! records in the user's tabs. Each tab takes one action at a time and answers once the page has
//! settled (two identical reads in a row), so that an agent never reads a page half drawn. What
//! only the user may do (a captcha, a sign-in) is handed over with a reason: the tab comes to the
//! front with the reason above the page, and the app's icon asks for attention.

use super::{Archives, LeadTab, Place, image_of};
use crate::t;
use gpui_kit::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// The script that reads and records on the page for the agent.
const AGENT_JS: &str = include_str!("agent.js");
/// Between two reads of a page that may still change.
const POLL: Duration = Duration::from_millis(700);
/// Reads before answering with the page as it is (about 20 s).
const MAX_POLLS: u32 = 28;
/// How long `record_image` waits for the viewer's image: less than MCP clients wait for an answer
/// (about a minute), so that the agent hears why and its tab is free again.
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(45);
/// How long `hand_over` waits for the user before answering `waiting` (MCP clients give up on
/// calls longer than a few minutes).
const HAND_OVER_WAIT: Duration = Duration::from_secs(90);
/// Tabs an agent may have: past them, a new page replaces the one it left longest ago.
const MAX_TABS: usize = 4;
/// Subagents share their agent's name, so its tabs: a tab is taken again only once left this long,
/// and up to twice `MAX_TABS` open meanwhile.
const REUSE_AFTER: Duration = Duration::from_secs(180);
/// Longest side of the image the agent reads a record in: what vision models take without
/// shrinking it.
pub const MODEL_SIDE: u32 = 1568;
/// Longest side of the image `browse` sends to skim a view (which records, which names in the
/// margin): a quarter of the tokens of a reading.
pub const GLANCE_SIDE: u32 = 768;

/// The image an agent asks for: a part of the record (or all of it), and the longest side it reads
/// it at.
#[derive(Debug, Clone, Copy)]
pub struct Shot {
    /// [x, y, width, height], each from 0 to 1 of the image.
    pub region: Option<[f32; 4]>,
    pub side: u32,
}

impl Shot {
    /// The whole record, at the size the agent reads it.
    pub const READ: Shot = Shot { region: None, side: MODEL_SIDE };
    /// The whole view, small, to skim it.
    pub const GLANCE: Shot = Shot { region: None, side: GLANCE_SIDE };
}

pub type Reply<T> = tokio::sync::oneshot::Sender<Result<T, String>>;

/// `browse`, as the tool received it.
#[derive(Debug, Default)]
pub struct Browse {
    /// The name the agent gave when it connected.
    pub agent: String,
    /// `t3`, as an answer gave it.
    pub tab: Option<String>,
    pub url: Option<String>,
    /// A lead's archive link, opened in the lead's tab.
    pub lead: Option<LeadAsk>,
    pub click: Option<String>,
    pub field: Option<String>,
    pub text: Option<String>,
    pub enter: bool,
    pub back: bool,
    /// JavaScript to run in the page.
    pub script: Option<String>,
    /// Where the page's text starts in the answer.
    pub from: usize,
}

/// A lead to open, as the tool resolved it in the tree.
#[derive(Debug)]
pub struct LeadAsk {
    pub url: String,
    pub key: String,
    pub title: String,
    pub sosa: Option<u64>,
}

/// A page as the agent reads it.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct PageRead {
    /// Your tab: give it as `tab` to act in it, to read it again or to take its image.
    pub tab: String,
    pub url: String,
    pub title: String,
    /// The archive, as the address bar shows it.
    pub archive: String,
    /// The register, from the page's title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub register: Option<String>,
    /// The rest of the title (call number, view…).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// What your action did.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub done: Option<String>,
    /// Why your action could not be done.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
    /// The page's text, from `from`, at most 8000 characters. A run of numbered lines (a viewer's
    /// list of images) is folded into its first and last line.
    pub text: String,
    /// Length of the whole text: give `from` to read further.
    pub length: usize,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub from: usize,
    /// The links, at most 80, runs of numbered links folded like the text.
    pub links: Vec<Link>,
    pub buttons: Vec<String>,
    /// `links` and `buttons` are left out: the same as in your last answer from this tab.
    /// `browse` with `tab` alone sends them again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub same_links: bool,
    /// The fields to type in (`field`), with what they hold now (a viewer's page number), and the
    /// boxes to tick (`click` their label).
    pub fields: Vec<Field>,
    /// The page was still changing when the answer was given: read it again before acting.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub loading: bool,
    /// What your `script` returned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub script_result: Option<serde_json::Value>,
    /// The page's console messages and script errors since your last answer from this tab.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub console: Vec<String>,
    /// The lead of the tab (`owner|GOAL`), for its research log: not sent to the agent.
    #[serde(skip)]
    #[schemars(skip)]
    pub lead: Option<String>,
}

impl PageRead {
    /// The view this page shows, for the research log of the lead it is read for: `None` when it
    /// is not a numbered view of a register (a home page, a search form).
    pub fn viewed(&self) -> Option<crate::agent::Viewed> {
        let view = view_number(&self.fields, &self.url)?;
        let register = self.register.as_deref().unwrap_or("").trim();
        let detail = self.detail.as_deref().map(without_view).unwrap_or_default();
        let parts: Vec<&str> =
            [self.archive.trim(), register, detail.trim()].into_iter().filter(|p| !p.is_empty()).collect();
        if parts.is_empty() {
            return None;
        }
        Some(crate::agent::Viewed {
            lead: self.lead.clone(),
            tab: self.tab.clone(),
            register: parts.join(" · "),
            goal: register_goal(&format!("{register} {}", self.title)),
            view: Some(view),
            url: self.url.clone(),
        })
    }
}

/// Words that name the number of a view in a viewer's field or address.
const VIEW_WORDS: [&str; 9] = ["vue", "view", "page", "image", "img", "bild", "imagen", "folio", "pg"];

/// The number of the view shown: the viewer's page field (“31” in “/ 342”, or labelled as a view),
/// else the address (`?pg=31`, `?vue=31`).
fn view_number(fields: &[Field], url: &str) -> Option<u32> {
    let number = |v: &str| v.trim().parse::<u32>().ok().filter(|n| *n > 0);
    let of = |f: &&Field| {
        let l = f.label.to_lowercase();
        let total = l.split('/').nth(1).is_some_and(|t| t.split_whitespace().next().and_then(number).is_some());
        total || VIEW_WORDS.iter().any(|w| l.split(|c: char| !c.is_alphanumeric()).any(|x| x == *w))
    };
    if let Some(n) = fields.iter().filter(of).find_map(|f| number(&f.value)) {
        return Some(n);
    }
    let query = url.split_once('?')?.1.split('#').next().unwrap_or("");
    query.split('&').filter_map(|pair| pair.split_once('=')).find_map(|(k, v)| {
        let k = k.to_lowercase();
        (VIEW_WORDS.contains(&k.as_str()) || k == "p").then(|| number(v)).flatten()
    })
}

/// A title's detail without its view (“vue 31”, “31/342”), so that every view of a register has
/// the same name.
fn without_view(detail: &str) -> String {
    detail
        .split(" · ")
        .filter(|part| {
            let l = part.to_lowercase();
            let words: Vec<&str> = l.split_whitespace().collect();
            let numbers = |w: &str| w.split('/').all(|n| n.trim().parse::<u32>().is_ok());
            !(words.iter().all(|w| numbers(w))
                || (words.len() == 2 && VIEW_WORDS.contains(&words[0]) && numbers(words[1])))
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// The kind of record a register's title names, when it names one only (not “Births, marriages,
/// deaths”): births and baptisms, marriages, deaths and burials, in the Atlas' main languages.
pub fn register_goal(title: &str) -> Option<gedcom::leads::Goal> {
    use gedcom::leads::Goal;
    let t = gedcom::sort_key(title);
    let has = |words: &[&str]| words.iter().any(|w| t.contains(w));
    let kinds = [
        (
            Goal::Birth,
            has(&[
                "naiss", "birth", "bapt", "tauf", "geburt", "nacim", "bautis", "nasc", "battes", "nati ", "geboort",
                "doop", "fodd", "fodte", "chrzt", "urodz",
            ]),
        ),
        (
            Goal::Marriage,
            has(&[
                "mariag", "marriag", "heirat", "trau", "matrimon", "casament", "huwelijk", "vigde", "gift", "malzen",
                "slub",
            ]),
        ),
        (
            Goal::Death,
            has(&[
                "deces", "death", "burial", "sepult", "inhum", "sterb", "tote", "begrab", "defunc", "entierr", "obit",
                "morti", "overlijd", "begraaf", "doda", "begrav", "zgon", "pochow",
            ]),
        ),
    ];
    let mut found = kinds.iter().filter(|(_, hit)| *hit).map(|(g, _)| *g);
    match (found.next(), found.next()) {
        (Some(g), None) => Some(g),
        _ => None,
    }
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Link {
    pub text: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Field {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
    /// A list's choices: type one of them in the field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    /// A box to tick or a choice among several: `click` its label to change it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<bool>,
}

/// What `agent.js` reads of a page.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct RawRead {
    #[serde(default)]
    ready: bool,
    /// Requests the page is still making, and images still loading.
    #[serde(default)]
    busy: u32,
    /// Milliseconds since the page last changed.
    #[serde(default)]
    quiet: u64,
    #[serde(default)]
    url: String,
    #[serde(default)]
    title: String,
    /// The whole text of the page.
    #[serde(default)]
    text: String,
    #[serde(default)]
    links: Vec<Link>,
    #[serde(default)]
    buttons: Vec<String>,
    #[serde(default)]
    fields: Vec<Field>,
    /// Console messages and errors since the last read.
    #[serde(default)]
    console: Vec<String>,
}

/// How long a page must have stayed the same to be read.
const QUIET_MS: u64 = 600;

impl RawRead {
    fn same(&self, o: &RawRead) -> bool {
        self.url == o.url && self.text == o.text && self.links.len() == o.links.len() && self.fields == o.fields
    }

    /// Loaded, fetching nothing, unchanged for a while and as last read: what the agent reads now
    /// is what the user sees.
    fn settled(&self, last: Option<&RawRead>) -> bool {
        self.ready && self.busy == 0 && self.quiet >= QUIET_MS && last.is_some_and(|l| l.same(self))
    }
}

/// The record's image, as `record_image` gives it.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Captured {
    /// The image at the size the viewer gave it: give it as is to `propose_record`'s `file`.
    pub file: String,
    /// The view captured: give it to `propose_record`'s `url`.
    pub url: String,
    pub title: String,
    pub tab: String,
    /// `iiif` and `file` are the original; `canvas` is the viewer's drawing; `screen` is what the
    /// screen shows (zoom in the viewer for a better one).
    pub source: String,
    pub width: u32,
    pub height: u32,
    /// The part of the image sent with this answer, when you asked for one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<[f32; 4]>,
    /// The image you see in this answer was shrunk to this size.
    pub shown_width: u32,
    pub shown_height: u32,
    /// The JPEG sent with the answer.
    #[serde(skip)]
    pub jpeg: Vec<u8>,
}

/// `hand_over`'s answer.
#[derive(Debug, Serialize, JsonSchema)]
pub struct HandedOver {
    /// `done`: the user finished, browse on. `waiting`: not yet, call `hand_over` again (the user
    /// still sees your reason).
    pub state: String,
    pub tab: String,
    pub url: String,
}

/// A tab an agent works in.
pub(super) struct AgentTab {
    pub name: String,
    /// What it is doing, for the strip above the page.
    pub doing: SharedString,
    /// The user took the tab over: the agent waits.
    pub paused: bool,
    pending: Option<Pending>,
    /// What it asked the user, while the user has not answered.
    pub waiting: Option<Waiting>,
    /// The user answered a hand-over while nobody waited for the answer.
    handed_back: bool,
    /// The links and buttons of the last answer from this tab (a hash; 0: none yet).
    shown: u64,
    /// When the agent last acted or read in it.
    last: std::time::Instant,
    _watch: Option<Task<()>>,
}

impl AgentTab {
    fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            doing: SharedString::default(),
            paused: false,
            pending: None,
            waiting: None,
            handed_back: false,
            shown: 0,
            last: std::time::Instant::now(),
            _watch: None,
        }
    }

    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    /// Leaves out the links and buttons the agent got in its last answer from this tab: a viewer
    /// repeats the same ones on every view.
    fn trim_links(&mut self, page: &mut PageRead) {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for l in &page.links {
            (&l.text, &l.url).hash(&mut h);
        }
        page.buttons.hash(&mut h);
        let hash = h.finish().max(1);
        if hash == self.shown && !(page.links.is_empty() && page.buttons.is_empty()) {
            page.links.clear();
            page.buttons.clear();
            page.same_links = true;
        }
        self.shown = hash;
    }
}

enum Pending {
    Read {
        reply: Reply<PageRead>,
        last: Option<Box<RawRead>>,
        polls: u32,
        from: usize,
        done: Option<String>,
        failed: Option<String>,
        /// The address asked and the one the tab showed before, for a page opened.
        opened: Option<(String, String)>,
        /// A script runs: the answer waits for what it returns.
        script: bool,
        result: Option<String>,
        console: Vec<String>,
    },
    Capture {
        reply: Reply<Captured>,
        shot: Shot,
    },
}

pub(super) struct Waiting {
    pub reason: String,
    reply: Option<Reply<HandedOver>>,
}

/// The Archives window, opened for an agent when it is not; `None` without a web engine.
fn archives(cx: &mut App) -> Option<(AnyWindowHandle, Entity<Archives>)> {
    let open = |cx: &App| {
        let (h, v) = cx.try_global::<super::Open>()?.0.clone()?;
        Some((h, v.upgrade()?))
    };
    if let Some(o) = open(cx) {
        return Some(o);
    }
    if !super::EMBEDDED {
        return None;
    }
    super::open_with(None, None, cx);
    open(cx)
}

const NO_BROWSER: &str = "GEDRoots has no built-in browser here (Linux without WebKit, or a Wayland \
session): browse with your own browser tool, and propose vital_records with their `url`";

pub fn browse(b: Browse, ws: Option<WeakEntity<crate::workspace::Workspace>>, reply: Reply<PageRead>, cx: &mut App) {
    let Some((handle, view)) = archives(cx) else {
        let _ = reply.send(Err(NO_BROWSER.into()));
        return;
    };
    let _ = cx.update_window(handle, |_, window, cx| {
        view.update(cx, |a, cx| a.agent_browse(b, ws, reply, window, cx));
    });
}

pub fn record_image(agent: String, tab: Option<String>, shot: Shot, reply: Reply<Captured>, cx: &mut App) {
    let Some((handle, view)) = archives(cx) else {
        let _ = reply.send(Err(NO_BROWSER.into()));
        return;
    };
    let _ = cx.update_window(handle, |_, window, cx| {
        view.update(cx, |a, cx| a.agent_capture(&agent, tab.as_deref(), shot, reply, window, cx));
    });
}

pub fn hand_over(agent: String, tab: Option<String>, reason: String, reply: Reply<HandedOver>, cx: &mut App) {
    let Some((handle, view)) = archives(cx) else {
        let _ = reply.send(Err(NO_BROWSER.into()));
        return;
    };
    let _ = cx.update_window(handle, |_, window, cx| {
        view.update(cx, |a, cx| a.agent_hand_over(&agent, tab.as_deref(), reason, reply, window, cx));
    });
}

fn tab_name(id: u64) -> String {
    format!("t{id}")
}

/// `t3` → 3.
fn tab_id(name: &str) -> Option<u64> {
    name.trim().trim_start_matches(['t', 'T']).parse().ok()
}

impl Archives {
    /// The agent's tab named `tab`, or the tab of `lead` it opened, or (`open`) a new tab of its
    /// own; without any of these, the tab it last worked in.
    fn agent_target(
        &mut self,
        agent: &str,
        tab: Option<&str>,
        lead: Option<&str>,
        open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<usize, String> {
        let mine = |t: &super::Tab| t.agent.as_ref().is_some_and(|a| a.name == agent);
        if let Some(name) = tab {
            let id = tab_id(name).ok_or_else(|| format!("no tab “{name}”: give a tab as an answer named it (t3)"))?;
            let i = self.tabs.iter().position(|t| t.id == id).ok_or_else(|| {
                format!("tab {name} was closed (by the user, or with the window): open the page again without `tab`")
            })?;
            if self.tabs[i].agent.is_none() {
                return Err(format!("tab {name} is the user's: open the page in a tab of your own (without `tab`)"));
            }
            if !mine(&self.tabs[i]) {
                return Err(format!("tab {name} is another agent's: open the page in a tab of your own"));
            }
            return Ok(i);
        }
        if let Some(key) = lead
            && let Some(i) = self.tabs.iter().position(|t| mine(t) && t.lead.as_ref().is_some_and(|l| l.key == key))
        {
            return Ok(i);
        }
        if open {
            // Past its tabs, the agent's tab left longest ago is used again, once left a while: a
            // subagent of the same agent may still be reading it.
            let free = |t: &super::Tab| {
                mine(t)
                    && t.agent.as_ref().is_some_and(|a| {
                        !a.busy() && !a.paused && a.waiting.is_none() && a.last.elapsed() >= REUSE_AFTER
                    })
            };
            let count = self.tabs.iter().filter(|t| mine(t)).count();
            if count >= MAX_TABS {
                let idle = self.tabs.iter().enumerate().filter(|(_, t)| free(t)).min_by_key(|(_, t)| t.used);
                if let Some((i, _)) = idle {
                    self.tabs[i].lead = None;
                    self.tabs[i].agent = Some(AgentTab::new(agent));
                    return Ok(i);
                }
                if count >= 2 * MAX_TABS {
                    return Err(format!(
                        "your {count} tabs were all used in the last minutes: give `tab` to go on in one of yours"
                    ));
                }
            }
            // The window opened for this agent: its empty tab becomes the agent's.
            let blank = self.tabs.len() == 1
                && self.tabs[0].agent.is_none()
                && self.tabs[0].lead.is_none()
                && (self.tabs[0].url.is_empty() || self.tabs[0].url == "about:blank");
            let i = if blank {
                0
            } else {
                self.add_background_tab(window, cx);
                self.tabs.len() - 1
            };
            self.tabs[i].agent = Some(AgentTab::new(agent));
            return Ok(i);
        }
        // Without `tab`, its only tab: with several, a subagent could act in another one's.
        let own: Vec<usize> = (0..self.tabs.len()).filter(|&i| mine(&self.tabs[i])).collect();
        match own.as_slice() {
            [] => Err("you have no tab open: give `url` or a lead to open one".to_string()),
            [i] => Ok(*i),
            _ => Err(format!(
                "you have several tabs: say which with `tab` ({})",
                own.iter()
                    .map(|&i| format!("{} {}", tab_name(self.tabs[i].id), self.tabs[i].url))
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }

    /// A tab at the end, not brought to the front: the user keeps reading theirs.
    fn add_background_tab(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.next_id += 1;
        self.tabs.push(super::Tab::empty(self.next_id));
        cx.notify();
    }

    /// Makes the tab's page if it has none (a new tab, or one unloaded), hidden unless in front.
    fn ensure_page(&mut self, i: usize, window: &mut Window) -> Result<(), String> {
        let tx = self.tx.clone();
        let active = self.active;
        let web = self.web.as_mut().ok_or("no web view")?;
        let tab = &mut self.tabs[i];
        if tab.page.is_none() {
            let start = if tab.url.is_empty() { "about:blank".to_string() } else { tab.url.clone() };
            let page = super::engine::Page::new(&start, window, web, tab.id, tx)?;
            page.set_visible(i == active);
            tab.page = Some(page);
        }
        Ok(())
    }

    /// Checks that the agent may act in tab `i` now.
    fn agent_free(&self, i: usize) -> Result<(), String> {
        let tab = &self.tabs[i];
        let name = tab_name(tab.id);
        let a = tab.agent.as_ref().ok_or("not an agent's tab")?;
        if a.paused {
            return Err(format!(
                "the user took over tab {name}: wait for them, or ask them in the conversation; do not open the same page elsewhere"
            ));
        }
        if a.waiting.is_some() {
            return Err(format!(
                "tab {name} is waiting for the user (your hand_over): call hand_over again to wait for them"
            ));
        }
        if a.pending.is_some() {
            return Err(format!(
                "tab {name} is still busy with your previous call: one action at a time per tab, wait for its answer"
            ));
        }
        Ok(())
    }

    fn agent_browse(
        &mut self,
        b: Browse,
        ws: Option<WeakEntity<crate::workspace::Workspace>>,
        reply: Reply<PageRead>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let go = b.lead.as_ref().map(|l| l.url.clone()).or(b.url.clone());
        let lead_key = b.lead.as_ref().map(|l| l.key.clone());
        let i = match self.agent_target(&b.agent, b.tab.as_deref(), lead_key.as_deref(), go.is_some(), window, cx) {
            Ok(i) => i,
            Err(e) => {
                let _ = reply.send(Err(e));
                return;
            }
        };
        if let Err(e) = self.agent_free(i) {
            let _ = reply.send(Err(e));
            return;
        }
        if let (Some(l), Some(ws)) = (b.lead, ws) {
            self.tabs[i].lead = Some(LeadTab { key: l.key, title: l.title, sosa: l.sosa, ws });
        }
        let opened = go.clone().map(|url| (url, self.tabs[i].url.clone()));
        if let Some(url) = &go {
            self.tabs[i].url = url.clone();
            // The tab in front (the window opened for the agent): its address, not the empty field.
            if i == self.active {
                self.editing = false;
                window.focus(&self.focus, cx);
                self.address.update(cx, |s, cx| s.set_value(url.clone(), window, cx));
            }
        }
        let loaded = self.tabs[i].page.is_some();
        if let Err(e) = self.ensure_page(i, window) {
            let _ = reply.send(Err(e));
            return;
        }
        self.clock += 1;
        let clock = self.clock;
        let tab = &mut self.tabs[i];
        tab.used = clock;
        if let Some(a) = tab.agent.as_mut() {
            a.last = std::time::Instant::now();
        }
        let page = tab.page.as_ref().expect("made above");
        let quote = |s: &str| serde_json::to_string(s).unwrap_or_default();
        let (doing, acted) = if let Some(url) = &go {
            if loaded {
                page.load(url);
            }
            tab.message = None;
            (t!("archives.agent.opens"), true)
        } else if b.back {
            page.run("history.back()");
            (t!("archives.agent.back"), true)
        } else if let Some(text) = &b.click {
            page.run(&format!("{AGENT_JS};window.__grAgent.click({})", quote(text)));
            (t!("archives.agent.clicks", what = text), true)
        } else if let Some(code) = &b.script {
            page.run(&format!("{AGENT_JS};window.__grAgent.script({})", quote(code)));
            // What runs is shown to the user, in the strip above the page.
            let first: String = code.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect();
            (t!("archives.agent.runs", what = first), true)
        } else if let Some(field) = &b.field {
            let text = b.text.clone().unwrap_or_default();
            page.run(&format!("{AGENT_JS};window.__grAgent.type({},{},{})", quote(field), quote(&text), b.enter));
            (t!("archives.agent.types", what = field), true)
        } else {
            (t!("archives.agent.reads"), false)
        };
        let id = tab.id;
        let agent = tab.agent.as_mut().expect("an agent's tab");
        if !acted {
            // A plain read: the whole page, links and buttons included.
            agent.shown = 0;
        }
        agent.doing = doing.into();
        agent.pending = Some(Pending::Read {
            reply,
            last: None,
            polls: 0,
            from: b.from,
            done: None,
            failed: None,
            opened,
            script: b.script.is_some(),
            result: None,
            console: Vec::new(),
        });
        self.agent_watch(i, id, if acted { POLL } else { Duration::ZERO }, window, cx);
        cx.notify();
    }

    /// Reads the page of tab `id` every [`POLL`] while an answer waits for it.
    fn agent_watch(&mut self, i: usize, id: u64, first: Duration, window: &mut Window, cx: &mut Context<Self>) {
        let task = cx.spawn_in(window, async move |this, cx| {
            let mut delay = first;
            loop {
                cx.background_executor().timer(delay).await;
                let more = this.update(cx, |a, cx| a.agent_poll(id, cx)).unwrap_or(false);
                if !more {
                    break;
                }
                delay = POLL;
            }
        });
        if let Some(a) = self.tabs[i].agent.as_mut() {
            a._watch = Some(task);
        }
    }

    /// One read of the page; false once nobody waits for it.
    fn agent_poll(&mut self, id: u64, cx: &mut Context<Self>) -> bool {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else { return false };
        let name = tab_name(id);
        let place = Place::of(&tab.url, &tab.title);
        let lead = tab.lead.as_ref().map(|l| l.key.clone());
        let Some(agent) = tab.agent.as_mut() else { return false };
        let Some(Pending::Read { polls, last, .. }) = agent.pending.as_mut() else { return false };
        *polls += 1;
        if *polls > MAX_POLLS {
            // The page never settled (a viewer that animates…): as it was last read.
            let last = last.take();
            let Some(Pending::Read { reply, done, failed, from, opened, result, mut console, .. }) =
                agent.pending.take()
            else {
                return false;
            };
            agent.doing = SharedString::default();
            let answer = match last {
                Some(mut raw) => {
                    let (done, failed) = arrived(opened.as_ref(), &raw.url, done, failed);
                    console.append(&mut raw.console);
                    let mut page = PageRead { lead, ..page_read(name, *raw, place, from, done, failed, true) };
                    agent.trim_links(&mut page);
                    with_script(&mut page, result, console);
                    Ok(page)
                }
                None => Err(format!("the page of tab {name} does not answer (still loading): try again")),
            };
            let _ = reply.send(answer);
            cx.notify();
            return false;
        }
        if let Some(p) = &tab.page {
            p.run(&format!("{AGENT_JS};window.__grAgent.read()"));
        }
        true
    }

    /// `agent.js` read the page: answers once two reads in a row are the same.
    pub(super) fn agent_read(&mut self, i: usize, raw: RawRead, cx: &mut Context<Self>) {
        let tab = &mut self.tabs[i];
        let name = tab_name(tab.id);
        if !raw.url.is_empty() {
            tab.url = raw.url.clone();
        }
        if !raw.title.is_empty() {
            tab.title = raw.title.clone();
        }
        let place = Place::of(&tab.url, &tab.title);
        let lead = tab.lead.as_ref().map(|l| l.key.clone());
        let Some(agent) = tab.agent.as_mut() else { return };
        let Some(Pending::Read { last, script, done, failed, console, .. }) = agent.pending.as_mut() else { return };
        let mut raw = raw;
        // Kept from every read: the answer is made from the last one.
        console.append(&mut raw.console);
        let ran = !*script || done.is_some() || failed.is_some();
        let settled = raw.settled(last.as_deref());
        if !settled || !ran {
            *last = Some(Box::new(raw));
            return;
        }
        let Some(Pending::Read { reply, from, done, failed, opened, result, console, .. }) = agent.pending.take()
        else {
            return;
        };
        let (done, failed) = arrived(opened.as_ref(), &raw.url, done, failed);
        agent.doing = SharedString::default();
        agent._watch = None;
        let mut page = PageRead { lead, ..page_read(name, raw, place, from, done, failed, false) };
        agent.trim_links(&mut page);
        with_script(&mut page, result, console);
        let _ = reply.send(Ok(page));
        cx.notify();
    }

    /// `agent.js` clicked or typed (or could not).
    pub(super) fn agent_acted(&mut self, i: usize, done: Option<String>, failed: Option<String>, out: Option<String>) {
        if let Some(Pending::Read { done: d, failed: f, result, .. }) =
            self.tabs[i].agent.as_mut().and_then(|a| a.pending.as_mut())
        {
            *d = done;
            *f = failed;
            *result = out;
        }
    }

    fn agent_capture(
        &mut self,
        agent: &str,
        tab: Option<&str>,
        shot: Shot,
        reply: Reply<Captured>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let i = match self.agent_target(agent, tab, None, false, window, cx).and_then(|i| {
            self.agent_free(i)?;
            Ok(i)
        }) {
            Ok(i) => i,
            Err(e) => {
                let _ = reply.send(Err(e));
                return;
            }
        };
        if let Some(r) = shot.region
            && !(r.iter().all(|v| (0. ..=1.).contains(v)) && r[2] > 0. && r[3] > 0.)
        {
            let _ = reply.send(Err("`region` is [x, y, width, height], each from 0 to 1 of the image".into()));
            return;
        }
        if let Err(e) = self.ensure_page(i, window) {
            let _ = reply.send(Err(e));
            return;
        }
        let tab = &mut self.tabs[i];
        let page = tab.page.as_ref().expect("made above");
        // The view shown now, which the agent may have reached by the viewer's own buttons.
        if let Some(url) = page.url() {
            tab.url = url;
        }
        page.run(super::engine::CAPTURE_JS);
        let id = tab.id;
        let agent = tab.agent.as_mut().expect("an agent's tab");
        agent.doing = t!("archives.agent.captures").into();
        agent.last = std::time::Instant::now();
        agent.pending = Some(Pending::Capture { reply, shot });
        agent._watch = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CAPTURE_TIMEOUT).await;
            let _ = this.update(cx, |a, cx| {
                a.agent_captured(id, Err(format!(
                    "the viewer gave no image in {} s: is a view shown? `browse` with `tab` alone says what the tab shows",
                    CAPTURE_TIMEOUT.as_secs()
                )), cx)
            });
        }));
        cx.notify();
    }

    /// Is an agent waiting for the image of tab `i`? Then the capture's answer is the agent's.
    pub(super) fn agent_capturing(&self, i: usize) -> bool {
        matches!(self.tabs[i].agent.as_ref().and_then(|a| a.pending.as_ref()), Some(Pending::Capture { .. }))
    }

    /// The capture script's answer for the agent: the original saved for `propose_record`, and the
    /// part asked for, shrunk for the model, off the interface thread.
    pub(super) fn agent_capture_message(&mut self, i: usize, m: super::Message, cx: &mut Context<Self>) {
        let super::Message::Capture { ok, via, mime, data, error, url } = m else { return };
        let data = if ok { data } else { String::new() };
        let id = self.tabs[i].id;
        let task = cx.background_executor().spawn(async move {
            let (bytes, format, via) = if !url.is_empty() {
                let (b, f) = super::download_image(&url)?;
                (b, f, "file".to_string())
            } else {
                match image_of(&mime, &data) {
                    Some((b, f)) => (b, f, via),
                    None if error.is_empty() => return Err("no image of a record on this page".to_string()),
                    None => return Err(error),
                }
            };
            Ok((bytes, format, via))
        });
        cx.spawn(async move |this, cx| {
            let got = task.await;
            let _ = this.update(cx, |a, cx| a.agent_captured(id, got, cx));
        })
        .detach();
    }

    fn agent_captured(&mut self, id: u64, got: Result<(Vec<u8>, ImageFormat, String), String>, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else { return };
        let Some(agent) = tab.agent.as_mut() else { return };
        let Some(Pending::Capture { reply, shot }) = agent.pending.take() else { return };
        agent.doing = SharedString::default();
        agent._watch = None;
        let (url, title) = (tab.url.clone(), tab.title.clone());
        cx.notify();
        let (bytes, format, via) = match got {
            Ok(g) => g,
            Err(e) => {
                let _ = reply.send(Err(e));
                return;
            }
        };
        cx.background_executor()
            .spawn(async move {
                let _ = reply.send(captured(&bytes, format, via, url, title, tab_name(id), shot));
            })
            .detach();
    }

    fn agent_hand_over(
        &mut self,
        agent: &str,
        tab: Option<&str>,
        reason: String,
        reply: Reply<HandedOver>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let i = match self.agent_target(agent, tab, None, false, window, cx) {
            Ok(i) => i,
            Err(e) => {
                let _ = reply.send(Err(e));
                return;
            }
        };
        let id = self.tabs[i].id;
        let url = self.tabs[i].url.clone();
        let a = self.tabs[i].agent.as_mut().expect("an agent's tab");
        if a.pending.is_some() {
            let _ = reply.send(Err("this tab is still busy with your previous call: wait for its answer".into()));
            return;
        }
        if std::mem::take(&mut a.handed_back) && a.waiting.is_none() {
            let _ = reply.send(Ok(HandedOver { state: "done".into(), tab: tab_name(id), url }));
            return;
        }
        let reason = match a.waiting.take() {
            // Called again while the user has not finished: the same request, still shown.
            Some(w) if reason.trim().is_empty() => w.reason,
            _ => reason.trim().to_string(),
        };
        a.waiting = Some(Waiting { reason, reply: Some(reply) });
        a.paused = false;
        a._watch = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HAND_OVER_WAIT).await;
            let _ = this.update(cx, |a, _| {
                let Some(tab) = a.tabs.iter_mut().find(|t| t.id == id) else { return };
                let url = tab.url.clone();
                if let Some(reply) = tab.agent.as_mut().and_then(|a| a.waiting.as_mut()).and_then(|w| w.reply.take()) {
                    let _ = reply.send(Ok(HandedOver { state: "waiting".into(), tab: tab_name(id), url }));
                }
            });
        }));
        self.activate(i, window, cx);
        attention(window);
        cx.notify();
    }

    /// The user is done with what the agent handed over.
    pub(super) fn handed_back(&mut self, i: usize, cx: &mut Context<Self>) {
        let tab = &mut self.tabs[i];
        let (id, url) = (tab.id, tab.url.clone());
        let Some(a) = tab.agent.as_mut() else { return };
        let Some(w) = a.waiting.take() else { return };
        a._watch = None;
        match w.reply {
            Some(reply) => {
                let _ = reply.send(Ok(HandedOver { state: "done".into(), tab: tab_name(id), url }));
            }
            None => a.handed_back = true,
        }
        cx.notify();
    }

    /// Take Over / Give Back.
    pub(super) fn take_over(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(a) = self.tabs[i].agent.as_mut() {
            a.paused = !a.paused;
            if a.paused {
                // What it was waiting for will not come: the agent hears it at once.
                let e = "the user took over the tab: wait for them, or ask them in the conversation".to_string();
                match a.pending.take() {
                    Some(Pending::Read { reply, .. }) => drop(reply.send(Err(e))),
                    Some(Pending::Capture { reply, .. }) => drop(reply.send(Err(e))),
                    None => {}
                }
                a._watch = None;
                a.doing = SharedString::default();
            }
        }
        cx.notify();
    }
}

/// The app asks for the user: the Dock icon bounces until GEDRoots comes to the front (macOS), the
/// taskbar button flashes (Windows), the window is marked urgent (X11).
fn attention(window: &Window) {
    #[cfg(target_os = "macos")]
    {
        use objc2::MainThreadMarker;
        use objc2_app_kit::{NSApplication, NSRequestUserAttentionType};
        if let Some(mtm) = MainThreadMarker::new() {
            NSApplication::sharedApplication(mtm).requestUserAttention(NSRequestUserAttentionType::CriticalRequest);
        }
    }
    #[cfg(not(target_os = "macos"))]
    window.request_attention();
    #[cfg(target_os = "macos")]
    let _ = window;
}

/// Whether the page asked opened: a tab still on the page before, or blank, did not; a viewer that
/// shows another view of the register than the one asked (past its last view) says so.
fn arrived(
    opened: Option<&(String, String)>,
    shown: &str,
    done: Option<String>,
    failed: Option<String>,
) -> (Option<String>, Option<String>) {
    let Some((asked, before)) = opened else { return (done, failed) };
    let norm = |u: &str| u.split('#').next().unwrap_or("").trim_end_matches('/').to_string();
    let (asked_n, shown_n) = (norm(asked), norm(shown));
    if failed.is_some() || asked_n == shown_n {
        return (done, failed);
    }
    if shown.starts_with("about:") || (!before.is_empty() && shown_n == norm(before)) {
        let why = format!(
            "the page asked did not open: the tab still shows {shown}. The site may refuse to be shown here, or still be loading: read the tab again before going on"
        );
        return (done, Some(why));
    }
    let path = |u: &str| u.split(['?', '#']).next().unwrap_or("").trim_end_matches('/').to_string();
    if path(asked) == path(shown) {
        let note = format!(
            "the site shows {shown}, not the address asked ({asked}): the view asked may not exist (past the register's last view)"
        );
        return (Some(done.map_or(note.clone(), |d| format!("{d}; {note}"))), failed);
    }
    (done, failed)
}

fn page_read(
    tab: String,
    raw: RawRead,
    place: Place,
    from: usize,
    done: Option<String>,
    failed: Option<String>,
    loading: bool,
) -> PageRead {
    let text = fold_text(&raw.text);
    let links = fold_links(raw.links);
    PageRead {
        tab,
        url: raw.url,
        title: raw.title,
        archive: place.source,
        register: place.register,
        detail: place.detail,
        done,
        failed,
        text: text.chars().skip(from).take(TEXT_CHARS).collect(),
        length: text.chars().count(),
        from,
        links,
        buttons: raw.buttons,
        same_links: false,
        fields: raw.fields,
        loading,
        script_result: None,
        console: Vec::new(),
        lead: None,
    }
}

/// Longest answer of a script, in characters.
const SCRIPT_CHARS: usize = 20_000;
/// Console lines sent with an answer: the last ones.
const CONSOLE_LINES: usize = 50;

/// What the script returned (JSON as the page made it), and the console since the last answer.
fn with_script(page: &mut PageRead, result: Option<String>, mut console: Vec<String>) {
    page.script_result = result.map(|r| {
        if r.chars().count() > SCRIPT_CHARS {
            let cut: String = r.chars().take(SCRIPT_CHARS).collect();
            serde_json::Value::String(format!("{cut}… (cut at {SCRIPT_CHARS} characters: return less)"))
        } else {
            serde_json::from_str(&r).unwrap_or(serde_json::Value::String(r))
        }
    });
    if console.len() > CONSOLE_LINES {
        console.drain(..console.len() - CONSOLE_LINES);
    }
    page.console = console;
}

/// The original saved for `propose_record`, and what the model sees of it.
fn captured(
    bytes: &[u8],
    format: ImageFormat,
    via: String,
    url: String,
    title: String,
    tab: String,
    shot: Shot,
) -> Result<Captured, String> {
    let (region, side) = (shot.region, shot.side);
    let file = crate::pasted::store(bytes, format)?;
    let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let (width, height) = (img.width(), img.height());
    let part = match region {
        Some([x, y, w, h]) => {
            let (fw, fh) = (width as f32, height as f32);
            let (px, py) = ((x * fw) as u32, (y * fh) as u32);
            let pw = ((w * fw) as u32).clamp(1, width.saturating_sub(px).max(1));
            let ph = ((h * fh) as u32).clamp(1, height.saturating_sub(py).max(1));
            img.crop_imm(px.min(width - 1), py.min(height - 1), pw, ph)
        }
        None => img,
    };
    let shown = if part.width().max(part.height()) > side {
        part.resize(side, side, image::imageops::FilterType::Triangle)
    } else {
        part
    };
    let mut jpeg = Vec::new();
    shown
        .to_rgb8()
        .write_to(&mut std::io::Cursor::new(&mut jpeg), image::ImageFormat::Jpeg)
        .map_err(|e| e.to_string())?;
    Ok(Captured {
        file: file.to_string_lossy().into_owned(),
        url,
        title,
        tab,
        source: via,
        width,
        height,
        region,
        shown_width: shown.width(),
        shown_height: shown.height(),
        jpeg,
    })
}

/// Text of a page given at once; `from` reads further.
const TEXT_CHARS: usize = 8000;
/// Links given at most, once folded.
const LINKS: usize = 80;
/// Shortest run of numbered lines or links that is folded.
const RUN: usize = 4;

/// A line or link text split around its last number: `GAHARD-N-1870_0012` is
/// (`GAHARD-N-1870_`, 12, ``).
fn numbered(s: &str) -> Option<(&str, u64, &str)> {
    let end = s.rfind(|c: char| c.is_ascii_digit())? + 1;
    let start = s[..end].char_indices().rev().find(|(_, c)| !c.is_ascii_digit()).map_or(0, |(i, c)| i + c.len_utf8());
    let n = s[start..end].parse().ok()?;
    let suffix = &s[end..];
    (suffix.chars().count() <= 6).then_some((&s[..start], n, suffix))
}

/// Lengths of the runs of items numbered one after the other (same text around the number).
fn runs<T>(items: &[T], key: impl Fn(&T) -> &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < items.len() {
        let mut j = i + 1;
        if let Some((p, n, s)) = numbered(key(&items[i])) {
            while j < items.len()
                && numbered(key(&items[j])).is_some_and(|(p2, n2, s2)| p2 == p && s2 == s && n2 == n + (j - i) as u64)
            {
                j += 1;
            }
        }
        out.push(j - i);
        i = j;
    }
    out
}

/// The text with each run of numbered lines (a viewer's list of 300 images) as one line.
fn fold_text(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    for len in runs(&lines, |l| l.trim()) {
        if len >= RUN {
            out.push(format!("{} … {} ({len} lines)", lines[i].trim(), lines[i + len - 1].trim()));
        } else {
            out.extend(lines[i..i + len].iter().map(|l| l.to_string()));
        }
        i += len;
    }
    out.join("\n")
}

/// The links with each run of numbered links as one, then the first [`LINKS`].
fn fold_links(links: Vec<Link>) -> Vec<Link> {
    let mut out = Vec::new();
    let mut i = 0;
    for len in runs(&links, |l| l.text.as_str()) {
        if len >= RUN {
            let (first, last) = (&links[i], &links[i + len - 1]);
            out.push(Link {
                text: format!("{} … {} ({len} links, the last to {})", first.text, last.text, last.url),
                url: first.url.clone(),
            });
        } else {
            out.extend(links[i..i + len].iter().cloned());
        }
        i += len;
    }
    out.truncate(LINKS);
    out
}

#[cfg(test)]
mod tests {
    use super::{
        Field, Link, MODEL_SIDE, RawRead, SCRIPT_CHARS, Shot, arrived, captured, fold_links, fold_text, register_goal,
        tab_id, view_number, without_view,
    };
    use gedcom::leads::Goal;

    #[test]
    fn says_when_the_page_asked_did_not_open() {
        let asked = ("https://wiki.example/Orte".to_string(), "https://reg.example/r/1/?pg=58".to_string());
        let (_, failed) = arrived(Some(&asked), "https://reg.example/r/1/?pg=58", None, None);
        assert!(failed.unwrap().contains("did not open"));
        let (_, failed) = arrived(Some(&asked), "about:blank", None, None);
        assert!(failed.is_some());
        let past = ("https://reg.example/r/2/?pg=120".to_string(), String::new());
        let (done, failed) = arrived(Some(&past), "https://reg.example/r/2/?pg=1", None, None);
        assert!(failed.is_none() && done.unwrap().contains("may not exist"));
        let (done, failed) = arrived(Some(&past), "https://reg.example/r/2/?pg=120", None, None);
        assert!(done.is_none() && failed.is_none());
        // A redirection to another site (a sign-in) is the site's own answer.
        let (done, failed) = arrived(Some(&past), "https://login.example/", None, None);
        assert!(done.is_none() && failed.is_none());
    }

    #[test]
    fn the_view_shown_and_its_register() {
        let field = |label: &str, value: &str| Field {
            label: label.into(),
            value: value.into(),
            options: vec![],
            checked: None,
        };
        // The viewer's page field, “/ 342”, else the address.
        assert_eq!(view_number(&[field("Vue / 342", "31")], "http://x/r"), Some(31));
        assert_eq!(view_number(&[field("Rechercher", "Rouxel")], "http://x/r?pg=7"), Some(7));
        assert_eq!(view_number(&[field("Rechercher", "12")], "http://x/communes"), None);
        assert_eq!(without_view("LIF_D_1870 · Liffré · vue 31"), "LIF_D_1870 · Liffré");
        assert_eq!(without_view("3E 502/8 · 31/342"), "3E 502/8");
        assert_eq!(register_goal("Décès 1870–1879"), Some(Goal::Death));
        assert_eq!(register_goal("Baptêmes, 1780-1792"), Some(Goal::Birth));
        assert_eq!(register_goal("Mariages 1860–1869"), Some(Goal::Marriage));
        assert_eq!(register_goal("Naissances, mariages, décès 1793-1802"), None);
    }

    #[test]
    fn numbered_runs_are_folded() {
        let list: Vec<String> = (1..=62).map(|i| format!("GAHARD-N-1870_{i:04}")).collect();
        let text = format!("Naissances 1870–1879\nVue 1 / 62\n{}\nVue suivante", list.join("\n"));
        assert_eq!(
            fold_text(&text),
            "Naissances 1870–1879\nVue 1 / 62\nGAHARD-N-1870_0001 … GAHARD-N-1870_0062 (62 lines)\nVue suivante"
        );
        // Short runs and lines that only share a number stay.
        assert_eq!(fold_text("acte 1\nacte 2\nacte 3"), "acte 1\nacte 2\nacte 3");
        assert_eq!(fold_text("1852\n1853 x\n1854\n1855"), "1852\n1853 x\n1854\n1855");
        let links: Vec<Link> = (1..=62)
            .map(|i| Link { text: format!("GAHARD-N-1870_{i:04}"), url: format!("https://a.fr/r/?pg={i}") })
            .chain([Link { text: "Aide".into(), url: "https://a.fr/aide".into() }])
            .collect();
        let folded = fold_links(links);
        assert_eq!(folded.len(), 2);
        assert_eq!(
            folded[0].text,
            "GAHARD-N-1870_0001 … GAHARD-N-1870_0062 (62 links, the last to https://a.fr/r/?pg=62)"
        );
        assert_eq!(folded[0].url, "https://a.fr/r/?pg=1");
        assert_eq!(folded[1].text, "Aide");
    }
    use gpui_kit::ImageFormat;

    /// What is left out of an answer must not be required by its schema (MCP clients check it).
    #[test]
    fn answers_match_their_schema() {
        let schema = serde_json::to_value(schemars::schema_for!(super::PageRead)).unwrap();
        let required: Vec<&str> = schema["required"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
        for optional in ["from", "loading", "done", "failed", "register", "detail"] {
            assert!(!required.contains(&optional), "{optional}");
        }
    }

    #[test]
    fn tab_names() {
        assert_eq!(tab_id("t12"), Some(12));
        assert_eq!(tab_id("3"), Some(3));
        assert_eq!(tab_id("tab"), None);
    }

    #[test]
    fn a_script_answers_with_what_it_returned() {
        let raw: RawRead = serde_json::from_str(r#"{"url":"https://a.fr/v","console":["log: 3 views"]}"#).unwrap();
        let read = |result: Option<&str>, console: Vec<String>| {
            let place = crate::archives::Place::of("https://a.fr/v", "");
            let mut page = super::page_read("t1".into(), raw.clone(), place, 0, None, None, false);
            super::with_script(&mut page, result.map(str::to_string), console);
            page
        };
        let page = read(Some(r#"{"views":340}"#), raw.console.clone());
        assert_eq!(page.script_result, Some(serde_json::json!({"views": 340})));
        assert_eq!(page.console, ["log: 3 views"]);
        // A long answer is cut and says so; the console keeps its last lines.
        let long = format!("\"{}\"", "x".repeat(SCRIPT_CHARS + 10));
        let lines: Vec<String> = (0..80).map(|i| format!("log: {i}")).collect();
        let page = read(Some(&long), lines);
        assert!(page.script_result.unwrap().as_str().unwrap().ends_with("return less)"));
        assert_eq!((page.console.len(), page.console[0].as_str()), (50, "log: 30"));
    }

    #[test]
    fn reads_settle() {
        let raw = |text: &str| RawRead {
            ready: true,
            busy: 0,
            quiet: 1000,
            url: "https://a.fr/v".into(),
            title: String::new(),
            text: text.into(),
            links: vec![],
            buttons: vec![],
            fields: vec![],
            console: vec![],
        };
        assert!(raw("a").settled(Some(&raw("a"))));
        assert!(!raw("a").settled(None));
        assert!(!raw("ab").settled(Some(&raw("a"))));
        let fetching = RawRead { busy: 1, ..raw("a") };
        assert!(!fetching.settled(Some(&raw("a"))));
        let changing = RawRead { quiet: 100, ..raw("a") };
        assert!(!changing.settled(Some(&raw("a"))));
    }

    #[test]
    fn captures_a_region_shrunk() {
        let img = image::RgbImage::from_pixel(4000, 3000, image::Rgb([200, 190, 170]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let whole =
            captured(&png, ImageFormat::Png, "iiif".into(), "u".into(), "t".into(), "t1".into(), Shot::READ).unwrap();
        assert_eq!((whole.width, whole.height), (4000, 3000));
        assert_eq!((whole.shown_width, whole.shown_height), (1568, 1176));
        let part = captured(
            &png,
            ImageFormat::Png,
            "iiif".into(),
            "u".into(),
            "t".into(),
            "t1".into(),
            Shot { region: Some([0.5, 0.5, 0.25, 0.25]), side: MODEL_SIDE },
        )
        .unwrap();
        assert_eq!((part.shown_width, part.shown_height), (1000, 750));
        let glance =
            captured(&png, ImageFormat::Png, "iiif".into(), "u".into(), "t".into(), "t1".into(), Shot::GLANCE).unwrap();
        assert_eq!((glance.shown_width, glance.shown_height), (768, 576));
        let _ = std::fs::remove_file(glance.file);
        let _ = std::fs::remove_file(whole.file);
        let _ = std::fs::remove_file(part.file);
    }
}
