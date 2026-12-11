//! GEDRoots' MCP tools and the HTTP server that serves them. They read the file; the writing tools,
//! `propose_record`, `propose_change` and `propose_chapter`, only add a proposal to review in the app
//! (kept in the file until decided), and `note_research` writes only the research log
//! (`_GR_TASK`), with an undo point. What the file keeps is the agents' shared memory:
//! `resume_research` gives any agent the state of the research where the last one left it.

use super::book::{self, Books, ProposeChapterParams, ReadBookParams};
use super::change::{self, ChangeParams, ChangeProposed};
use super::propose::{self, Decision, ProposeParams};
use super::viz::{self as visual, ReadVizParams, Visualizations};
use super::{Ask, Request, Snapshot, apps};
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::response::Response;
use gedcom::RecordKind;
use gedcom::agent_proposals::{Outcome, ProposalKind};
use gedcom::context::FileContext;
use gedcom::leads::{Goal, Lead, LogKind, Years};
use gedcom::research::{PersonRef, PersonSheet, QualityFilter, QualityReport, current_year};
use gedcom::research_log::{NewEntry, SearchResult, TaskState, UNKNOWN_AGENT};
use rmcp::handler::server::wrapper::{Json, Parameters};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ServerHandler, prompt_handler, tool, tool_handler, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

/// Decisions already told, by tree key and agent name: the index in the tree's `decided` list.
pub type Told = std::sync::Arc<std::sync::Mutex<std::collections::HashMap<(String, String), usize>>>;

#[derive(Clone)]
pub struct GedrootsMcp {
    bridge: async_channel::Sender<Ask>,
    /// How far each agent has been told the decisions of each tree's review page, shared by every
    /// request: since MCP 2026-07-28 a request carries no session, so this is kept per tree and
    /// agent, never per connection.
    told: Told,
    /// Name the agent gives in this request (`clientInfo`, sent with every request since MCP
    /// 2026-07-28, at `initialize` before).
    agent: std::sync::Arc<std::sync::Mutex<String>>,
    /// The session's host draws cards in its chat (MCP Apps): it lists the tools they call.
    ui: std::sync::Arc<std::sync::atomic::AtomicBool>,
    prompt_router: rmcp::handler::server::router::prompt::PromptRouter<Self>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SearchParams {
    /// Tree to work on, as `file_context` names it in `trees`, when several are open (default: the one in
    /// front in GEDRoots).
    pub tree: Option<String>,
    /// Query as typed in GEDRoots' search box: words of a name or place, spelling variants found
    /// by sound (Carl finds Karl), and the advanced search keywords (`born:<1850`, `died:1900-1910`,
    /// `place:manche`, `sosa:1-15`, `descendants:@I12@`…).
    pub query: Option<String>,
    /// Instead of `query`, the people named in a record, before proposing it: for each one without
    /// `id`, the people of the tree who could be them, with the reason.
    pub record: Option<propose::VitalRecordMatch>,
    /// Maximum number of results (default 50).
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PersonParams {
    /// Tree to work on, as `file_context` names it in `trees`, when several are open (default: the one in
    /// front in GEDRoots).
    pub tree: Option<String>,
    /// Person id, as returned by another tool (e.g. `I12`).
    pub id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ContextParams {
    /// Tree to work on, as `file_context` names it in `trees`, when several are open (default: the one in
    /// front in GEDRoots).
    pub tree: Option<String>,
    /// Records of each kind given as examples (default 5, at most 20).
    pub examples: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ResumeParams {
    /// Tree to work on, as `file_context` names it in `trees`, when several are open (default: the one in
    /// front in GEDRoots).
    pub tree: Option<String>,
    /// One person (id): all their leads and their unions', whatever their state, with their log,
    /// and the proposals about them. Without it: where the research of the whole tree stands.
    pub person: Option<String>,
    /// People whose leads to search next, in the syntax of GEDRoots' search: `sosa:1-63` (the root
    /// person's ancestors over 6 generations, the default), `sosa:1-15 place:manche`,
    /// `name:guyot born:<1850`, `descendants:@I12@`…
    pub focus: Option<String>,
    /// Maximum number of leads to search next (default 20, at most 200).
    pub limit: Option<usize>,
}

/// What an entry of the research log is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum NoteKind {
    /// A lead you are about to search: it becomes `planned`, with `text` as the reason.
    Plan,
    /// A register, index or database searched, whatever its result.
    Search,
    /// A record that may be the one, not tied to the person yet.
    Clue,
    /// Where the lead stands as you stop, for whoever takes it up next.
    Handoff,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct BrowseParams {
    /// Your tab (`t3`, from a previous answer): to act in it or read it again. Without it, `url` or
    /// the lead opens a tab of your own, and an action goes to your only tab (with several, give
    /// it).
    pub tab: Option<String>,
    /// Page to open.
    pub url: Option<String>,
    /// A lead to search: its person's id (for a marriage, either spouse) and `goal`, as
    /// `resume_research` gives them. Opens `url`, or the `link` of its `where_to_look`, in the
    /// lead's tab; the views read there go in the lead's log.
    pub person: Option<String>,
    pub goal: Option<Goal>,
    /// For a marriage of someone with several unions: the spouse's id.
    pub spouse: Option<String>,
    /// Which `where_to_look` entry of the lead, from 0 (default: the first with a `link`).
    #[serde(rename = "where")]
    pub where_index: Option<usize>,
    /// Tree of the lead, as `file_context` names it in `trees`, when several are open.
    pub tree: Option<String>,
    /// Clicks the link or button with this text or label, or ticks the box with this label (a
    /// choice among several: picks it).
    pub click: Option<String>,
    /// Types `text` in the field with this label, placeholder or value (`fields` in the answer).
    /// In a list, `text` is one of its `options`.
    /// In a viewer, its page number field (“/ 340”) with `enter` goes straight to a view: better
    /// than many clicks on next or previous.
    pub field: Option<String>,
    pub text: Option<String>,
    /// After typing: presses Enter (submits the form).
    pub enter: Option<bool>,
    /// Goes back to the previous page.
    pub back: Option<bool>,
    /// JavaScript run in your tab's page, as the body of an async function: `return` a value (sent
    /// back as JSON in `script_result`), `await` works. For what the other options cannot do: a
    /// form or a viewer they miss, the site's own data (its JSON, a IIIF manifest). The page's
    /// console and errors come in `console`.
    pub script: Option<String>,
    /// Where the page's text starts in the answer, to read a long page further (`length`).
    pub from: Option<usize>,
    /// Also sends the image of the view, once the page has settled, as `record_image` takes it:
    /// `glance` small (768 pixels) to skim a view (which records, the names in the margin), `read`
    /// at the size to read a record (1568 pixels). Saves a `record_image` call.
    pub image: Option<ImageSize>,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ImageSize {
    Glance,
    Read,
}

/// `browse`'s answer: the page, and the view's image when asked for.
#[derive(Debug, Serialize, JsonSchema)]
pub struct BrowseAnswer {
    #[serde(flatten)]
    pub page: crate::archives::agent::PageRead,
    /// The view's image, sent with this answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<ViewImage>,
    /// Why the view's image could not be taken (a page with no record).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_failed: Option<String>,
}

/// The view's image sent with `browse`'s answer.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ViewImage {
    /// The original: give it as is to `propose_record`'s `file`.
    pub file: String,
    /// `iiif` and `file` are the original; `canvas` is the viewer's drawing; `screen` is what the
    /// screen shows.
    pub source: String,
    pub width: u32,
    pub height: u32,
    /// The image you see in this answer was shrunk to this size.
    pub shown_width: u32,
    pub shown_height: u32,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RecordImageParams {
    /// Your tab, from `browse`.
    pub tab: Option<String>,
    /// Only this part of the image, at full resolution: [x, y, width, height], each from 0 to 1 (a
    /// margin, a signature, a name you could not read).
    pub region: Option<[f32; 4]>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct HandOverParams {
    /// Your tab, from `browse`.
    pub tab: Option<String>,
    /// What the user must do and why, in one sentence, in the tree's language: shown above the
    /// page (“The archives ask to prove you are not a robot before showing the register”).
    pub reason: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct NoteParams {
    /// Tree to work on, as `file_context` names it in `trees`, when several are open (default: the one in
    /// front in GEDRoots).
    pub tree: Option<String>,
    pub kind: NoteKind,
    /// Person id (for a marriage, either spouse).
    pub person: String,
    pub goal: Goal,
    /// For a marriage of someone with several unions: the spouse's id.
    pub spouse: Option<String>,
    /// plan: why this lead, in one sentence. search: what was searched, archive, register or index,
    /// place and the names tried with their spellings (“Decennial tables of Saint-Lô, deaths
    /// 1853–1862, MARCHAND, MARCHANT”). clue: the record (“Burial of Jean MARCHAND, 4 May 1858,
    /// Carentan”). handoff: where the lead stands.
    pub text: String,
    /// search: found, nothing or partial (a mention or an index entry without the record).
    pub result: Option<SearchResult>,
    /// First and last year searched.
    pub from_year: Option<i32>,
    pub to_year: Option<i32>,
    /// Place searched, as the tree names it.
    pub place: Option<String>,
    /// Page of the register or of the record in the archive's viewer.
    pub url: Option<String>,
    /// What else you saw: a person of the same name ruled out, a gap in the registers…
    pub note: Option<String>,
    /// clue: what speaks for it being this person (names, ages, places, relatives).
    #[serde(rename = "for")]
    pub evidence_for: Option<String>,
    /// clue: what speaks against it.
    pub against: Option<String>,
    /// handoff: the next search to make, precise enough to make it without asking.
    pub next: Option<String>,
    /// Nothing left to search for this lead for now: it becomes `not_found`.
    pub finished: Option<bool>,
    /// To correct an entry of this lead's log (a misread name, a search noted on the wrong lead):
    /// the start of its `text`. This note takes its place; with an empty `text`, the entry is
    /// removed.
    pub corrects: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct QualityParams {
    /// Tree to work on, as `file_context` names it in `trees`, when several are open (default: the one in
    /// front in GEDRoots).
    pub tree: Option<String>,
    /// Only this category: dates, family, structure, empty, media, places, sources, files, coords.
    pub category: Option<String>,
    /// Only this kind of issue (`death_before_birth`, `empty_fact`…).
    pub code: Option<String>,
    /// Only the issues about this record (person, family, source… id).
    pub record: Option<String>,
    /// Also the issues the user hid because they checked them (default false).
    pub include_hidden: Option<bool>,
    /// Issues to skip, to read the next page (default 0).
    pub offset: Option<usize>,
    /// Maximum number of issues (default 100, at most 500).
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SourceSearch {
    /// Tree to work on, as `file_context` names it in `trees`, when several are open (default: the one in
    /// front in GEDRoots).
    pub tree: Option<String>,
    /// Words of the source's title, register, call number or repository name.
    pub query: String,
    /// Maximum number of results (default 30).
    pub limit: Option<usize>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct RepositoryRef {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct SourceRef {
    pub id: String,
    pub title: String,
    /// Register or collection (PUBL).
    pub register: String,
    pub repository: Option<RepositoryRef>,
    pub call_number: String,
    /// Records recorded from this source: 1 for a source per record, more for a whole register.
    pub records: usize,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Sources {
    pub sources: Vec<SourceRef>,
    /// Repositories whose name matches, to cite in a new source.
    pub repositories: Vec<RepositoryRef>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LocateParams {
    /// Tree to work on, as `file_context` names it in `trees`, when several are open (default: the one in
    /// front in GEDRoots).
    pub tree: Option<String>,
    /// The place as the record or the tree writes it, with what tells it apart: "Saint-Martin,
    /// Manche", "Lebach, Saarland".
    pub place: String,
    /// Ids of the record's people already in the tree: their events and their relatives' are the
    /// context that picks the right homonym.
    #[serde(default)]
    pub people: Vec<String>,
    /// Date of the record (GEDCOM), to put the events closest in time first.
    pub date: Option<String>,
    /// Maximum number of candidates (default 8, at most 15).
    pub limit: Option<usize>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct TreePlace {
    /// As the tree writes it: give it as is in `propose_record`.
    pub place: String,
    pub located: bool,
    /// Events and records that name it.
    pub uses: usize,
    /// False when it does not split into the tree's place format (`format`).
    pub follows_format: bool,
    /// The place completed with the best candidate when it is `likely`: missing jurisdictions
    /// (postal code, département, region) filled, in the tree's format. When it is this place,
    /// propose_change `set_coordinates` then `rename_place` to this name.
    pub completed: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct NearbyPlace {
    /// “Birth of Jean MARCHAND, 1802, Agneaux (Manche)”.
    pub event: String,
    /// self, father, mother, spouse, child or sibling of the people given.
    pub relation: String,
    pub latitude: f64,
    pub longitude: f64,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct PlaceCandidate {
    /// The place in the tree's place format: give it as the record's (or a fact's) `place`, and in
    /// `locations`.
    pub place: String,
    /// Name and broader jurisdictions, as the gazetteer gives them.
    pub name: String,
    pub context: String,
    pub latitude: f64,
    pub longitude: f64,
    /// OpenStreetMap identifier (`relation/415228`): give it in `locations`.
    pub osm: Option<String>,
    /// Distance to the closest place of `nearby`, in km.
    pub distance_km: Option<f64>,
    /// That closest event.
    pub nearest: Option<String>,
    /// `likely`, `possible` or `unlikely`, from what speaks for and against it in `why`.
    pub fit: String,
    /// The reasons: distance to the family's events, the jurisdictions the query names, its level
    /// (a département is not a municipality), its country.
    pub why: Vec<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Located {
    /// Places of the tree with this name: when one is the record's place, use it (it needs no
    /// location, or, if not located, propose_change set_coordinates).
    pub in_tree: Vec<TreePlace>,
    /// Located places of the people's events and their relatives', closest in time first.
    pub nearby: Vec<NearbyPlace>,
    /// What the gazetteer (OpenStreetMap) finds, the best fit first.
    pub candidates: Vec<PlaceCandidate>,
    /// The tree's place format (`HEAD.PLAC.FORM`): a new place gives each jurisdiction in this
    /// order, empty ones kept. A candidate's `place` already follows it.
    pub format: Vec<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct NewPerson {
    /// Temporary id: link it (`identity` link) to name the same new person in another proposal.
    pub id: String,
    pub role: String,
    pub name: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Proposed {
    /// Id of the proposal (`P3`): give it in `replaces` to correct it, or to `withdraw_proposal`.
    pub id: String,
    /// Always "waiting for review": the user compares and saves it in GEDRoots.
    pub status: String,
    /// Proposals waiting for review in GEDRoots.
    pub waiting: usize,
    /// What saving it will write, one line per change the user reviews (deduced facts included):
    /// check it against the record.
    pub will_write: Vec<String>,
    /// The people it creates, with their temporary id.
    pub new_people: Vec<NewPerson>,
    /// New places it adds to the tree without coordinates: locate each with `locate_place` and
    /// propose again with `replaces` and `locations`, unless no candidate fits.
    pub unlocated_places: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ProposalId {
    /// Tree to work on, as `file_context` names it in `trees`, when several are open (default: the one in
    /// front in GEDRoots).
    pub tree: Option<String>,
    /// Id of a waiting proposal (`P3`), from `propose_record` or `resume_research`.
    pub id: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ProposalPerson {
    pub role: String,
    pub name: String,
    /// link, create or mention.
    pub identity: String,
    /// Id in the tree (link), or temporary id (create).
    pub id: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct WaitingProposal {
    pub id: String,
    pub kind: ProposalKind,
    /// “Marriage · Johann SCHANDL & Maria RIEDAUER”.
    pub title: String,
    pub agent: String,
    /// When it was sent (GEDCOM date, UTC time).
    pub date: String,
    /// A record: its people, with the temporary id of those it creates (link it to name them).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub people: Vec<ProposalPerson>,
    /// A record: what saving it will write.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub will_write: Vec<String>,
}

/// A proposal no longer waiting, as the file keeps it.
#[derive(Debug, Serialize, JsonSchema)]
pub struct DecidedProposal {
    pub id: String,
    pub kind: ProposalKind,
    pub title: String,
    pub agent: String,
    pub date: String,
    pub outcome: Outcome,
    /// The user's reason (with `changes_requested`, what to change), the proposal that replaced
    /// it, or why it could not be queued again.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// The people (or families) it is about; once saved, those it created too.
    pub about: Vec<PersonRef>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Withdrawn {
    /// Proposals still waiting for review.
    pub waiting: usize,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Candidate {
    pub person: PersonRef,
    /// Why they could be this person (“father of Jean BLANC · born 4 APR 1770”).
    pub reason: String,
    /// Strong enough that `propose_record` refuses to create the person without linking them or
    /// listing them in `not`.
    pub likely: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct PersonMatches {
    /// Index in `people`.
    pub index: usize,
    pub role: String,
    pub name: String,
    /// People of the tree who could be this person, most likely first.
    pub candidates: Vec<Candidate>,
}

/// `file_context`: the open trees, then how the file is written.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Context {
    /// The trees open in GEDRoots, the one in front first.
    pub trees: Vec<TreeInfo>,
    #[serde(flatten)]
    pub file: FileContext,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct TreeInfo {
    /// Name to give as `tree` to the other tools.
    pub name: String,
    /// Name of the `.ged` file (none for a tree never saved).
    pub file: Option<String>,
    /// Stable identifier of the tree, to tell apart two trees of the same name.
    pub id: Option<String>,
    pub people: usize,
    pub families: usize,
    pub sources: usize,
    pub media: usize,
    /// Root person, start of the Sosa numbering.
    pub root: Option<PersonRef>,
    /// The tree the tools use when they name none.
    pub in_front: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Found {
    /// With `query`: the people found.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub people: Option<Vec<PersonRef>>,
    /// With `record`: for each person of the record without id, the candidates of the tree.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matches: Option<Vec<PersonMatches>>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Resume {
    /// Language of the tree (BCP 47, `HEAD.LANG`; empty when the file does not say: the one its
    /// records are written in). Write everything you note in the research log in it.
    pub language: String,
    /// Leads being worked on, by you or another agent or the user (planned, or with a clue or a
    /// handoff), last worked on first: carry on from there. For one `person`, each with its whole
    /// log; for the tree, at most `limit`, each with its clues and its last three other
    /// entries (`person` gives the rest).
    pub in_progress: Vec<Lead>,
    /// Number of leads in progress before the limit, for the tree.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub in_progress_total: usize,
    /// Other leads: for `focus`, those still to search, best first; for a person, all of them.
    pub other_leads: Vec<Lead>,
    /// Number of other leads before the limit.
    pub other_total: usize,
    /// Proposals the user rejected asking for changes, not corrected yet, oldest first: do these
    /// first. Read `note`, then propose it again with `replaces` and the proposal's id (or
    /// `withdraw_proposal` if you cannot).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changes_requested: Vec<DecidedProposal>,
    /// Proposals waiting for the user in GEDRoots' review page, in its order.
    pub waiting: Vec<WaitingProposal>,
    /// What became of the others, most recent first.
    pub decided: Vec<DecidedProposal>,
    /// Leads left out, the last ones, so that the answer stays readable: ask for fewer (`limit`),
    /// a narrower `focus`, or one `person`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub left_out: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// `note_research`'s answer: the lead as it stands after the note, without its log.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Noted {
    pub person: PersonRef,
    pub goal: Goal,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spouse: Option<PersonRef>,
    /// suggested, planned, not found, found or ignored.
    pub state: TaskState,
    /// The years still to search, narrowed by the searches noted.
    pub years: Option<Years>,
    /// Entries in the lead's log, this one included (`resume_research` with `person` gives them).
    pub entries: usize,
    /// The next search, from the last handoff.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub next: String,
}

impl Noted {
    fn of(lead: Lead) -> Self {
        let next =
            lead.log.iter().rev().find(|e| e.kind == LogKind::Handoff).map(|e| e.next.clone()).unwrap_or_default();
        Noted {
            person: lead.person,
            goal: lead.goal,
            spouse: lead.spouse,
            state: lead.state,
            years: lead.years,
            entries: lead.log.len(),
            next,
        }
    }
}

/// Entries of a lead's log given besides its clues when the whole tree's research is resumed.
const BRIEF_LOG: usize = 3;

/// A log cut for the tree's overview: its clues (they wait for another record), then its last
/// [`BRIEF_LOG`] other entries, in their order.
fn brief_log(log: &mut Vec<gedcom::leads::LogEntry>) {
    use gedcom::leads::LogKind::{Clue, Views};
    let others = log.iter().filter(|e| !matches!(e.kind, Clue | Views)).count();
    let mut skip = others.saturating_sub(BRIEF_LOG);
    // The views GEDRoots noted: only the last register's.
    let last_views = log.iter().rposition(|e| e.kind == Views);
    let mut i = 0;
    log.retain(|e| {
        let at = i;
        i += 1;
        match e.kind {
            Clue => true,
            Views => Some(at) == last_views,
            _ if skip == 0 => true,
            _ => {
                skip -= 1;
                false
            }
        }
    });
}

/// Longest `resume_research` answer, in characters (about 15,000 tokens): past it, clients cut
/// the answer or refuse it.
const RESUME_BUDGET: usize = 60_000;

/// Fits the answer in [`RESUME_BUDGET`]: the logs briefed first, then the last leads left out.
fn fit(r: &mut Resume) {
    let size = |r: &Resume| serde_json::to_string(r).map(|s| s.len()).unwrap_or(0);
    if size(r) <= RESUME_BUDGET {
        return;
    }
    for l in r.in_progress.iter_mut().chain(r.other_leads.iter_mut()) {
        brief_log(&mut l.log);
    }
    while size(r) > RESUME_BUDGET {
        if r.other_leads.pop().is_none() && r.in_progress.pop().is_none() {
            break;
        }
        r.left_out += 1;
    }
}

#[cfg(test)]
mod brief_log_tests {
    use gedcom::leads::{LogEntry, LogKind};

    #[test]
    fn keeps_clues_and_the_last_entries() {
        let e = |kind, text: &str| LogEntry { kind, text: text.into(), ..Default::default() };
        let mut log = vec![
            e(LogKind::Search, "s1"),
            e(LogKind::Clue, "c1"),
            e(LogKind::Search, "s2"),
            e(LogKind::Search, "s3"),
            e(LogKind::Search, "s4"),
            e(LogKind::Handoff, "h1"),
        ];
        super::brief_log(&mut log);
        let kept: Vec<&str> = log.iter().map(|e| e.text.as_str()).collect();
        assert_eq!(kept, ["c1", "s3", "s4", "h1"]);
    }

    #[test]
    fn a_resume_fits_its_budget() {
        let g =
            gedcom::Gedcom::parse("0 HEAD\n1 GEDC\n2 VERS 7.0\n0 @I1@ INDI\n1 NAME Jean /BLANC/\n0 TRLR\n").unwrap();
        let entry = LogEntry { kind: LogKind::Search, text: "x".repeat(500), ..Default::default() };
        let mut lead = gedcom::leads::closed_lead(&g, "I1", gedcom::leads::Goal::Birth, None);
        lead.log = vec![entry; 40];
        let mut r = super::Resume {
            language: String::new(),
            in_progress: vec![lead.clone(); 20],
            in_progress_total: 20,
            other_leads: vec![lead; 20],
            other_total: 20,
            changes_requested: vec![],
            waiting: vec![],
            decided: vec![],
            left_out: 0,
        };
        super::fit(&mut r);
        assert!(serde_json::to_string(&r).unwrap().len() <= super::RESUME_BUDGET);
        assert!(r.in_progress.iter().all(|l| l.log.len() == 3));
        assert_eq!(r.in_progress.len() + r.other_leads.len() + r.left_out, 40);
    }

    #[test]
    fn keeps_the_last_views_only() {
        let e = |kind, text: &str| LogEntry { kind, text: text.into(), ..Default::default() };
        let mut log = vec![e(LogKind::Views, "v1"), e(LogKind::Search, "s1"), e(LogKind::Views, "v2")];
        super::brief_log(&mut log);
        let kept: Vec<&str> = log.iter().map(|e| e.text.as_str()).collect();
        assert_eq!(kept, ["s1", "v2"]);
    }
}

/// A lead's owner: the person, or the family for a marriage.
fn owner(
    g: &gedcom::Gedcom,
    person: &str,
    goal: Goal,
    spouse: Option<&str>,
) -> Result<(String, Option<String>), String> {
    let ind = g.individual(person).ok_or_else(|| format!("no person with id {person}"))?;
    if goal != Goal::Marriage {
        return Ok((person.to_string(), None));
    }
    let fams: Vec<&str> = ind
        .fams()
        .into_iter()
        .filter(|f| {
            spouse.is_none_or(|s| g.family(f).is_some_and(|fam| fam.husband() == Some(s) || fam.wife() == Some(s)))
        })
        .collect();
    match fams.as_slice() {
        [f] => Ok((f.to_string(), Some(f.to_string()))),
        [] => Err("no union between these people".into()),
        _ => Err("this person has several unions: give the spouse".into()),
    }
}

/// The leads a proposed record answers (`owner|GOAL`): the birth, marriage or death of its
/// principals already in the tree.
fn leads_answered(g: &gedcom::Gedcom, p: &propose::ProposeParams) -> Vec<String> {
    let goal = match p.event.trim().to_uppercase().as_str() {
        "BIRT" | "BAPM" | "CHR" => Goal::Birth,
        "MARR" => Goal::Marriage,
        "DEAT" | "BURI" | "CREM" => Goal::Death,
        _ => return Vec::new(),
    };
    let principals: Vec<String> = p
        .people
        .iter()
        .filter(|x| x.role.trim().eq_ignore_ascii_case("principal"))
        .filter_map(|x| x.id.as_deref().map(clean_id).map(str::to_string))
        .filter(|x| g.individual(x).is_some())
        .collect();
    let key = |owner: &str| format!("{owner}|{}", goal.tag());
    match goal {
        Goal::Marriage => match principals.as_slice() {
            [a, b, ..] => owner(g, a, goal, Some(b)).map(|(o, _)| vec![key(&o)]).unwrap_or_default(),
            [a] => owner(g, a, goal, None).map(|(o, _)| vec![key(&o)]).unwrap_or_default(),
            [] => Vec::new(),
        },
        _ => principals.iter().map(|x| key(x)).collect(),
    }
}

fn clean_id(id: &str) -> &str {
    id.trim().trim_matches('@')
}

/// One gazetteer request at a time, at most one per [`crate::gazetteer::PAUSE`], whatever the
/// agent asks: places are located one by one, never in bulk.
fn pace() {
    static LAST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(t) = *last {
        let wait = crate::gazetteer::PAUSE.saturating_sub(t.elapsed());
        std::thread::sleep(wait);
    }
    *last = Some(std::time::Instant::now());
}

/// A person's id in the tree. A temporary id (`new-3`) of a saved proposal becomes the id the
/// person got; one of a waiting proposal says so, since the person is not in the tree yet.
fn person_id(s: &Snapshot, id: &str) -> Result<String, String> {
    let x = clean_id(id);
    if !super::propose::is_temp(x) {
        return Ok(x.to_string());
    }
    if let Some(real) = s.queue.saved.get(x) {
        return Ok(real.clone());
    }
    match s.queue.waiting.iter().find(|w| w.temps.iter().flatten().any(|t| t == x)) {
        Some(w) => Err(format!(
            "{x} is a new person of proposal {}, still waiting for review: they are not in the tree yet. Once the user saves it, `news` gives their id (and {x} keeps working)",
            w.id
        )),
        None => Err(format!("no person with id {x}")),
    }
}

/// [`person_id`] of an optional id.
fn person_opt(s: &Snapshot, id: Option<&str>) -> Result<Option<String>, String> {
    id.map(|x| person_id(s, x)).transpose()
}

/// The people of a waiting record, with the temporary id of those it creates.
fn proposal_people(w: &propose::Waiting) -> Vec<ProposalPerson> {
    let vital_record = &w.proposal.vital_record;
    vital_record
        .participants
        .iter()
        .enumerate()
        .map(|(i, x)| {
            let (identity, id) = match &x.choice {
                gedcom::PersonChoice::Link(id) => ("link", Some(id.clone())),
                gedcom::PersonChoice::Create => ("create", w.temps.get(i).cloned().flatten()),
                gedcom::PersonChoice::Mention => ("mention", None),
            };
            ProposalPerson {
                role: vital_record.role_label(i).into_owned(),
                name: x.display_name(),
                identity: identity.into(),
                id,
            }
        })
        .collect()
}

/// A tool's answer, with what the user decided about the proposals since the agent's last call.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Answer<T> {
    #[serde(flatten)]
    pub result: T,
    /// What the user did with your proposals since your last call: saved (with the ids the new
    /// people now have in the tree: link those), rejected (with the reason in `note`),
    /// `changes_requested` (what to change in `note`: correct it now, proposing it again with
    /// `replaces`), opened in record entry. Only present when something happened.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub news: Vec<Decision>,
}

/// Error returned to the agent (tool result marked as an error, which it can read and correct).
type Res<T> = Result<Json<Answer<T>>, String>;

/// Most news given at once (a new session gets the latest ones).
const NEWS: usize = 20;

/// The decisions of `all` about `agent`'s proposals in the tree `key` that it has not been told
/// yet (at most [`NEWS`]), now marked as told.
fn news(told: &Told, key: &str, agent: &str, all: &[Decision]) -> Vec<Decision> {
    let from = {
        let mut told = told.lock().unwrap_or_else(|e| e.into_inner());
        told.insert((key.to_string(), agent.to_string()), all.len()).unwrap_or(0).min(all.len())
    };
    let mine: Vec<Decision> = all[from..].iter().filter(|d| d.agent == agent).cloned().collect();
    mine[mine.len().saturating_sub(NEWS)..].to_vec()
}

#[tool_router]
impl GedrootsMcp {
    pub fn new(bridge: async_channel::Sender<Ask>, told: Told) -> Self {
        Self { bridge, told, agent: Default::default(), ui: Default::default(), prompt_router: Self::prompt_router() }
    }

    /// Tells the window what the agent is doing, for its Research page; never waits.
    fn report(&self, tree: Option<&str>, doing: super::Doing) {
        let activity = super::Activity { agent: self.agent_name(), doing };
        let _ = self.bridge.try_send(Ask { tree: tree.map(str::to_string), request: Request::Activity(activity) });
    }

    /// The session's agent, as it named itself, written with what it notes and proposes.
    fn agent_name(&self) -> String {
        let name = self.agent.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if name.trim().is_empty() { UNKNOWN_AGENT.to_string() } else { name }
    }

    /// The answer, with the decisions about this agent's proposals it has not been told yet.
    fn answer<T>(&self, s: &Snapshot, result: T) -> Res<T> {
        let news = news(&self.told, &s.key, &self.agent_name(), &s.queue.decided);
        Ok(Json(Answer { result, news }))
    }

    /// Takes who sends this request from the request itself: its client and whether it draws
    /// cards.
    fn identify(&self, context: &rmcp::service::RequestContext<rmcp::RoleServer>) {
        if let Some(info) = context.client_info() {
            let name = info.title.as_deref().filter(|t| !t.is_empty()).unwrap_or(&info.name);
            super::note_client(name);
            *self.agent.lock().unwrap_or_else(|e| e.into_inner()) = name.to_string();
        }
        if let Some(caps) = context.client_capabilities() {
            self.ui.store(apps::supported(&caps), std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// Sends `request` to the window of `tree` (the one in front by default).
    async fn send(&self, tree: Option<&str>, request: Request) -> Result<(), async_channel::SendError<Ask>> {
        self.bridge.send(Ask { tree: tree.map(str::to_string), request }).await
    }

    async fn snapshot(&self, tree: Option<&str>) -> Result<Snapshot, String> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.send(tree, Request::Snapshot(tx)).await.map_err(|_| "GEDRoots is closing".to_string())?;
        rx.await.ok().flatten().ok_or_else(|| super::no_tree(tree))
    }

    /// Applies a change to the research log in the app.
    async fn edit(&self, tree: Option<&str>, apply: super::Apply, message: String) -> Result<(), String> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.send(tree, Request::Edit(super::Edit { apply, message }, tx))
            .await
            .map_err(|_| "GEDRoots is closing".to_string())?;
        rx.await.map_err(|_| "GEDRoots is closing".to_string())?
    }

    /// The trees open in GEDRoots, the one in front first.
    async fn trees(&self) -> Result<Vec<TreeInfo>, String> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.send(None, Request::Trees(tx)).await.map_err(|_| "GEDRoots is closing".to_string())?;
        let trees = rx.await.map_err(|_| "GEDRoots is closing".to_string())?;
        Ok(trees
            .into_iter()
            .map(|t| TreeInfo {
                name: t.name,
                file: t.file,
                id: t.id,
                people: t.people,
                families: t.families,
                sources: t.sources,
                media: t.media,
                root: t.root,
                in_front: t.in_front,
            })
            .collect())
    }

    #[tool(
        name = "file_context",
        description = "Start every session with it. `trees`: the trees open in GEDRoots, one per window, the one in front first, with their size and root person; every tool works on the tree in front unless given `tree` (when the user names another one). Then how that file is written, to write new records the same way: the description the user wrote for the file (their conventions, word for word), its language and place format, the events, custom event types and occupations in use with their counts, where media are filed and named, and the latest sources, people, families, media and repositories changed, as raw GEDCOM. Follow what you see: source titles, registers, one source per record or per register, name forms, event types.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn file_context(&self, Parameters(p): Parameters<ContextParams>) -> Res<Context> {
        let tree = p.tree.clone();
        let trees = self.trees().await?;
        let s = self.snapshot(tree.as_deref()).await?;
        let file = s.ged.file_context(p.examples.unwrap_or(5).min(20));
        self.answer(&s, Context { trees, file })
    }

    #[tool(
        name = "search_people",
        description = "Finds people in the tree. With `query`: by name, given name or place, with spelling variants found by sound and the advanced search keywords. With `record`, before proposing a record: give its event and date and everyone it names with their role, and the id of those already identified so that their relatives rank first; for each person without id, the candidates of the tree with the reason. Check `likely` candidates with person_sheet: `propose_record` refuses to create someone who resembles them unless they are linked or listed in `not`. An empty result is not proof that someone is absent: try other spellings.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn search(&self, Parameters(p): Parameters<SearchParams>) -> Res<Found> {
        let tree = p.tree.clone();
        let s = self.snapshot(tree.as_deref()).await?;
        let Some(a) = &p.record else {
            let query = p.query.as_deref().unwrap_or_default();
            let people = s.ged.search_people(query, p.limit.unwrap_or(50).min(500));
            return self.answer(&s, Found { people: Some(people), matches: None });
        };
        self.report(tree.as_deref(), super::Doing::MatchesPeople);
        let vital_record = propose::match_vital_record(a)?;
        let matches = vital_record
            .participants
            .iter()
            .enumerate()
            .filter(|(_, x)| !matches!(x.choice, gedcom::PersonChoice::Link(_)))
            .map(|(i, x)| PersonMatches {
                index: i,
                role: vital_record.role_label(i).into_owned(),
                name: x.display_name(),
                candidates: vital_record
                    .suggestions(&s.ged, i)
                    .into_iter()
                    .map(|c| Candidate {
                        person: s.ged.person_ref(&c.xref),
                        reason: c.reason,
                        likely: c.score >= gedcom::proposal::PLAUSIBLE_MATCH,
                    })
                    .collect(),
            })
            .collect();
        self.answer(&s, Found { people: None, matches: Some(matches) })
    }

    #[tool(
        name = "person_sheet",
        description = "A person's sheet: events (date, place, street address, age, cause, cited sources with their reference, media, witnesses and other associates, notes), parents (and `pedigree` when not by birth), unions and children, the person's own notes and media, Sosa number.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn person(&self, Parameters(p): Parameters<PersonParams>) -> Res<PersonSheet> {
        let tree = p.tree.clone();
        let s = self.snapshot(tree.as_deref()).await?;
        let id = &person_id(&s, &p.id)?;
        self.report(tree.as_deref(), super::Doing::ReadsPerson(id.clone()));
        if s.ged.individual(id).is_none() {
            return Err(format!("no person with id {id}"));
        }
        let sheet = s.ged.person_sheet(id).ok_or_else(|| format!("no person with id {id}"))?;
        self.answer(&s, sheet)
    }

    #[tool(
        name = "resume_research",
        description = "Where the research stands, as GEDRoots' file keeps it for every agent: start every session with it, so that you carry on from where you, another agent or the user stopped, without searching anything twice. `in_progress`: the leads being worked on (at most `limit`), each with its clues and the last entries of its log (registers searched and what they gave, the views of each register opened in the Archives window (`views`), clues with what speaks for and against, the last handoff and its `next` search); `person` gives a lead's whole log. `other_leads`: records still to find for the people of `focus` (births, marriages and deaths missing or without a source, parents at the end of a line), each with the estimated years and why, the places to search first, where to look (kinds of registers for that country and period, with the registers of that place the file already cites, their archive and call number). `changes_requested`: proposals the user sent back with what to change (`note`): correct them first, proposing each again with `replaces`. `waiting`: your proposals and other agents' waiting for the user, with the temporary ids of the people they create. `decided`: what became of the others (saved, rejected with the user's reason, opened in record entry, withdrawn, replaced). With `person`: everything about that person instead.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn resume_research(&self, Parameters(p): Parameters<ResumeParams>) -> Res<Resume> {
        let tree = p.tree.clone();
        let s = self.snapshot(tree.as_deref()).await?;
        let g = &s.ged;
        let year = current_year();
        let limit = p.limit.unwrap_or(20).min(200);
        let person = person_opt(&s, p.person.as_deref())?;
        self.report(tree.as_deref(), super::Doing::Resume(person.clone()));
        let mut in_progress = g.leads_in_progress(year);
        let in_progress_total = if person.is_some() { 0 } else { in_progress.len() };
        let same = |a: &Lead, b: &Lead| a.goal == b.goal && a.owner() == b.owner();
        let (other, proposals) = match &person {
            Some(x) => {
                owner(g, x, Goal::Birth, None)?;
                let of = |l: &Lead| &l.person.id == x || l.spouse.as_ref().is_some_and(|sp| &sp.id == x);
                in_progress.retain(of);
                // The leads already closed keep their log.
                let mut all = g.leads_of(x, year);
                for t in g.research_tasks(x) {
                    if !all.iter().any(|l| l.goal == t.goal && l.family_id.is_none()) {
                        let mut l = gedcom::leads::closed_lead(g, x, t.goal, None);
                        (l.state, l.note, l.log) = (t.state, t.note, t.log);
                        all.push(l);
                    }
                }
                let mut about: Vec<String> = vec![x.clone()];
                about.extend(g.individual(x).map(|i| i.fams()).unwrap_or_default().into_iter().map(str::to_string));
                let proposals: Vec<_> =
                    g.agent_proposals().into_iter().filter(|pr| pr.about.iter().any(|a| about.contains(a))).collect();
                (all, proposals)
            }
            None => {
                let focus =
                    p.focus.as_deref().map(str::trim).filter(|f| !f.is_empty()).unwrap_or(gedcom::leads::DEFAULT_FOCUS);
                let leads = if focus.contains("sosa") && g.root().is_none() {
                    Vec::new()
                } else {
                    g.research_leads(focus, year)
                        .into_iter()
                        .filter(|l| matches!(l.state, TaskState::Suggested | TaskState::NotFound))
                        .collect()
                };
                in_progress.truncate(limit);
                for l in &mut in_progress {
                    brief_log(&mut l.log);
                }
                (leads, g.agent_proposals())
            }
        };
        let mut other: Vec<Lead> = other.into_iter().filter(|l| !in_progress.iter().any(|i| same(i, l))).collect();
        let other_total = other.len();
        other.truncate(limit);
        if person.is_none() {
            for l in &mut other {
                brief_log(&mut l.log);
            }
        }
        let waiting = proposals
            .iter()
            .filter(|pr| pr.outcome == Outcome::Waiting)
            .map(|pr| {
                let vital_record = s.queue.waiting.iter().find(|w| w.id == pr.id);
                WaitingProposal {
                    id: pr.id.clone(),
                    kind: pr.kind,
                    title: pr.title.clone(),
                    agent: pr.agent.clone(),
                    date: format!("{} {}", pr.date, pr.time).trim().to_string(),
                    people: vital_record.map(proposal_people).unwrap_or_default(),
                    will_write: vital_record.map(|w| propose::effects(&w.proposal, g)).unwrap_or_default(),
                }
            })
            .collect();
        let decided_proposal = |pr: &gedcom::agent_proposals::StoredProposal| DecidedProposal {
            id: pr.id.clone(),
            kind: pr.kind,
            title: pr.title.clone(),
            agent: pr.agent.clone(),
            date: format!("{} {}", pr.date, pr.time).trim().to_string(),
            outcome: pr.outcome,
            note: pr.note.clone(),
            about: pr.about.iter().filter(|a| g.individual(a).is_some()).map(|a| g.person_ref(a)).collect(),
        };
        let sent_back = g.agent_changes_requested();
        let awaits = |pr: &gedcom::agent_proposals::StoredProposal| sent_back.iter().any(|b| b.id == pr.id);
        let changes_requested = proposals.iter().filter(|pr| awaits(pr)).map(decided_proposal).collect();
        let decided = proposals
            .iter()
            .rev()
            .filter(|pr| pr.outcome != Outcome::Waiting && !awaits(pr))
            .take(30)
            .map(decided_proposal)
            .collect();
        let mut resume = Resume {
            language: g.header.child_val("LANG").unwrap_or("").trim().to_string(),
            in_progress,
            in_progress_total,
            other_leads: other,
            other_total,
            changes_requested,
            waiting,
            decided,
            left_out: 0,
        };
        fit(&mut resume);
        self.answer(&s, resume)
    }

    #[tool(
        name = "note_research",
        description = "Writes in the research log of a lead, which GEDRoots keeps in the file for the user and every agent (shown in its Research page; written at once, with an undo point; the tree's data is not changed). `plan`: a lead you are about to search, with why in `text`. `search`: every register, index or database you looked at, whatever its result (`found`, `nothing`, `partial` for a mention or an index entry without the record), with the years, place and viewer page: the next search, yours or anyone's, starts from there and the estimated years narrow. `clue`: a record that may be the one but that you cannot tie to the person (an age that contradicts the tree, two people of the same name): give its viewer page and what speaks `for` and `against`; it waits here until another record settles it, and is never written to the tree. `handoff`: before you stop, where the lead stands and the `next` search to make, so that another agent carries on without asking. A record found is still proposed with `propose_record`. An entry that was wrong (a misread name, a search noted on the wrong lead): `corrects` with the start of its text replaces it, or removes it with an empty `text`. Write in the tree's language (`language` in resume_research), like the rest of the file, whatever language the archive or the conversation is in; names, places and quotes from a record keep their spelling. Returns where the lead stands now (its state, the years left to search), without its log.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn note_research(&self, Parameters(p): Parameters<NoteParams>) -> Res<Noted> {
        let tree = p.tree.clone();
        let s = self.snapshot(tree.as_deref()).await?;
        let year = current_year();
        let x = person_id(&s, &p.person)?;
        let spouse = person_opt(&s, p.spouse.as_deref())?;
        let (own, family) = owner(&s.ged, &x, p.goal, spouse.as_deref())?;
        let text = p.text.trim().to_string();
        let corrects = p.corrects.as_deref().map(str::trim).filter(|c| !c.is_empty()).map(str::to_string);
        if corrects.is_some() && p.kind == NoteKind::Plan {
            return Err("a plan replaces no entry: correct a search, a clue or a handoff".into());
        }
        if text.is_empty() && corrects.is_none() {
            return Err(match p.kind {
                NoteKind::Plan => "give the reason of this lead in `text`",
                NoteKind::Search => "say in `text` what you searched (register, place, years, names)",
                NoteKind::Clue => "describe the record in `text`",
                NoteKind::Handoff => "say in `text` where the lead stands",
            }
            .into());
        }
        let goal = p.goal;
        let lead_owner = own.clone();
        let (apply, message): (super::Apply, String) = match p.kind {
            NoteKind::Plan => {
                let lead = s.ged.lead(&x, goal, family.as_deref(), year)?;
                if lead.state == TaskState::Ignored {
                    return Err("the user chose to ignore this lead".into());
                }
                let own = lead.owner().to_string();
                (
                    Box::new(move |g| match g.set_research_state(&own, goal, TaskState::Planned, &text) {
                        true => Ok(()),
                        false => Err("could not plan this lead".into()),
                    }),
                    crate::tn!("agent.planned", 1).into_owned(),
                )
            }
            kind => {
                let result = match (kind, p.result) {
                    (NoteKind::Search, None) => {
                        return Err("give the search's `result`: found, nothing or partial".into());
                    }
                    (_, r) => r,
                };
                let years = match (p.from_year, p.to_year) {
                    (Some(a), Some(b)) => Some(Years::new(a, b)),
                    (Some(a), None) | (None, Some(a)) => Some(Years::new(a, a)),
                    (None, None) => None,
                };
                let entry = NewEntry {
                    kind: match kind {
                        NoteKind::Clue => LogKind::Clue,
                        NoteKind::Handoff => LogKind::Handoff,
                        _ => LogKind::Search,
                    },
                    text: text.clone(),
                    result,
                    years,
                    place: p.place.unwrap_or_default(),
                    url: p.url.unwrap_or_default(),
                    note: p.note.unwrap_or_default(),
                    evidence_for: p.evidence_for.unwrap_or_default(),
                    against: p.against.unwrap_or_default(),
                    next: p.next.unwrap_or_default(),
                    agent: self.agent_name(),
                };
                let finished = p.finished.unwrap_or(false);
                if let Some(start) = corrects {
                    let removed = text.is_empty();
                    let message = match removed {
                        true => crate::t!("agent.removed_entry", what = start),
                        false => crate::t!("agent.corrected_entry", what = text),
                    };
                    (
                        Box::new(move |g| g.correct_research(&own, goal, &start, (!removed).then_some(&entry))),
                        message.into_owned(),
                    )
                } else {
                    (
                        Box::new(move |g| match g.log_research(&own, goal, &entry, finished) {
                            true => Ok(()),
                            false => Err("could not note this".into()),
                        }),
                        match kind {
                            NoteKind::Clue => crate::t!("agent.clue", what = text),
                            NoteKind::Handoff => crate::t!("agent.handoff", what = text),
                            _ => crate::t!("agent.logged", what = text),
                        }
                        .into_owned(),
                    )
                }
            }
        };
        self.edit(tree.as_deref(), apply, message).await?;
        let kind = match p.kind {
            NoteKind::Plan => super::NoteKind::Plan,
            NoteKind::Search => super::NoteKind::Search,
            NoteKind::Clue => super::NoteKind::Clue,
            NoteKind::Handoff => super::NoteKind::Handoff,
        };
        self.report(
            tree.as_deref(),
            super::Doing::Notes { lead: format!("{lead_owner}|{}", goal.tag()), kind, text: p.text.trim().to_string() },
        );
        let s = self.snapshot(tree.as_deref()).await?;
        let lead = match s.ged.lead(&x, goal, family.as_deref(), year) {
            Ok(lead) => lead,
            // The record is already cited: the lead is closed, its log stays.
            Err(_) => {
                let mut lead = gedcom::leads::closed_lead(&s.ged, &x, goal, family.as_deref());
                if let Some(t) = s.ged.research_task(lead.owner(), goal) {
                    (lead.state, lead.note, lead.log) = (t.state, t.note, t.log);
                }
                lead
            }
        };
        self.answer(&s, Noted::of(lead))
    }

    #[tool(
        name = "quality_issues",
        description = "The Data Quality issues of the tree, as GEDRoots' Quality page lists them: inconsistent dates and ages, family links, GEDCOM structure, empty or unused items, media, places, events without a source, files to attach, places without coordinates. Each issue has its record, what is involved, whether the Quality page fixes it in one click, and whether the user can hide it. Filter by category, kind or record; `categories` counts every category.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn quality(&self, Parameters(p): Parameters<QualityParams>) -> Res<QualityReport> {
        let tree = p.tree.clone();
        self.report(tree.as_deref(), super::Doing::ReadsQuality);
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.send(tree.as_deref(), Request::Quality(tx)).await.map_err(|_| "GEDRoots is closing".to_string())?;
        let (s, issues) = rx.await.ok().flatten().ok_or_else(|| "no file is open in GEDRoots".to_string())?;
        let trim = |v: Option<String>| v.map(|v| v.trim().trim_matches('@').to_string()).filter(|v| !v.is_empty());
        let filter = QualityFilter {
            category: trim(p.category),
            code: trim(p.code),
            record: trim(p.record),
            include_hidden: p.include_hidden.unwrap_or(false),
        };
        let limit = p.limit.unwrap_or(100).min(500);
        let report = s.ged.quality_report(&issues, &filter, p.offset.unwrap_or(0), limit)?;
        self.answer(&s, report)
    }

    #[tool(
        name = "search_sources",
        description = "Searches the tree's sources (with their register, repository and number of records) and repositories. Use it before proposing a record, to cite an existing source or repository; when the archive is not among the repositories, propose_record creates it with the new source (`source.repository`).",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn sources(&self, Parameters(p): Parameters<SourceSearch>) -> Res<Sources> {
        let tree = p.tree.clone();
        self.report(tree.as_deref(), super::Doing::SearchesSources(p.query.trim().to_string()));
        let s = self.snapshot(tree.as_deref()).await?;
        let g = &s.ged;
        let words: Vec<String> = p.query.split_whitespace().map(str::to_lowercase).collect();
        let matches = |text: &str| {
            let t = text.to_lowercase();
            words.iter().all(|w| t.contains(w.as_str()))
        };
        let repo = |x: &str| {
            g.get(x)
                .filter(|n| n.tag == "REPO")
                .map(|n| RepositoryRef { id: x.to_string(), name: n.child_val("NAME").unwrap_or_default().to_string() })
        };
        let limit = p.limit.unwrap_or(30).min(200);
        let sources = g
            .records_of(RecordKind::Source)
            .filter_map(|n| {
                let src = gedcom::Source::new(n);
                let repository = src.repository().and_then(repo);
                let text = format!(
                    "{} {} {} {}",
                    src.title(),
                    src.publication().unwrap_or_default(),
                    src.call_number().unwrap_or_default(),
                    repository.as_ref().map(|r| r.name.as_str()).unwrap_or_default()
                );
                matches(&text).then(|| SourceRef {
                    id: src.xref().to_string(),
                    title: src.title(),
                    register: src.publication().unwrap_or_default(),
                    call_number: src.call_number().unwrap_or_default().to_string(),
                    records: g.vital_records(src.xref()).len(),
                    repository,
                })
            })
            .take(limit)
            .collect();
        let repositories = g
            .records_of(RecordKind::Repository)
            .filter_map(|n| repo(n.xref.as_deref()?))
            .filter(|r| matches(&r.name))
            .take(limit)
            .collect();
        self.answer(&s, Sources { sources, repositories })
    }

    #[tool(
        name = "locate_place",
        description = "Finds where a place is, one place at a time, before proposing it or to locate and complete a place of the tree: the tree's places of that name, the located places of the people's events and of their relatives' (closest in time first), and the gazetteer's candidates (OpenStreetMap) in the tree's place format, the best fit first, each with its `fit` (likely, possible, unlikely) and `why`: distance to the family's events, the jurisdictions you name (\"Saint-Martin, Manche\"), its level (a département is not a municipality), its country. Homonyms are common (Saint-Martin, Neukirchen): weigh `why` against the record (the parish or département it names, where the people lived), not merely the first. For a new place, give the chosen candidate's `place` as is in `propose_record` (`place`, a fact's `place`, a residence) and, in `locations`, its coordinates, `osm` and the `reason` of your choice; never write a new place by hand in another format. For a place of the tree without coordinates or incomplete (`follows_format` false, `completed`), propose_change `set_coordinates` then `rename_place` to the completed name. When no candidate fits, propose the place without a location, written in the tree's `format`.",
        annotations(read_only_hint = true, open_world_hint = true)
    )]
    async fn locate_place(&self, Parameters(p): Parameters<LocateParams>) -> Res<Located> {
        let s = self.snapshot(p.tree.as_deref()).await?;
        let query = p.place.trim().to_string();
        if query.is_empty() {
            return Err("give the `place` to locate".into());
        }
        self.report(p.tree.as_deref(), super::Doing::LocatesPlace(query.clone()));
        let g = &s.ged;
        let form = g.gazetteer_form();
        let in_tree: Vec<gedcom::Place> = g.places_named(&query).into_iter().take(10).collect();
        let people: Vec<String> = p.people.iter().filter_map(|x| person_id(&s, x).ok()).collect();
        let refs: Vec<&str> = people.iter().map(String::as_str).collect();
        let year = p.date.as_deref().and_then(|d| gedcom::Date::parse(d).year());
        let nearby = g.nearby_places(&refs, year, 15);
        if crate::gazetteer::offline() {
            return Err("place search is turned off on this computer (offline)".into());
        }
        let limit = p.limit.unwrap_or(8).clamp(1, 15);
        let near = gedcom::locate::center(&nearby);
        let q = query.clone();
        let found = tokio::task::spawn_blocking(move || {
            pace();
            crate::gazetteer::lookup(&q, limit, near)
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| {
            format!(
                "no gazetteer answered ({e}). They are public services that are sometimes down: try \
                 again in a few minutes. Meanwhile, the place can be proposed without coordinates; \
                 the user can locate it later from its page."
            )
        })?;
        let ranked = gedcom::locate::rank(found, &nearby, &form, &query);
        let best = ranked.first().filter(|r| r.fit == gedcom::locate::Fit::Likely);
        let in_tree = in_tree
            .into_iter()
            .map(|pl| {
                let completed =
                    best.map(|b| gedcom::gazetteer::complete(&pl.name, &b.candidate, &form)).filter(|c| *c != pl.name);
                TreePlace {
                    located: pl.coords().is_some(),
                    uses: pl.uses,
                    follows_format: gedcom::gazetteer::follows_form(&pl.name, &form),
                    completed,
                    place: pl.name,
                }
            })
            .collect();
        let candidates = ranked
            .into_iter()
            .map(|r| PlaceCandidate {
                fit: r.fit.as_str().to_string(),
                why: r.why,
                place: r.place,
                name: r.candidate.title(),
                context: r.candidate.context(),
                latitude: r.candidate.lat,
                longitude: r.candidate.lon,
                osm: r.candidate.exid.as_ref().and_then(|(id, ty)| {
                    let kind = ty.trim_end_matches('/').rsplit('/').next()?;
                    Some(format!("{kind}/{id}"))
                }),
                distance_km: r.nearest.map(|(km, _)| (km * 10.0).round() / 10.0),
                nearest: r.nearest.map(|(_, i)| gedcom::locate::describe(&nearby[i])),
            })
            .collect();
        let nearby = nearby
            .iter()
            .map(|n| NearbyPlace {
                event: gedcom::locate::describe(n),
                relation: n.relation.to_string(),
                latitude: n.latitude,
                longitude: n.longitude,
            })
            .collect();
        self.answer(&s, Located { in_tree, nearby, candidates, format: g.place_form() })
    }

    #[tool(
        name = "propose_record",
        description = "Proposes a record found in the archives (birth, marriage, death…), with its source, people and image. Nothing is written: the proposal waits in GEDRoots' review page, where the user compares it with the tree and saves it, rejects it or asks you for changes. Each person says who they are: identity link (in the tree, with id), create or mention; call search_people with the `record` first. Give every other fact the record states about a person in their `facts` (birth date in a baptism, marginal mention of a death, occupations, residences), each with its own date or none; the answer lists everything that will be written, the proposal's id (to correct it, propose it again with `replaces`) and the temporary id of each new person (link it to name the same person in another proposal: never create them twice). It is refused, with the reason, if it does not fit the tree (unknown source or person, a parent other than the tree's, a person to create who resembles someone of the tree, impossible date): fix it and propose again. Write facts in the tree's language and wording (an occupation the tree already has keeps the tree's text; only the transcription keeps the record's language and spelling); an occupation or residence at another date is another attestation, not a duplicate. Give the place as the tree names it (the municipality: a street, number or building goes in `address`, never in the place); a new place can carry its coordinates in `locations`, chosen with `locate_place`. A new source names its repository: an existing one (`repository_id`), or one to create (`repository`, when search_sources finds none). Give the date in GEDCOM format and the record's page in the archive's viewer (`url`, its permanent link such as an ark): it becomes the source's web link, never put it in `page` or `remarks` (an address found in `page` is moved there). `remarks` are about the record and stay with it in the tree; a message for the user reviewing the proposal (what to save first, a question) goes in `to_reviewer`, which is never written. Add the downloaded file (a PDF register needs pdf_page) when you have one: the image is kept too.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        ),
        meta = super::apps::card(super::apps::PROPOSAL_URI)
    )]
    async fn propose(&self, Parameters(p): Parameters<ProposeParams>) -> Res<Proposed> {
        let tree = p.tree.clone();
        let s = self.snapshot(tree.as_deref()).await?;
        self.report(tree.as_deref(), super::Doing::ProposesVitalRecord(leads_answered(&s.ged, &p)));
        let agent = self.agent_name();
        let (ged, queue) = (s.ged.clone(), s.queue.clone());
        let built = tokio::task::spawn_blocking(move || propose::build(&p, &ged, &queue, &agent))
            .await
            .map_err(|e| e.to_string())??;
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.send(tree.as_deref(), Request::Propose(Box::new(built.pending), tx))
            .await
            .map_err(|_| "GEDRoots is closing".to_string())?;
        let queued = rx.await.map_err(|_| "GEDRoots is closing".to_string())??;
        let new_people = queued
            .temps
            .iter()
            .zip(built.people)
            .filter_map(|(t, (role, name))| Some(NewPerson { id: t.clone()?, role, name }))
            .collect();
        self.answer(
            &s,
            Proposed {
                id: queued.id,
                status: "waiting for review".into(),
                waiting: queued.waiting,
                will_write: built.will_write,
                new_people,
                unlocated_places: built
                    .new_places
                    .into_iter()
                    .filter(|(_, located)| !located)
                    .map(|(p, _)| p)
                    .collect(),
            },
        )
    }

    #[tool(
        name = "withdraw_proposal",
        description = "Takes back a proposal still waiting in GEDRoots' review page (wrong record, wrong person…), or one the user asked you to change that you cannot correct (say why to the user). Nothing was written. To correct it instead, propose it again with `replaces`.",
        annotations(read_only_hint = false, destructive_hint = false, idempotent_hint = true, open_world_hint = false)
    )]
    async fn withdraw(&self, Parameters(p): Parameters<ProposalId>) -> Res<Withdrawn> {
        let tree = p.tree.clone();
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.send(tree.as_deref(), Request::Withdraw(p.id, tx)).await.map_err(|_| "GEDRoots is closing".to_string())?;
        let waiting = rx.await.map_err(|_| "GEDRoots is closing".to_string())??;
        let s = self.snapshot(tree.as_deref()).await?;
        self.answer(&s, Withdrawn { waiting })
    }

    #[tool(
        name = "propose_change",
        description = "Proposes typed edits of the tree: a correction you read in a document (a name misread in an earlier proposal or wrong in the tree, a date, a place, a family link, a note, a media), a change for a Data Quality issue (`quality_issues`), or a merge. Nothing is written: it waits in GEDRoots' review page, where the user saves it, rejects it or asks you for changes. `edits` lists the changes, of any kind, on any record; their fields are in the schema. With `issue`, the answer says whether it `resolves` it; `apply_fix` applies the Quality page's own fix (`automatic_fix`), `hide_issue` keeps an issue that is right (a marriage really celebrated very young) with the reason, never only to clear the list. `merge_people` and `merge_places` make two records one (read both first; `choices` gives whose value is right for each fact or level that differs); the user reviews them in the merge window. A note comments on facts already in the tree; a research lead goes to `note_research`, and a note of the tree that is a lead or a thing to check moves there with `move_note_to_research`. To attach the image of a document, give the file you downloaded to `attach_media`: GEDRoots imports it like a record's image. Always give `reason` (what you read) and, without an issue, `evidence` (the source, the viewer page or a quote). GEDRoots applies it to a copy first: it is refused, with the reason, only when it cannot apply; the answer lists the issues it would create. To correct it while it waits, or when the user asks for changes, propose again with `replaces`.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn propose_change(&self, Parameters(p): Parameters<ChangeParams>) -> Res<ChangeProposed> {
        let tree = p.tree.clone();
        self.report(tree.as_deref(), super::Doing::ProposesChange);
        let s = self.snapshot(tree.as_deref()).await?;
        let ged = s.ged.clone();
        let mut req =
            tokio::task::spawn_blocking(move || change::to_request(&p, &ged)).await.map_err(|e| e.to_string())??;
        req.agent = self.agent_name();
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.send(tree.as_deref(), Request::ProposeChange(Box::new(req), tx))
            .await
            .map_err(|_| "GEDRoots is closing".to_string())?;
        let (id, waiting, resolves, new_issues) = rx.await.map_err(|_| "GEDRoots is closing".to_string())??;
        let s = self.snapshot(tree.as_deref()).await?;
        self.answer(&s, ChangeProposed { id, status: "waiting for review".into(), waiting, resolves, new_issues })
    }

    #[tool(
        name = "read_book",
        description = "The family books of the tree (without `book`), or the chapters of one: each chapter is a generation, with its people (id, name, years, number, how much of a record the book gives them, how many facts the tree knows) and what the book already has from you. Read it before `propose_chapter`. The book's dates, places, charts and index are computed by GEDRoots from the tree: you write the narrative, the context and the hypotheses, and choose where to place visualizations.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn read_book(&self, Parameters(p): Parameters<ReadBookParams>) -> Res<Books> {
        let s = self.snapshot(p.tree.as_deref()).await?;
        let books = book::read(&s.ged, p.book.as_deref())?;
        self.answer(&s, books)
    }

    #[tool(
        name = "propose_chapter",
        description = "Proposes what you wrote for one chapter of a family book (`read_book`): an introduction (`intro`) and the narratives of some of its people (`people`). Each block is `text` (the facts as a narrative, people named by id in braces, `{I12}`, checked to be in the tree), `context` (history that explains the facts: a war, a migration, a crisis, a law; `title` and at least one of `sources` required: search them, never cite from memory alone) or `hypothesis` (what the records do not say, such as why a family moved; the `basis` it rests on required, with what would check it), or `visualization` (a chart GEDRoots draws from the tree when it typesets the book, `read_visualization`: `visualization` required, with `person`, `line` and `generations` when it is not about the book's people, and an optional comment in `text`; choose the ones that tell the chapter's story, such as the migrations a generation made, and read them with `read_visualization` first; one about the book's own people is then shown there instead of in the book's opening pages or figures). Never present a hypothesis as a fact. Nothing is written: the chapter waits in GEDRoots' review page, where the user leaves out the context, hypotheses and visualizations they do not want, then saves it into the book. A new proposal for the same chapter takes the place of the waiting one. Write in the book's `language` (`read_book`). Work one chapter at a time.",
        annotations(read_only_hint = false, destructive_hint = false, idempotent_hint = true, open_world_hint = false)
    )]
    async fn propose_chapter(&self, Parameters(p): Parameters<ProposeChapterParams>) -> Res<ChapterProposed> {
        let tree = p.tree.clone();
        self.report(tree.as_deref(), super::Doing::ProposesChapter);
        let s = self.snapshot(tree.as_deref()).await?;
        let mut req = book::to_request(&p, &s.ged)?;
        req.agent = self.agent_name();
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.send(tree.as_deref(), Request::ProposeChapter(Box::new(req), tx))
            .await
            .map_err(|_| "GEDRoots is closing".to_string())?;
        let (id, waiting) = rx.await.map_err(|_| "GEDRoots is closing".to_string())??;
        let s = self.snapshot(tree.as_deref()).await?;
        self.answer(&s, ChapterProposed { id, status: "waiting for review".into(), waiting })
    }

    #[tool(
        name = "read_visualization",
        description = "The visualizations GEDRoots draws from the tree. Without `visualization`: the list of them (fan chart coloured by origin, map of the birthplaces, migrations from one generation to the next, distances each generation moved, lifespans, ancestors found per generation, longevity, occupations, births, marriages and deaths by month), what each one shows and when it is worth placing in a family book. With one: its data for a person's ancestors or descendants (default: the root person's ancestors over 8 generations), as the table the app shows beside the drawing, with the legend of its colours and its caption. The figures are computed by GEDRoots: quote them rather than counting yourself.",
        annotations(read_only_hint = true, open_world_hint = false),
        meta = super::apps::card(super::apps::VIZ_URI)
    )]
    async fn read_visualization(&self, Parameters(p): Parameters<ReadVizParams>) -> Res<Visualizations> {
        let s = self.snapshot(p.tree.as_deref()).await?;
        if p.visualization.as_deref().is_none_or(|v| v.trim().is_empty()) {
            return self.answer(&s, Visualizations { visualizations: Some(visual::list()), visualization: None });
        }
        let v = visual::read(&s.ged, &p, current_year())?;
        self.answer(&s, Visualizations { visualizations: None, visualization: Some(v) })
    }

    #[tool(
        name = "proposal_card",
        description = "The card of a proposal in the chat: what saving it writes, or what became of it.",
        annotations(read_only_hint = true, open_world_hint = false),
        meta = super::apps::app_only()
    )]
    async fn proposal_card(
        &self,
        Parameters(p): Parameters<apps::ProposalCardParams>,
    ) -> Result<Json<apps::ProposalCard>, String> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.send(p.tree.as_deref(), Request::Card(p.id, tx)).await.map_err(|_| "GEDRoots is closing".to_string())?;
        let mut card = rx.await.map_err(|_| "GEDRoots is closing".to_string())??;
        if let Some(path) = card.image_path.take() {
            card.image = tokio::task::spawn_blocking(move || apps::thumbnail(&path)).await.ok().flatten();
        }
        Ok(Json(card))
    }

    #[tool(
        name = "visualization_card",
        description = "The card of a visualization in the chat: the drawing, in the host's theme, with its legend.",
        annotations(read_only_hint = true, open_world_hint = false),
        meta = super::apps::app_only()
    )]
    async fn visualization_card(
        &self,
        Parameters(p): Parameters<apps::VizCardParams>,
    ) -> Result<Json<apps::VizCard>, String> {
        let s = self.snapshot(p.viz.tree.as_deref()).await?;
        let palette = if p.dark { gedroots_viz::Palette::DARK } else { gedroots_viz::Palette::LIGHT };
        let ged = s.ged.clone();
        tokio::task::spawn_blocking(move || {
            let d = visual::draw(&ged, &p.viz, current_year(), &palette)?;
            let name = ged.individual(&d.person).map(|i| i.display_name()).unwrap_or_default();
            let whose = match d.line {
                gedroots_viz::Line::Ancestors => crate::t!("agent.card.ancestors", name = name.as_str()),
                gedroots_viz::Line::Descendants => crate::t!("agent.card.descendants", name = name.as_str()),
            };
            let meta = format!("{whose} · {}", crate::t!("agent.card.generations", n = d.generations));
            Ok(Json(apps::VizCard {
                title: d.kind.title(),
                meta,
                svg: d.figure.svg,
                caption: d.figure.caption,
                legend: d
                    .figure
                    .legend
                    .into_iter()
                    .map(|l| apps::LegendChip { label: l.label, color: l.color, count: l.count, unknown: l.unknown })
                    .collect(),
                open: crate::t!("agent.card.open").into_owned(),
            }))
        })
        .await
        .map_err(|e| e.to_string())?
    }

    #[tool(
        name = "open_in_gedroots",
        description = "A card's button: shows its proposal in To Review, or its visualization, in GEDRoots.",
        annotations(read_only_hint = true, open_world_hint = false),
        meta = super::apps::app_only()
    )]
    async fn open_in_gedroots(
        &self,
        Parameters(p): Parameters<apps::OpenParams>,
    ) -> Result<Json<apps::Opened>, String> {
        let show = match (p.proposal, p.visualization) {
            (Some(id), _) => apps::Show::Proposal(id),
            (None, Some(kind)) => apps::Show::Visualization {
                kind,
                person: p.person.map(|x| x.trim().trim_matches('@').to_string()).filter(|x| !x.is_empty()),
                line: Some(visual::parse_line(p.line.as_deref())?),
                generations: p.generations,
            },
            (None, None) => return Err("give `proposal` or `visualization`".into()),
        };
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.send(p.tree.as_deref(), Request::Show(show, tx)).await.map_err(|_| "GEDRoots is closing".to_string())?;
        rx.await.map_err(|_| "GEDRoots is closing".to_string())??;
        Ok(Json(apps::Opened { shown: true }))
    }

    #[tool(
        name = "browse",
        description = "Browses the archives in GEDRoots' Archives window, in tabs of your own that the user sees (marked ✦), with the user's session: reuse conditions already accepted, their sign-ins. Prefer it to any other browser for archive sites: it reads the viewers and gives the original images (`record_image`). Open a page with `url`, or a lead with `person` and `goal` (opens its where-to-look `link`, or `url`, in the lead's tab: GEDRoots notes each view you read there in the lead's log; for an event already sourced, the register its citation points to, to read the record again); then act in your `tab`: `click` (text or label of a link or button), `field` + `text` (+ `enter`), `back`, or nothing to read it again. Answers once the page has settled: address, title, archive and register, the text (8000 characters from `from`), links, buttons and fields. With `image`, the answer also shows the view: `glance` to skim views for the record you look for, `read` to read it (then no `record_image` is needed). One action at a time per tab: wait for the answer before the next; use several tabs for several registers. If the user took the tab over, wait for them. Never type a password or anything personal.",
        annotations(read_only_hint = false, destructive_hint = false, idempotent_hint = false, open_world_hint = true),
        output_schema = rmcp::handler::server::tool::schema_for_output::<BrowseAnswer>()
    )]
    async fn browse(&self, Parameters(p): Parameters<BrowseParams>) -> Result<rmcp::model::CallToolResult, String> {
        use crate::archives::agent::{Browse, LeadAsk};
        let (mut cited, mut cited_url) = (None::<String>, None::<String>);
        let lead = match (&p.person, p.goal) {
            (Some(person), Some(goal)) => {
                let s = self.snapshot(p.tree.as_deref()).await?;
                let x = person_id(&s, person)?;
                let spouse = person_opt(&s, p.spouse.as_deref())?;
                let (_, family) = owner(&s.ged, &x, goal, spouse.as_deref())?;
                let lead = match s.ged.lead(&x, goal, family.as_deref(), current_year()) {
                    Ok(lead) => lead,
                    // Already sourced: the agent comes to read the record again (to check a
                    // name, a date); open the register the citation points to.
                    Err(e) => {
                        let Some(c) = s.ged.cited_record(&x, goal, family.as_deref()) else { return Err(e) };
                        let lead = gedcom::leads::closed_lead(&s.ged, &x, goal, family.as_deref());
                        let at = match c.page.is_empty() {
                            true => String::new(),
                            false => format!(", at `{}`", c.page),
                        };
                        let what = format!(
                            "the {} of this person is already sourced: {} ({}){at}",
                            goal.name(),
                            c.source,
                            c.source_id
                        );
                        match c.link {
                            Some(url) => {
                                cited = Some(format!("{what}: opened the register it cites"));
                                cited_url = Some(url);
                            }
                            None if p.url.as_deref().is_some_and(|u| !u.trim().is_empty()) => {}
                            None => {
                                return Err(format!("{what}, with no web page: open the archive's site with `url`"));
                            }
                        }
                        lead
                    }
                };
                let url = match (&p.url, p.where_index) {
                    (Some(u), _) if !u.trim().is_empty() => u.trim().to_string(),
                    (_, _) if cited_url.is_some() => cited_url.take().unwrap_or_default(),
                    (_, where_index) => match where_index {
                        Some(n) => lead
                            .where_to_look
                            .get(n)
                            .ok_or_else(|| format!("the lead has {} where_to_look entries", lead.where_to_look.len()))?
                            .link
                            .as_ref()
                            .ok_or("this where_to_look entry has no `link`: open the archive's site with `url`")?
                            .url
                            .clone(),
                        None => lead
                            .where_to_look
                            .iter()
                            .find_map(|w| w.link.as_ref())
                            .ok_or(
                                "no where_to_look entry of this lead has a `link`: open the archive's site with `url`",
                            )?
                            .url
                            .clone(),
                    },
                };
                Some(LeadAsk {
                    url,
                    key: crate::workspace::lead_key(&lead),
                    title: crate::workspace::lead_title(&lead),
                    sosa: lead.sosa,
                })
            }
            (Some(_), None) | (None, Some(_)) => return Err("give a lead's `person` and `goal` together".into()),
            (None, None) => None,
        };
        if p.text.is_some() && p.field.is_none() {
            return Err("give the `field` to type `text` in".into());
        }
        let b = Browse {
            agent: self.agent_name(),
            tab: p.tab,
            url: if lead.is_some() { None } else { p.url.map(|u| u.trim().to_string()).filter(|u| !u.is_empty()) },
            lead,
            click: p.click,
            field: p.field,
            text: p.text,
            enter: p.enter.unwrap_or(false),
            back: p.back.unwrap_or(false),
            script: p.script.filter(|s| !s.trim().is_empty()),
            from: p.from.unwrap_or(0),
        };
        if let Some(u) = &b.url
            && !(u.starts_with("https://") || u.starts_with("http://"))
        {
            return Err("`url` must start with https:// or http://".into());
        }
        let (tx, rx) = tokio::sync::oneshot::channel();
        let tree = p.tree.clone();
        self.send(tree.as_deref(), Request::Browse(Box::new(b), tx))
            .await
            .map_err(|_| "GEDRoots is closing".to_string())?;
        let mut page = rx.await.map_err(|_| "the tab was closed".to_string())??;
        if let Some(c) = cited {
            page.done = Some(c);
        }
        // GEDRoots notes the view in the lead's log itself: the next search starts after it.
        if let Some(v) = page.viewed() {
            self.report(tree.as_deref(), super::Doing::Browses(Box::new(v)));
        }
        let mut answer = BrowseAnswer { page, image: None, image_failed: None };
        let mut jpeg = None;
        if let Some(size) = p.image {
            use crate::archives::agent::Shot;
            let shot = match size {
                ImageSize::Glance => Shot::GLANCE,
                ImageSize::Read => Shot::READ,
            };
            let (tx, rx) = tokio::sync::oneshot::channel();
            self.send(None, Request::RecordImage(self.agent_name(), Some(answer.page.tab.clone()), shot, tx))
                .await
                .map_err(|_| "GEDRoots is closing".to_string())?;
            match rx.await.map_err(|_| "the tab was closed".to_string())? {
                Ok(c) => {
                    answer.image = Some(ViewImage {
                        file: c.file,
                        source: c.source,
                        width: c.width,
                        height: c.height,
                        shown_width: c.shown_width,
                        shown_height: c.shown_height,
                    });
                    jpeg = Some(c.jpeg);
                }
                Err(e) => answer.image_failed = Some(e),
            }
        }
        let value = serde_json::to_value(&answer).map_err(|e| e.to_string())?;
        let mut result = rmcp::model::CallToolResult::structured(value);
        if let Some(jpeg) = jpeg {
            use base64::Engine;
            let image = base64::engine::general_purpose::STANDARD.encode(&jpeg);
            result.content.insert(0, rmcp::model::ContentBlock::image(image, "image/jpeg"));
        }
        Ok(result)
    }

    #[tool(
        name = "record_image",
        description = "The image of the record shown in your tab, as the user's Enter Record… takes it: the original at full size when the viewer has one (IIIF, image file), otherwise what the screen shows. You see it in the answer (shrunk to 1568 pixels): read it yourself. `region` [x, y, width, height] from 0 to 1 sends that part at full resolution (a margin, a signature). The answer says which view it took (`url`, `title`): check it is the record you mean. Its `file` goes as is to `propose_record`'s `file`, and its `url` to `url`. To skim or read the view you just browsed to, `browse` with `image` does it in the same call.",
        annotations(read_only_hint = true, open_world_hint = true)
    )]
    async fn record_image(
        &self,
        Parameters(p): Parameters<RecordImageParams>,
    ) -> Result<rmcp::model::CallToolResult, String> {
        use base64::Engine;
        let (tx, rx) = tokio::sync::oneshot::channel();
        let shot = crate::archives::agent::Shot { region: p.region, side: crate::archives::agent::MODEL_SIDE };
        self.send(None, Request::RecordImage(self.agent_name(), p.tab, shot, tx))
            .await
            .map_err(|_| "GEDRoots is closing".to_string())?;
        let c = rx.await.map_err(|_| "the tab was closed".to_string())??;
        let image = base64::engine::general_purpose::STANDARD.encode(&c.jpeg);
        let text = serde_json::to_string(&c).map_err(|e| e.to_string())?;
        Ok(rmcp::model::CallToolResult::success(vec![
            rmcp::model::ContentBlock::image(image, "image/jpeg"),
            rmcp::model::ContentBlock::text(text),
        ]))
    }

    #[tool(
        name = "hand_over",
        description = "Hands your tab to the user when the site asks what only they may do: a captcha or an anti-bot check, a sign-in, an account, terms GEDRoots did not accept. The tab comes to the front with your `reason` (in the tree's language) and GEDRoots' icon asks for the user's attention. Answers `done` when the user has finished, or `waiting` after 90 seconds: then call it again. Never try to get past these yourself, nor in another browser.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn hand_over(
        &self,
        Parameters(p): Parameters<HandOverParams>,
    ) -> Result<Json<crate::archives::agent::HandedOver>, String> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.send(None, Request::HandOver(self.agent_name(), p.tab, p.reason, tx))
            .await
            .map_err(|_| "GEDRoots is closing".to_string())?;
        Ok(Json(rx.await.map_err(|_| "the tab was closed".to_string())??))
    }
}

/// The tools of the Archives window, listed only where GEDRoots embeds a web engine.
const BROWSER_TOOLS: [&str; 3] = ["browse", "record_image", "hand_over"];

/// Instructions given to the agent on connection.
const INSTRUCTIONS: &str = "GEDRoots is a genealogy app; these tools read the GEDCOM 7 family tree open in \
it. Start with `file_context`: the open trees (each tool works on the one in front, or on `tree`) and how \
the file is written; write like the rest of the file (its language, source titles, name forms, event \
types). The tools never change the tree's data: what you find becomes a proposal (`propose_record`, \
`propose_change`, `propose_chapter`) that the user reviews in GEDRoots before saving. Only the research \
log (`note_research`) is written at once. \
The file is the research's memory, shared by every agent and the user: you need no memory of your own. \
To search records, call `resume_research`: the leads in progress with everything searched, the clues \
and the last handoff, the records still to find, and what became of every proposal (saved, rejected \
with the user's reason). When the user asks for changes on a proposal (`changes_requested`, in `news` or \
`resume_research`), do what their `note` says before anything else and propose it again with `replaces`. Carry on from there, never search a register twice, note every search with \
`note_research`, found or not (GEDRoots notes the views you open with `browse` itself), and before you stop, note a `handoff` on each lead you worked on, with \
the `next` search. Browse the archives with `browse` (GEDRoots' Archives window, with the user's \
session) when it is listed, see the view with `browse`'s `image` (`glance` to skim, `read` to read a record), and `hand_over` a captcha or a sign-in \
to the user. A record you cannot tie to the person is a `clue` (with what speaks for and \
against), never a note in the tree. Propose each record as soon as you have read it, with your honest \
`quality` and your doubts in `remarks`: the user decides. Correlate each record with what the tree \
already has, read the original rather than a table or an index, and say in `remarks` every contradiction \
with the tree and which evidence you believe and why. \
Ids (I12, F3…) are only for passing between tools: never show them to the user. A person a waiting \
proposal creates has a temporary id (new-3): link it to name them again. Every answer carries `news` \
when the user decided on a proposal since your last call. The prompts give the method: `research` \
(find records), `read_record` (one record), `review_quality` (Data Quality issues), `write_book` \
(family books).";

/// The file's context, also offered as a resource for clients that let the user attach one.
const CONTEXT_URI: &str = "gedroots://file/context";

/// A chapter sent for review.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ChapterProposed {
    /// Id of the proposal (`P3`), as `resume_research` lists it.
    pub id: String,
    pub status: String,
    /// Proposals waiting for review.
    pub waiting: usize,
}

#[tool_handler]
#[prompt_handler(router = self.prompt_router)]
impl ServerHandler for GedrootsMcp {
    fn get_info(&self) -> rmcp::model::ServerConfig {
        rmcp::model::ServerConfig::new(
            rmcp::model::ServerCapabilities::builder().enable_tools().enable_prompts().enable_resources().build(),
        )
        .with_server_info(rmcp::model::Implementation::new("gedroots", env!("CARGO_PKG_VERSION")))
        .with_instructions(INSTRUCTIONS.to_string())
    }

    /// Every tool call, timed and written to the journal of calls ([`super::journal`]).
    async fn call_tool(
        &self,
        request: rmcp::model::CallToolRequestParams,
        context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<rmcp::model::CallToolResponse, rmcp::ErrorData> {
        let start = std::time::Instant::now();
        let tool = request.name.to_string();
        let args: Vec<String> = request.arguments.iter().flat_map(|a| a.keys().cloned()).collect();
        let detail = super::journal::detailed();
        let arguments = detail.then(|| serde_json::Value::Object(request.arguments.clone().unwrap_or_default()));
        self.identify(&context);
        let client = context.client_info();
        let protocol = context.protocol_version().map(|v| v.to_string()).unwrap_or_default();
        let tcc = rmcp::handler::server::tool::ToolCallContext::new(self, request, context);
        let response = Self::tool_router().call(tcc).await;
        let (ok, error, text, images, proposal) = match &response {
            Ok(rmcp::model::CallToolResponse::Complete(r)) => {
                let text: String = r.content.iter().filter_map(|c| c.as_text().map(|t| t.text.as_str())).collect();
                let images = r.content.iter().filter(|c| c.as_image().is_some()).count();
                let failed = r.is_error == Some(true);
                let proposal = r
                    .structured_content
                    .as_ref()
                    .and_then(|v| v.get("id"))
                    .and_then(|v| v.as_str())
                    .filter(|id| tool.starts_with("propose_") && id.starts_with('P'))
                    .map(str::to_string);
                (!failed, failed.then(|| super::journal::mask(&text)), text, images, proposal)
            }
            Ok(_) => (true, None, String::new(), 0, None),
            Err(e) => (false, Some(super::journal::mask(&e.message)), e.message.to_string(), 0, None),
        };
        super::journal::write(&super::journal::Entry {
            time: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            tool,
            client: client.as_ref().map(|c| c.name.clone()).unwrap_or_default(),
            client_version: client.as_ref().map(|c| c.version.clone()).unwrap_or_default(),
            protocol,
            ms: start.elapsed().as_millis() as u64,
            ok,
            error,
            args,
            chars: text.chars().count(),
            images,
            proposal,
            arguments,
            answer: detail.then(|| super::journal::clip(&text)),
        });
        response
    }

    /// The tools, without those only the cards call when the host draws none.
    async fn list_tools(
        &self,
        _request: Option<rmcp::model::PaginatedRequestParams>,
        context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<rmcp::model::ListToolsResult, rmcp::ErrorData> {
        let cache_hints =
            context.protocol_version().is_some_and(|version| version >= rmcp::model::ProtocolVersion::V_2026_07_28);
        self.identify(&context);
        let ui = self.ui.load(std::sync::atomic::Ordering::Relaxed);
        let mut tools = Self::tool_router().list_all();
        tools.retain(|t| ui || !apps::APP_TOOLS.contains(&t.name.as_ref()));
        tools.retain(|t| crate::archives::EMBEDDED || !BROWSER_TOOLS.contains(&t.name.as_ref()));
        Ok(rmcp::model::ListToolsResult {
            result_type: Some(rmcp::model::ResultType::COMPLETE),
            tools,
            meta: None,
            next_cursor: None,
            ttl_ms: cache_hints.then_some(0),
            cache_scope: cache_hints.then_some(rmcp::model::CacheScope::Public),
        })
    }

    async fn list_resources(
        &self,
        _request: Option<rmcp::model::PaginatedRequestParams>,
        context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<rmcp::model::ListResourcesResult, rmcp::ErrorData> {
        self.identify(&context);
        let context = rmcp::model::Resource::new(CONTEXT_URI, "file_context")
            .with_title("File context")
            .with_description("How the open file is written: the user's conventions, vocabulary and latest records")
            .with_mime_type("application/json");
        let mut all = vec![context];
        if self.ui.load(std::sync::atomic::Ordering::Relaxed) {
            all.extend(apps::resources());
        }
        Ok(rmcp::model::ListResourcesResult::with_all_items(all))
    }

    async fn read_resource(
        &self,
        request: rmcp::model::ReadResourceRequestParams,
        _context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<rmcp::model::ReadResourceResponse, rmcp::ErrorData> {
        if let Some(page) = apps::page(&request.uri) {
            return Ok(rmcp::model::ReadResourceResult::new(vec![page]).into());
        }
        if request.uri != CONTEXT_URI {
            return Err(rmcp::ErrorData::resource_not_found(format!("no resource {}", request.uri), None));
        }
        let s = self.snapshot(None).await.map_err(|e| rmcp::ErrorData::internal_error(e, None))?;
        let json = serde_json::to_string_pretty(&s.ged.file_context(5))
            .map_err(|e| rmcp::ErrorData::internal_error(e.to_string(), None))?;
        let mut text = rmcp::model::ResourceContents::text(json, CONTEXT_URI);
        if let rmcp::model::ResourceContents::TextResourceContents { mime_type, .. } = &mut text {
            *mime_type = Some("application/json".into());
        }
        Ok(rmcp::model::ReadResourceResult::new(vec![text]).into())
    }

    async fn initialize(
        &self,
        request: rmcp::model::InitializeRequestParams,
        context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<rmcp::model::InitializeResult, rmcp::ErrorData> {
        // The “AI Agents” window shows the last agent connected.
        let info = &request.client_info;
        let name = info.title.as_deref().filter(|t| !t.is_empty()).unwrap_or(&info.name);
        super::note_client(name);
        *self.agent.lock().unwrap_or_else(|e| e.into_inner()) = name.to_string();
        self.ui.store(apps::supported(&request.capabilities), std::sync::atomic::Ordering::Relaxed);
        context.peer.set_peer_info(request.clone());
        self.negotiate_initialize(&request)
    }
}

/// Refuses any request without the right token.
async fn check_token(
    State(token): State<String>,
    req: axum::extract::Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let expected = format!("Bearer {token}");
    match req.headers().get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        Some(v) if v == expected => Ok(next.run(req).await),
        _ => Err(StatusCode::UNAUTHORIZED),
    }
}

/// Serves the MCP protocol on `127.0.0.1:<port>/mcp` until cancelled.
pub async fn serve(
    bridge: async_channel::Sender<Ask>,
    token: String,
    port: u16,
    cancel: CancellationToken,
) -> Result<(), String> {
    let mut config = StreamableHttpServerConfig::default().enforce_origin_validation();
    config.cancellation_token = cancel.child_token();
    let told = Told::default();
    let service = StreamableHttpService::new(
        move || Ok(GedrootsMcp::new(bridge.clone(), told.clone())),
        LocalSessionManager::default().into(),
        config,
    );
    let app = axum::Router::new()
        .nest_service("/mcp", service)
        .layer(axum::middleware::from_fn_with_state(token, check_token));
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|e| crate::t!("agent.port_unavailable", port = port, error = e.to_string()).into_owned())?;
    axum::serve(listener, app)
        .with_graceful_shutdown(async move { cancel.cancelled().await })
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn news_are_told_once_and_only_to_the_agent_that_proposed() {
        let decision = |id: &str, agent: &str| Decision {
            id: id.into(),
            agent: agent.into(),
            outcome: propose::Outcome::Saved,
            note: String::new(),
            new_people: Vec::new(),
        };
        let told = Told::default();
        let mut all = vec![decision("P1", "Claude Code"), decision("P2", "Codex")];
        let ids = |n: Vec<Decision>| n.into_iter().map(|d| d.id).collect::<Vec<_>>();
        // Each request is a new server instance: what was told lives in `told`, shared.
        assert_eq!(ids(news(&told, "tree", "Claude Code", &all)), ["P1"]);
        assert!(news(&told, "tree", "Claude Code", &all).is_empty());
        assert_eq!(ids(news(&told, "tree", "Codex", &all)), ["P2"]);
        all.push(decision("P3", "Claude Code"));
        assert_eq!(ids(news(&told, "tree", "Claude Code", &all)), ["P3"]);
        assert!(news(&told, "tree", "Codex", &all).is_empty());
        // Another tree has its own review page.
        assert_eq!(ids(news(&told, "other", "Claude Code", &all)), ["P1", "P3"]);
    }

    const FILE: &str = "0 HEAD\n1 GEDC\n2 VERS 7.0\n1 _GR_ROOT @I1@\n0 @I1@ INDI\n1 NAME Jean /MARCHAND/\n1 BIRT\n2 DATE 1850\n2 PLAC Rennes\n0 TRLR\n";

    /// Sends a JSON-RPC request; returns the JSON body (direct response or SSE stream).
    fn post(
        port: u16,
        token: &str,
        session: Option<&str>,
        body: serde_json::Value,
    ) -> (u16, Option<String>, serde_json::Value) {
        let mut req = ureq::post(&format!("http://127.0.0.1:{port}/mcp"))
            .set("Authorization", &format!("Bearer {token}"))
            .set("Accept", "application/json, text/event-stream")
            .set("Content-Type", "application/json");
        if let Some(s) = session {
            req = req.set("Mcp-Session-Id", s).set("MCP-Protocol-Version", "2025-11-25");
        }
        match req.send_string(&body.to_string()) {
            Ok(r) => {
                let status = r.status();
                let sid = r.header("mcp-session-id").map(str::to_string);
                let text = r.into_string().unwrap_or_default();
                let json = text
                    .lines()
                    .filter_map(|l| l.strip_prefix("data:"))
                    .map(str::trim)
                    .find(|l| !l.is_empty())
                    .map(str::to_string)
                    .unwrap_or(text);
                (status, sid, serde_json::from_str(&json).unwrap_or(serde_json::Value::Null))
            }
            Err(ureq::Error::Status(code, _)) => (code, None, serde_json::Value::Null),
            Err(e) => panic!("{e}"),
        }
    }

    #[test]
    fn serves_read_only_tools_with_token() {
        let (tx, rx) = async_channel::unbounded::<Ask>();
        // Fake app loop: one document, changed only by the research log edits.
        std::thread::spawn(move || {
            let mut ged = gedcom::Gedcom::parse(FILE).unwrap();
            while let Ok(ask) = rx.recv_blocking() {
                match ask.request {
                    Request::Snapshot(reply) => {
                        let _ = reply.send(Some(Snapshot {
                            key: String::new(),
                            ged: ged.clone(),
                            queue: Default::default(),
                        }));
                    }
                    Request::Quality(reply) => {
                        let issues = gedcom::quality::run(&ged);
                        let _ = reply.send(Some((
                            Snapshot { key: String::new(), ged: ged.clone(), queue: Default::default() },
                            issues,
                        )));
                    }
                    Request::Edit(edit, reply) => {
                        let _ = reply.send((edit.apply)(&mut ged));
                    }
                    Request::Trees(reply) => {
                        let _ = reply.send(vec![super::super::Tree {
                            name: "Marchand".into(),
                            file: Some("Marchand.ged".into()),
                            id: None,
                            people: ged.count(RecordKind::Individual),
                            families: ged.count(RecordKind::Family),
                            sources: ged.count(RecordKind::Source),
                            media: ged.count(RecordKind::Media),
                            root: ged.root().map(|r| ged.person_ref(&r)),
                            in_front: true,
                        }]);
                    }
                    Request::Activity(_) => {}
                    _ => break,
                }
            }
        });
        // Any free port: the app can run alongside on the usual port.
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let cancel = CancellationToken::new();
        let c = cancel.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(serve(tx, "secret".into(), port, c)).unwrap();
        });
        let mut tries = 0;
        while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() && tries < 50 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            tries += 1;
        }
        let init = serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}}});
        assert_eq!(post(port, "wrong", None, init.clone()).0, 401);
        let (status, sid, res) = post(port, "secret", None, init);
        assert_eq!(status, 200, "{res}");
        assert_eq!(res["result"]["serverInfo"]["name"], "gedroots");
        let sid = sid.expect("session");
        post(port, "secret", Some(&sid), serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
        let (_, _, list) =
            post(port, "secret", Some(&sid), serde_json::json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}));
        let tools = list["result"]["tools"].as_array().expect("tools");
        assert_eq!(tools.len(), 14 + if crate::archives::EMBEDDED { BROWSER_TOOLS.len() } else { 0 });
        // The proposals only queue a proposal; the research tools write the research log only;
        // `browse` changes nothing in the tree (it may send a site's search form).
        let mut writers: Vec<String> = tools
            .iter()
            .filter(|t| t["annotations"]["readOnlyHint"] != true && t["name"] != "browse")
            .map(|t| t["name"].as_str().unwrap_or_default().to_string())
            .collect();
        writers.sort();
        assert_eq!(
            writers,
            ["note_research", "propose_change", "propose_chapter", "propose_record", "withdraw_proposal"]
        );
        let (_, _, call) = post(
            port,
            "secret",
            Some(&sid),
            serde_json::json!({"jsonrpc":"2.0","id":3,"method":"tools/call",
            "params":{"name":"person_sheet","arguments":{"id":"I1"}}}),
        );
        let sheet = &call["result"]["structuredContent"];
        assert_eq!(sheet["person"]["name"], "Jean MARCHAND", "{call}");
        assert_eq!(sheet["events"][0]["place"], "Rennes");
        let (_, _, call) = post(
            port,
            "secret",
            Some(&sid),
            serde_json::json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"file_context","arguments":{}}}),
        );
        let trees = &call["result"]["structuredContent"]["trees"];
        assert_eq!(trees[0]["name"], "Marchand", "{call}");
        assert_eq!(trees[0]["in_front"], true);
        // Data Quality: the place of the birth has no coordinates.
        let (_, _, call) = post(
            port,
            "secret",
            Some(&sid),
            serde_json::json!({"jsonrpc":"2.0","id":7,"method":"tools/call",
            "params":{"name":"quality_issues","arguments":{"category":"coords"}}}),
        );
        let report = &call["result"]["structuredContent"];
        assert_eq!(report["issues"][0]["code"], "missing_coords", "{call}");
        assert_eq!(report["issues"][0]["values"][0], "Rennes");
        assert!(report["categories"].as_array().is_some_and(|c| !c.is_empty()));
        // The research loop: leads, plan, a search in vain, the log.
        let call = |id: u32, name: &str, args: serde_json::Value| {
            post(
                port,
                "secret",
                Some(&sid),
                serde_json::json!({"jsonrpc":"2.0","id":id,"method":"tools/call",
                "params":{"name":name,"arguments":args}}),
            )
            .2
        };
        let resumed = call(20, "resume_research", serde_json::json!({}));
        let goals: Vec<_> = resumed["result"]["structuredContent"]["other_leads"]
            .as_array()
            .expect("leads")
            .iter()
            .map(|l| l["goal"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(goals, ["birth", "death", "parents"], "{resumed}");
        let plan = call(
            21,
            "note_research",
            serde_json::json!({"kind":"plan","person":"I1","goal":"death","text":"Born in 1850 in Rennes"}),
        );
        assert_eq!(plan["result"]["structuredContent"]["state"], "planned", "{plan}");
        let logged = call(
            22,
            "note_research",
            serde_json::json!({"kind":"search","person":"I1","goal":"death",
            "text":"Decennial tables of Rennes, deaths, MARCHAND","result":"nothing","from_year":1863,"to_year":1872}),
        );
        let lead = &logged["result"]["structuredContent"];
        assert_eq!(lead["entries"], 1, "{logged}");
        assert!(lead.get("log").is_none(), "{logged}");
        let handoff = call(
            23,
            "note_research",
            serde_json::json!({"kind":"handoff","person":"I1","goal":"death",
            "text":"Rennes tables searched in vain","next":"Saint-Malo deaths 1863-1872"}),
        );
        assert_eq!(handoff["result"]["structuredContent"]["entries"], 2, "{handoff}");
        assert_eq!(handoff["result"]["structuredContent"]["next"], "Saint-Malo deaths 1863-1872", "{handoff}");
        // A search needs its result; a sourced or unknown record cannot be planned.
        let refused =
            call(24, "note_research", serde_json::json!({"kind":"search","person":"I1","goal":"death","text":"x"}));
        assert_eq!(refused["result"]["isError"], true, "{refused}");
        let refused =
            call(25, "note_research", serde_json::json!({"kind":"plan","person":"I1","goal":"marriage","text":"x"}));
        assert_eq!(refused["result"]["isError"], true, "{refused}");
        // Another agent, in a session of its own, carries on from the file alone.
        let init = serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"codex","version":"1"}}});
        let (_, other, _) = post(port, "secret", None, init);
        let other = other.expect("session");
        post(port, "secret", Some(&other), serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
        let (_, _, resumed) = post(
            port,
            "secret",
            Some(&other),
            serde_json::json!({"jsonrpc":"2.0","id":26,"method":"tools/call",
            "params":{"name":"resume_research","arguments":{}}}),
        );
        let state = &resumed["result"]["structuredContent"];
        assert_eq!(state["in_progress"][0]["goal"], "death", "{resumed}");
        assert_eq!(state["in_progress"][0]["log"][1]["next"], "Saint-Malo deaths 1863-1872");
        assert!(state["other_leads"].as_array().is_some_and(|l| l.iter().all(|l| l["goal"] != "death")));
        let (_, _, clue) = post(
            port,
            "secret",
            Some(&other),
            serde_json::json!({"jsonrpc":"2.0","id":27,"method":"tools/call",
            "params":{"name":"note_research","arguments":{"kind":"clue","person":"I1","goal":"death",
            "text":"Burial of Jean MARCHAND, 1868, Saint-Malo","for":"Same name","against":"Aged 30"}}}),
        );
        assert_eq!(clue["result"]["structuredContent"]["entries"], 3, "{clue}");
        let (_, _, resumed) = post(
            port,
            "secret",
            Some(&other),
            serde_json::json!({"jsonrpc":"2.0","id":28,"method":"tools/call",
            "params":{"name":"resume_research","arguments":{"person":"I1"}}}),
        );
        let log = &resumed["result"]["structuredContent"]["in_progress"][0]["log"];
        assert_eq!((log[0]["result"].as_str(), log[0]["agent"].as_str()), (Some("nothing"), Some("test")), "{resumed}");
        let entry = &log[2];
        assert_eq!((entry["kind"].as_str(), entry["agent"].as_str()), (Some("clue"), Some("codex")), "{resumed}");
        assert_eq!(entry["for"], "Same name");
        // The working methods are served as prompts, with or without an argument.
        let (_, _, prompts) =
            post(port, "secret", Some(&sid), serde_json::json!({"jsonrpc":"2.0","id":4,"method":"prompts/list"}));
        let names: Vec<_> =
            prompts["result"]["prompts"].as_array().expect("prompts").iter().map(|p| p["name"].clone()).collect();
        assert_eq!(names.len(), 4, "{prompts}");
        assert!(names.contains(&"research".into()) && names.contains(&"read_record".into()));
        let (_, _, got) = post(
            port,
            "secret",
            Some(&sid),
            serde_json::json!({"jsonrpc":"2.0","id":5,"method":"prompts/get",
            "params":{"name":"research","arguments":{"person":"Jean MARCHAND","event":"birth"}}}),
        );
        let body = got["result"]["messages"][0]["content"]["text"].as_str().expect("text");
        assert!(body.contains("the birth of Jean MARCHAND") && !body.contains("{target}"), "{got}");
        let (_, _, bare) = post(
            port,
            "secret",
            Some(&sid),
            serde_json::json!({"jsonrpc":"2.0","id":6,"method":"prompts/get","params":{"name":"read_record"}}),
        );
        assert!(bare["result"]["messages"][0]["content"]["text"].is_string(), "{bare}");
        // The file's context: as a tool, and as a resource.
        let (_, _, call) = post(
            port,
            "secret",
            Some(&sid),
            serde_json::json!({"jsonrpc":"2.0","id":8,"method":"tools/call",
            "params":{"name":"file_context","arguments":{}}}),
        );
        let ctx = &call["result"]["structuredContent"];
        assert!(ctx["examples"]["people"][0].as_str().is_some_and(|p| p.starts_with("0 @I1@ INDI")), "{call}");
        assert_eq!(ctx["event_tags"][0]["value"], "BIRT");
        let (_, _, list) =
            post(port, "secret", Some(&sid), serde_json::json!({"jsonrpc":"2.0","id":9,"method":"resources/list"}));
        assert_eq!(list["result"]["resources"][0]["uri"], CONTEXT_URI, "{list}");
        let (_, _, read) = post(
            port,
            "secret",
            Some(&sid),
            serde_json::json!({"jsonrpc":"2.0","id":10,"method":"resources/read","params":{"uri":CONTEXT_URI}}),
        );
        let text = read["result"]["contents"][0]["text"].as_str().expect("text");
        assert!(text.contains("Jean /MARCHAND/"), "{read}");
        assert_eq!(list["result"]["resources"].as_array().map(Vec::len), Some(1), "no cards without the extension");

        // A host that draws cards (MCP Apps) also gets the tools they call and their pages.
        let init = serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "protocolVersion":"2025-11-25","capabilities":{"extensions":{apps::EXTENSION:{"mimeTypes":[apps::MIME]}}},
            "clientInfo":{"name":"host","version":"1"}}});
        let (_, sid, _) = post(port, "secret", None, init);
        let sid = sid.expect("session");
        post(port, "secret", Some(&sid), serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
        let (_, _, list) =
            post(port, "secret", Some(&sid), serde_json::json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}));
        let tools = list["result"]["tools"].as_array().expect("tools");
        let browser = if crate::archives::EMBEDDED { BROWSER_TOOLS.len() } else { 0 };
        assert_eq!(tools.len(), 14 + browser + apps::APP_TOOLS.len());
        let tool = |name: &str| tools.iter().find(|t| t["name"] == name).cloned().unwrap_or_default();
        assert_eq!(tool("propose_record")["_meta"]["ui"]["resourceUri"], apps::PROPOSAL_URI, "{list}");
        assert_eq!(tool("read_visualization")["_meta"]["ui"]["resourceUri"], apps::VIZ_URI);
        assert_eq!(tool("open_in_gedroots")["_meta"]["ui"]["visibility"][0], "app");
        let (_, _, read) = post(
            port,
            "secret",
            Some(&sid),
            serde_json::json!({"jsonrpc":"2.0","id":3,"method":"resources/read","params":{"uri":apps::PROPOSAL_URI}}),
        );
        assert_eq!(read["result"]["contents"][0]["mimeType"], apps::MIME, "{read}");
        cancel.cancel();
    }
}
