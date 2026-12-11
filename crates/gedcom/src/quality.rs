//! Data quality: every check of the file, grouped by category, with their fix when it is safe.
//!
//! Consistency checks (dates, ages, family links) come from [`crate::analysis::check`]; this module
//! adds conformance to the GEDCOM 7 schema, empty items, records that nothing uses and, when the
//! caller gives access to the files ([`Files`]), the state of the media. A problem is hidden like
//! the others, with `_GR_IGNORE <code>` under its record.
//!
//! To add a check: produce [`Issue`]s with a new code in [`run`], give it a category in
//! [`category`], a label in [`crate::analysis::check::code_label`] and, if relevant, a fix in
//! [`fix_of`].

use crate::analysis::check::{self, Issue, Severity, Thresholds};
use crate::analysis::span::Span;
use crate::date::Date;
use crate::document::{Gedcom, RecordKind};
use crate::model::{Place, event_label, place_label, sort_key};
use crate::node::Node;
use crate::relations::mime_for;
use crate::schema::{self, Payload, StructDef};
use crate::weblink::is_web_url;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};

/// The two blocks of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Group {
    /// Errors to fix.
    Fix,
    /// Missing data to complete.
    Complete,
}

impl Group {
    pub fn label(self) -> Cow<'static, str> {
        match self {
            Group::Fix => t!("quality.group.fix"),
            Group::Complete => t!("quality.group.complete"),
        }
    }
}

/// Category of problems, in page order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Category {
    Duplicates,
    Dates,
    Family,
    Structure,
    Empty,
    Media,
    Places,
    Research,
    Citations,
    Sources,
    Files,
    Coords,
}

impl Category {
    pub const ALL: [Category; 12] = [
        Category::Duplicates,
        Category::Dates,
        Category::Family,
        Category::Structure,
        Category::Empty,
        Category::Media,
        Category::Places,
        Category::Research,
        Category::Citations,
        Category::Sources,
        Category::Files,
        Category::Coords,
    ];

    pub fn label(self) -> Cow<'static, str> {
        match self {
            Category::Duplicates => t!("quality.category.duplicates"),
            Category::Dates => t!("quality.category.dates"),
            Category::Family => t!("quality.category.family"),
            Category::Structure => t!("quality.category.structure"),
            Category::Empty => t!("quality.category.empty"),
            Category::Media => t!("quality.category.media"),
            Category::Places => t!("quality.category.places"),
            Category::Research => t!("quality.category.research"),
            Category::Citations => t!("quality.category.citations"),
            Category::Coords => t!("quality.category.coords"),
            Category::Sources => t!("quality.category.sources"),
            Category::Files => t!("quality.category.files"),
        }
    }

    /// Stable identifier (key of the list).
    pub fn id(self) -> &'static str {
        match self {
            Category::Duplicates => "duplicates",
            Category::Dates => "dates",
            Category::Family => "family",
            Category::Structure => "structure",
            Category::Empty => "empty",
            Category::Media => "media",
            Category::Places => "places",
            Category::Research => "research",
            Category::Citations => "citations",
            Category::Coords => "coords",
            Category::Sources => "sources",
            Category::Files => "files",
        }
    }

    pub fn from_id(id: &str) -> Option<Category> {
        Self::ALL.into_iter().find(|c| c.id() == id)
    }

    pub fn group(self) -> Group {
        match self {
            Category::Sources | Category::Files | Category::Coords => Group::Complete,
            _ => Group::Fix,
        }
    }
}

/// Category of a problem code.
pub fn category(code: &str) -> Category {
    match code {
        "husband_not_male" | "wife_not_female" | "own_ancestor" | "missing_backlink" | "role_sex_mismatch" => {
            Category::Family
        }
        "broken_link" | "tag_not_allowed" | "missing_required" | "too_many" | "wrong_pointer" | "invalid_value" => {
            Category::Structure
        }
        "empty_fact" | "empty_note" | "empty_family" | "unused_record" | "disconnected" => Category::Empty,
        "missing_file" | "moved_file" | "duplicate_media" | "missing_form" => Category::Media,
        "unsourced" => Category::Sources,
        "unattached_file" => Category::Files,
        "possible_duplicate_place" | "place_hierarchy" | "bad_coords" | "place_format" => Category::Places,
        "missing_coords" => Category::Coords,
        "stale_lead" => Category::Research,
        "url_in_page" => Category::Citations,
        "possible_duplicate"
        | "duplicate_fact"
        | "superseded_estimate"
        | "same_couple"
        | "duplicate_source"
        | "possible_duplicate_source" => Category::Duplicates,
        _ => Category::Dates,
    }
}

/// Automatic fix of a problem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fix {
    /// Label of the button (“Delete”).
    pub label: Cow<'static, str>,
    /// Applicable to the whole list at once (“Delete All”).
    pub batch: Option<Cow<'static, str>>,
}

/// Fix offered for a code, if there is a safe one.
pub fn fix_of(code: &str) -> Option<Fix> {
    Some(match code {
        "empty_fact" => Fix { label: t!("quality.fix.delete"), batch: Some(t!("quality.fix.delete_empty_facts")) },
        "empty_note" => Fix { label: t!("quality.fix.delete"), batch: Some(t!("quality.fix.delete_empty_notes")) },
        "empty_family" => Fix { label: t!("quality.fix.delete"), batch: Some(t!("quality.fix.delete_empty_families")) },
        "unused_record" => Fix { label: t!("quality.fix.delete"), batch: None },
        "missing_backlink" => {
            Fix { label: t!("quality.fix.restore_link"), batch: Some(t!("quality.fix.restore_links")) }
        }
        "broken_link" => Fix { label: t!("quality.fix.remove_link"), batch: Some(t!("quality.fix.remove_links")) },
        "moved_file" => Fix { label: t!("quality.fix.fix_path"), batch: Some(t!("quality.fix.fix_paths")) },
        "missing_form" => Fix { label: t!("quality.fix.infer_format"), batch: Some(t!("quality.fix.infer_formats")) },
        "duplicate_media" | "duplicate_fact" | "same_couple" | "duplicate_source" => {
            Fix { label: t!("quality.fix.merge"), batch: Some(t!("quality.fix.merge_all")) }
        }
        "unattached_file" => {
            Fix { label: t!("quality.fix.create_media"), batch: Some(t!("quality.fix.create_all_media")) }
        }
        "place_hierarchy" => Fix { label: t!("quality.fix.harmonize"), batch: None },
        "url_in_page" => {
            Fix { label: t!("quality.fix.move_to_link"), batch: Some(t!("quality.fix.move_all_to_links")) }
        }
        "age_read_as_days" => {
            Fix { label: t!("quality.fix.read_in_years"), batch: Some(t!("quality.fix.read_all_in_years")) }
        }
        "stale_lead" => Fix { label: t!("quality.fix.close_found"), batch: Some(t!("quality.fix.close_all_found")) },
        "superseded_estimate" => {
            Fix { label: t!("quality.fix.delete_estimate"), batch: Some(t!("quality.fix.delete_estimates")) }
        }
        // Compared and merged in the merge window, never in bulk.
        "possible_duplicate" | "possible_duplicate_place" => Fix { label: t!("quality.fix.compare"), batch: None },
        _ => return None,
    })
}

/// Identifier of a problem, stable while the file does not change around it: its code, its record,
/// the position of the faulty structure and the other records or values involved
/// (`death_before_birth:I214`, `empty_fact:I12@3`, `missing_backlink:I5>F2`,
/// `missing_coords:>Agneaux, Manche`). Two problems can share it; [`issue_ids`] tells them apart.
pub fn issue_key(i: &Issue) -> String {
    let mut key = format!("{}:{}", i.code, i.xref);
    if !i.path.is_empty() {
        let path: Vec<String> = i.path.iter().map(usize::to_string).collect();
        key.push('@');
        key.push_str(&path.join("."));
    }
    if !i.related.is_empty() {
        key.push('>');
        key.push_str(&i.related.join("|"));
    }
    key
}

/// Identifiers of a list of problems, in the same order: [`issue_key`], followed by `#2`, `#3`…
/// for the following problems with the same key.
pub fn issue_ids(issues: &[Issue]) -> Vec<String> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    issues
        .iter()
        .map(|i| {
            let key = issue_key(i);
            let n = seen.entry(key.clone()).or_default();
            *n += 1;
            if *n == 1 { key } else { format!("{key}#{n}") }
        })
        .collect()
}

/// Access to the media files, provided by the application (the library does not read the disk).
pub struct Files<'a> {
    /// Does the file designated by a `FILE` value exist?
    pub exists: &'a dyn Fn(&str) -> bool,
    /// Media files of the `.ged` folder, as relative paths (`Records/x.jpg`).
    pub folder: &'a [String],
}

/// Every problem of the file, hidden ones included (`ignored` field), sorted by category then
/// severity. Without access to the files.
pub fn run(g: &Gedcom) -> Vec<Issue> {
    run_with(g, None)
}

/// Like [`run`], plus the checks that look at the media files (missing, moved, unattached).
pub fn run_with(g: &Gedcom, files: Option<&Files>) -> Vec<Issue> {
    let mut issues = check::check_all(g, &Thresholds::default());
    let mut more = Vec::new();
    if g.version().starts_with('7') {
        structure(g, &mut more);
    }
    repeated_facts(g, &mut more);
    superseded_estimates(g, &mut more);
    ages(g, &mut more);
    same_couple(g, &mut more);
    duplicate_sources(g, &mut more);
    stale_leads(g, &mut more);
    urls_in_pages(g, &mut more);
    empty(g, &mut more);
    unused(g, &mut more);
    media(g, files, &mut more);
    places(g, &mut more);
    check::mark_ignored(g, &mut more);
    // Hidden with `_GR_DISTINCT`, not `_GR_IGNORE`.
    duplicates(g, &mut more);
    distinct_places(g, &mut more);
    issues.extend(more);
    issues.sort_by(|a, b| {
        (category(a.code), a.severity, a.code, &a.message, &a.path).cmp(&(
            category(b.code),
            b.severity,
            b.code,
            &b.message,
            &b.path,
        ))
    });
    issues.dedup();
    issues
}

fn issue(severity: Severity, code: &'static str, xref: &str, path: Vec<usize>, message: String) -> Issue {
    Issue {
        severity,
        code,
        xref: xref.to_string(),
        related: Vec::new(),
        message,
        detail: String::new(),
        path,
        ignored: false,
    }
}

// ---------------------------------------------------------------------------
// Possible duplicates
// ---------------------------------------------------------------------------

/// “Abraham DARMON · Abraham DARMON”: the pair, likely ones as warnings; pairs marked “not a
/// duplicate” come back as hidden issues (View › Filter List › Hidden Issues).
fn duplicates(g: &Gedcom, out: &mut Vec<Issue>) {
    use crate::duplicates::Level;
    let pair = |a: &str, b: &str| format!("{} · {}", g.record_label(a), g.record_label(b));
    for d in g.duplicates() {
        let severity = if d.level == Level::Likely { Severity::Warning } else { Severity::Info };
        let mut i = issue(severity, "possible_duplicate", &d.a, vec![], pair(&d.a, &d.b));
        i.related = vec![d.b.clone()];
        let why: Vec<&str> = d.clues.iter().filter(|c| c.is_for()).take(3).map(|c| c.text.as_str()).collect();
        i.detail = std::iter::once(d.level.label().into_owned())
            .chain(why.into_iter().map(str::to_string))
            .collect::<Vec<_>>()
            .join(" · ");
        out.push(i);
    }
    for (a, b) in g.distinct_pairs() {
        let mut i = issue(Severity::Info, "possible_duplicate", &a, vec![], pair(&a, &b));
        i.related = vec![b];
        i.ignored = true;
        out.push(i);
    }
}

// ---------------------------------------------------------------------------
// Repeated vital events
// ---------------------------------------------------------------------------

/// Events a person has once. GEDCOM 7 lets them repeat, the first being preferred, but two births
/// are either the same one written twice or two readings of the records to choose between.
const ONCE: &[&str] = &["BIRT", "CHR", "BAPM", "DEAT", "BURI", "CREM"];

/// A vital event given more than once: `duplicate_fact` when it is surely the same event (see
/// [`same_event`]), merged into the first; `conflicting_fact` otherwise: dates or places that
/// contradict each other, or two estimates neither of which contains the other. Events with different `TYPE`s (a civil and a
/// religious burial) are left alone.
fn repeated_facts(g: &Gedcom, out: &mut Vec<Issue>) {
    for r in g.records_of(RecordKind::Individual) {
        let Some(x) = r.xref.as_deref() else { continue };
        for (i, e) in r.children.iter().enumerate() {
            if !ONCE.contains(&e.tag.as_str()) {
                continue;
            }
            let earlier: Vec<&Node> = r.children[..i]
                .iter()
                .filter(|o| o.tag == e.tag && o.child_val("TYPE") == e.child_val("TYPE"))
                .collect();
            let Some(first) = earlier.first() else { continue };
            let event = event_label(&e.tag).unwrap_or_default();
            let who = g.record_label(x);
            let (a, b) = (crate::merge::describe(first), crate::merge::describe(e));
            let found = if earlier.iter().any(|o| same_event(o, e)) {
                let message = t!("quality.duplicate_fact", event = event, who = who, a = a, b = b);
                issue(Severity::Warning, "duplicate_fact", x, vec![i], message.into())
            } else {
                let message = t!("quality.conflicting_fact", event = event, who = who, a = a, b = b);
                issue(Severity::Warning, "conflicting_fact", x, vec![i], message.into())
            };
            out.push(found);
        }
    }
}

/// An estimated birth or death (`ABT`, `EST`, `CAL`, `BEF`, `AFT`, `BET`) and the exact date of
/// the event that follows it: the baptism or christening, the burial or cremation.
const FOLLOWED_BY: &[(&str, &[&str])] = &[("BIRT", &["BAPM", "CHR"]), ("DEAT", &["BURI", "CREM"])];

/// What an estimate may carry to be deleted: its citations, notes and media go to the exact event.
const ESTIMATE_PARTS: &[&str] = &["DATE", "PLAC", "SOUR", "NOTE", "SNOTE", "OBJE"];

/// The exact event that makes an estimated birth or death useless, and its position: dated to the
/// day, within the estimate or less than a year after it (a baptism follows the birth, a burial the
/// death), at the same place if both have one. `None` when the estimate says more (an age, an
/// address…) or contradicts the record.
fn superseding<'a>(r: &'a Node, e: &Node) -> Option<(usize, &'a Node)> {
    use crate::date::DateKind;
    let (_, after) = FOLLOWED_BY.iter().find(|(t, _)| *t == e.tag)?;
    let date = Date::parse(e.child_val("DATE")?);
    if matches!(date.kind(), None | Some(DateKind::Exact | DateKind::From | DateKind::To | DateKind::FromTo)) {
        return None;
    }
    if e.children.iter().any(|c| !ESTIMATE_PARTS.contains(&c.tag.as_str())) || !matches!(e.val(), "" | "Y") {
        return None;
    }
    let estimate = Span::of(&date)?;
    let year = 366;
    r.children.iter().enumerate().find(|(_, o)| {
        let Some(d) = o.child_val("DATE").map(Date::parse) else { return false };
        let exact = matches!(d.kind(), Some(DateKind::Exact)) && d.primary().is_some_and(|p| p.day.is_some());
        let Some(at) = Span::of(&d).and_then(|s| s.lo) else { return false };
        let place = |n: &Node| n.child_val("PLAC").map(str::trim).filter(|p| !p.is_empty()).map(first_level);
        after.contains(&o.tag.as_str())
            && exact
            && estimate.lo.is_none_or(|lo| lo <= at)
            && estimate.hi.is_none_or(|hi| at <= hi + year)
            && (place(e).is_none() || place(e) == place(o))
    })
}

fn first_level(p: &str) -> String {
    sort_key(p.split(',').map(str::trim).find(|s| !s.is_empty()).unwrap_or(""))
}

/// “Birth of X: about 1819, baptized 19 May 1819”: an estimated birth or death beside the exact
/// date of the baptism or burial it was estimated from. Deleting it moves its citations to the
/// exact event.
fn superseded_estimates(g: &Gedcom, out: &mut Vec<Issue>) {
    for r in g.records_of(RecordKind::Individual) {
        let Some(x) = r.xref.as_deref() else { continue };
        for (i, e) in r.children.iter().enumerate() {
            let Some((_, o)) = superseding(r, e) else { continue };
            let message = t!(
                "quality.superseded_estimate",
                event = event_label(&e.tag).unwrap_or_default(),
                who = g.record_label(x),
                estimate = Date::parse(e.child_val("DATE").unwrap_or("")).display(),
                exact = event_label(&o.tag).unwrap_or_default(),
                date = Date::parse(o.child_val("DATE").unwrap_or("")).display()
            );
            out.push(issue(Severity::Warning, "superseded_estimate", x, vec![i], message.into()));
        }
    }
}

// ---------------------------------------------------------------------------
// The same couple in two families
// ---------------------------------------------------------------------------

/// Families that are the same union: the same husband and wife, or one spouse in common, no other
/// spouse in one of them, and a child in both. Each comes with the family it merges into (the one
/// with the most children and events, else the first), so a third family of the couple joins the
/// same one.
fn couples(g: &Gedcom) -> Vec<(String, String)> {
    let fams: Vec<(&str, crate::model::Family)> = g
        .records_of(RecordKind::Family)
        .filter_map(|r| Some((r.xref.as_deref()?, g.family(r.xref.as_deref()?)?)))
        .collect();
    let same = |a: &crate::model::Family, b: &crate::model::Family| {
        let (ha, wa, hb, wb) = (a.husband(), a.wife(), b.husband(), b.wife());
        let both = |x: Option<&str>, y: Option<&str>| x.is_some() && x == y;
        if both(ha, hb) && both(wa, wb) {
            return true;
        }
        let agree = |x: Option<&str>, y: Option<&str>| x.is_none() || y.is_none() || x == y;
        let common = both(ha, hb) || both(wa, wb);
        let single = |h: Option<&str>, w: Option<&str>| h.is_none() || w.is_none();
        common
            && agree(ha, hb)
            && agree(wa, wb)
            && (single(ha, wa) || single(hb, wb))
            && a.children().iter().any(|c| b.children().contains(c))
    };
    let weight = |f: &crate::model::Family| f.children().len() + f.events().len();
    // Groups of the same union, joined through any pair (union-find).
    let mut root: Vec<usize> = (0..fams.len()).collect();
    fn find(root: &mut [usize], i: usize) -> usize {
        if root[i] != i {
            root[i] = find(root, root[i]);
        }
        root[i]
    }
    for i in 0..fams.len() {
        for j in i + 1..fams.len() {
            if same(&fams[i].1, &fams[j].1) {
                let (a, b) = (find(&mut root, i), find(&mut root, j));
                root[a.max(b)] = a.min(b);
            }
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..fams.len() {
        let r = find(&mut root, i);
        groups.entry(r).or_default().push(i);
    }
    let mut groups: Vec<Vec<usize>> = groups.into_values().filter(|g| g.len() > 1).collect();
    groups.sort();
    let mut out = Vec::new();
    for group in groups {
        let keep = *group.iter().max_by_key(|&&j| (weight(&fams[j].1), std::cmp::Reverse(j))).unwrap();
        out.extend(group.iter().filter(|&&j| j != keep).map(|&j| (fams[j].0.to_string(), fams[keep].0.to_string())));
    }
    out
}

/// “X & Y” recorded as two families: merged into one, with the children, events, notes and sources
/// of both.
fn same_couple(g: &Gedcom, out: &mut Vec<Issue>) {
    for (other, keep) in couples(g) {
        let message = t!("quality.same_couple", family = g.record_label(&keep));
        let mut found = issue(Severity::Warning, "same_couple", &other, vec![], message.into());
        found.related = vec![keep];
        out.push(found);
    }
}

// ---------------------------------------------------------------------------
// Duplicate sources
// ---------------------------------------------------------------------------

/// Sources described the same way (title, author, publication, abbreviation, repository and call
/// number, compared loosely), with the one each merges into: the most cited, else the first.
fn source_copies(g: &Gedcom) -> Vec<(String, String)> {
    let mut groups: HashMap<Vec<String>, Vec<&str>> = HashMap::new();
    let mut order: Vec<Vec<String>> = Vec::new();
    for x in g.records_of(RecordKind::Source).filter_map(|r| r.xref.as_deref()) {
        let Some(key) = g.source_key(x) else { continue };
        let group = groups.entry(key.clone()).or_default();
        if group.is_empty() {
            order.push(key);
        }
        group.push(x);
    }
    let mut out = Vec::new();
    for key in order {
        let group = &groups[&key];
        if group.len() < 2 {
            continue;
        }
        let cited = |x: &str| g.referrers(x).len();
        let (at, _) = group.iter().enumerate().max_by_key(|(i, x)| (cited(x), std::cmp::Reverse(*i))).unwrap();
        out.extend(group.iter().filter(|x| **x != group[at]).map(|x| (x.to_string(), group[at].to_string())));
    }
    out
}

/// Titles of two sources that may name the same record: equal, or one within the other, case,
/// accents, spaces and punctuation aside. Two records of one register have different titles (the
/// burial of one person, the marriage of another).
fn same_title(g: &Gedcom, a: &str, b: &str) -> bool {
    let title = |x: &str| crate::proposal::loose(g.get(x).and_then(|s| s.child_val("TITL")).unwrap_or(""));
    let (a, b) = (title(a), title(b));
    !a.is_empty() && !b.is_empty() && (a.contains(&b) || b.contains(&a))
}

/// Two copies of a source (`duplicate_source`, merged), and two sources that one fact cites for the
/// same page of the same register, under the same title or one within the other
/// (`possible_duplicate_source`): the same record entered as two sources, to compare. Two facts
/// citing the same page are not enough: a page holds several records.
fn duplicate_sources(g: &Gedcom, out: &mut Vec<Issue>) {
    let label = |x: &str| g.record_label(x);
    for (other, keep) in source_copies(g) {
        let message = t!("quality.duplicate_source", source = label(&keep));
        let mut found = issue(Severity::Warning, "duplicate_source", &other, vec![], message.into());
        found.related = vec![keep];
        out.push(found);
    }
    // One fact citing two sources for the same page of the same register (publication, or
    // repository and call number): the same record under two sources.
    let loose = crate::proposal::loose;
    let register = |p: &str| -> Option<(String, String, String)> {
        let s = g.get(p).filter(|s| s.tag == "SOUR")?;
        let repo = s.child("REPO");
        let publ = loose(s.child_val("PUBL").unwrap_or(""));
        let caln = loose(repo.and_then(|r| r.child_val("CALN")).unwrap_or(""));
        (!publ.is_empty() || !caln.is_empty())
            .then(|| (publ, repo.map(|r| r.val().to_string()).unwrap_or_default(), caln))
    };
    let mut pages: Vec<Vec<String>> = Vec::new();
    for r in g.records.iter().filter(|r| matches!(r.tag.as_str(), "INDI" | "FAM")) {
        r.walk(&mut |n| {
            let mut seen: HashMap<(String, String, String, String), Vec<String>> = HashMap::new();
            for c in n.children_with("SOUR") {
                let (Some(p), Some(page)) = (c.pointer(), c.child_val("PAGE").map(loose)) else { continue };
                let Some((publ, repo, caln)) = register(p).filter(|_| !page.is_empty()) else { continue };
                let v = seen.entry((publ, repo, caln, page)).or_default();
                if !v.iter().any(|x| x == p) {
                    v.push(p.to_string());
                }
            }
            pages.extend(seen.into_values().filter(|v| v.len() > 1));
        });
    }
    let mut pairs: Vec<(String, String)> = Vec::new();
    for v in &pages {
        for (i, a) in v.iter().enumerate() {
            for b in &v[i + 1..] {
                let (a, b) = if a < b { (a, b) } else { (b, a) };
                if g.source_key(a) != g.source_key(b)
                    && same_title(g, a, b)
                    && !pairs.iter().any(|p| (&p.0, &p.1) == (a, b))
                {
                    pairs.push((a.clone(), b.clone()));
                }
            }
        }
    }
    pairs.sort();
    for (a, b) in pairs {
        let message = t!("quality.possible_duplicate_source", a = label(&a), b = label(&b));
        let mut found = issue(Severity::Info, "possible_duplicate_source", &a, vec![], message.into());
        found.related = vec![b];
        out.push(found);
    }
}

// ---------------------------------------------------------------------------
// Research leads
// ---------------------------------------------------------------------------

/// A lead still planned whose record is now in the tree with a citation: the agent or the user
/// found it without closing the lead, which still shows on the Research page.
fn stale_leads(g: &Gedcom, out: &mut Vec<Issue>) {
    for (owner, i, goal) in g.stale_leads() {
        let message =
            t!("quality.stale_lead", lead = event_label(goal.tag()).unwrap_or_default(), who = g.record_label(&owner));
        out.push(issue(Severity::Info, "stale_lead", &owner, vec![i], message.into()));
    }
}

// ---------------------------------------------------------------------------
// Citations
// ---------------------------------------------------------------------------

/// Positions of the citations (`SOUR` with a pointer) of a record, from the record.
fn citations(r: &Node) -> Vec<Vec<usize>> {
    fn walk(n: &Node, path: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        for (i, c) in n.children.iter().enumerate() {
            path.push(i);
            if c.tag == "SOUR" && c.pointer().is_some() {
                out.push(path.clone());
            }
            walk(c, path, out);
            path.pop();
        }
    }
    let mut out = Vec::new();
    walk(r, &mut Vec::new(), &mut out);
    out
}

fn at_path<'a>(r: &'a Node, path: &[usize]) -> Option<&'a Node> {
    path.iter().try_fold(r, |n, &i| n.children.get(i))
}

/// A citation whose reference (`PAGE`) holds a web address: the address is the record's web page,
/// a link of the source, not part of the reference.
fn urls_in_pages(g: &Gedcom, out: &mut Vec<Issue>) {
    for r in g.records.iter().filter(|r| matches!(r.tag.as_str(), "INDI" | "FAM")) {
        let Some(x) = r.xref.as_deref() else { continue };
        for path in citations(r) {
            let Some(c) = at_path(r, &path) else { continue };
            let Some(page) = c.child_val("PAGE").filter(|p| crate::weblink::split_url(p).1.is_some()) else {
                continue;
            };
            let source = c.pointer().map(|s| g.record_label(s)).unwrap_or_default();
            let message = t!("quality.url_in_page", who = g.record_label(x), source = source, page = page);
            let mut found = issue(Severity::Warning, "url_in_page", x, path, message.into());
            found.related = c.pointer().map(str::to_string).into_iter().collect();
            out.push(found);
        }
    }
}

// ---------------------------------------------------------------------------
// Ages against dates
// ---------------------------------------------------------------------------

/// Gap tolerated between a written age and the dates: ages in records are often rounded, or the
/// person's own guess.
const AGE_MARGIN_YEARS: f64 = 2.;

/// A GEDCOM age (`32y`, `6m 12d`, `90d`) in days, and the length of its last unit (`32y` is any
/// age from 32 to 33); `None` with a `<` or `>` qualifier, or unread.
fn age_days(raw: &str) -> Option<(f64, f64)> {
    let raw = raw.trim();
    if raw.is_empty() || raw.starts_with(['<', '>']) {
        return None;
    }
    let (mut days, mut last) = (0., 0.);
    for part in raw.split_whitespace() {
        let (n, unit) = part.split_at(part.find(|c: char| !c.is_ascii_digit())?);
        let n: f64 = n.parse().ok()?;
        last = match unit {
            "y" => 365.2425,
            "m" => 30.436875,
            "w" => 7.,
            "d" => 1.,
            _ => return None,
        };
        days += n * last;
    }
    (last > 0.).then_some((days, last))
}

/// “90 days at the death, 89 years from the dates”, when an age written on an event is off by
/// more than [`AGE_MARGIN_YEARS`] for every possible date of the birth (or baptism) and the event.
fn age_off(age: Option<&str>, date: Option<&str>, birth: &Span) -> Option<String> {
    use crate::analysis::span::Age;
    let (stated, unit) = age_days(age?)?;
    let at = Span::parse(date?)?;
    let computed = Age::between(birth, &at);
    let (min, max) = (computed.min? as f64, computed.max? as f64);
    let off = if unit > 365. {
        // In completed years, as records count them: “69” at 67 years and 11 months is 2 years off.
        let (n, y) = ((stated / unit).round(), |d: f64| (d / unit).floor());
        n > y(max) + AGE_MARGIN_YEARS || n < y(min) - AGE_MARGIN_YEARS
    } else {
        let margin = AGE_MARGIN_YEARS * 365.2425;
        stated > max + margin || stated + unit < min - margin
    };
    off.then(|| {
        let written = crate::vital_record::age_from_gedcom(age.unwrap_or(""));
        t!("quality.age_from_dates", written = written, computed = computed.display().unwrap_or_default()).into()
    })
}

/// An age written in days whose number is the age in years the dates give (`45d` for a death at
/// 45 years: the German *Jahre* read as days), within [`AGE_MARGIN_YEARS`]: that number, to read in
/// years. Never for someone the dates make younger than 2, whose age in days may be right.
fn days_as_years(age: Option<&str>, date: Option<&str>, birth: &Span) -> Option<u32> {
    use crate::analysis::span::Age;
    let n: u32 = age?.trim().strip_suffix('d')?.parse().ok()?;
    let computed = Age::between(birth, &Span::parse(date?)?);
    let years = |d: i64| (d as f64 / 365.2425).floor();
    let (min, max) = (years(computed.min?), years(computed.max?));
    let n_f = f64::from(n);
    (min >= 2. && n_f >= min - AGE_MARGIN_YEARS && n_f <= max + AGE_MARGIN_YEARS).then_some(n)
}

/// Ages written on a person's events (death, burial, census…) or on the spouses of a family event
/// (`HUSB.AGE`, `WIFE.AGE`) that the birth and event dates contradict, such as an age in years read
/// as days. An age in days that is the age in years ([`days_as_years`]) is `age_read_as_days`, read
/// in years by its fix; for the others the record decides which is wrong.
fn ages(g: &Gedcom, out: &mut Vec<Issue>) {
    let birth = |x: &str| g.get(x).and_then(|r| check::life(r).birth);
    for r in g.records_of(RecordKind::Individual) {
        let Some(x) = r.xref.as_deref() else { continue };
        let Some(b) = birth(x) else { continue };
        for (i, e) in r.children.iter().enumerate() {
            if matches!(e.tag.as_str(), "BIRT" | "CHR" | "BAPM") {
                continue;
            }
            let Some(label) = event_label(&e.tag) else { continue };
            let (age, date) = (e.child_val("AGE"), e.child_val("DATE"));
            if let Some(ages) = age_off(age, date, &b) {
                let message = t!("quality.age_mismatch", event = label, who = g.record_label(x), ages = ages);
                let code = if days_as_years(age, date, &b).is_some() { "age_read_as_days" } else { "age_mismatch" };
                out.push(issue(Severity::Warning, code, x, vec![i], message.into()));
            }
        }
    }
    for r in g.records_of(RecordKind::Family) {
        let Some(f) = r.xref.as_deref() else { continue };
        for (i, e) in r.children.iter().enumerate() {
            let Some(label) = event_label(&e.tag) else { continue };
            for (j, role) in e.children.iter().enumerate().filter(|(_, c)| matches!(c.tag.as_str(), "HUSB" | "WIFE")) {
                let Some(p) = r.child(&role.tag).and_then(|n| n.pointer()) else { continue };
                let Some(b) = birth(p) else { continue };
                let (age, date) = (role.child_val("AGE"), e.child_val("DATE"));
                if let Some(ages) = age_off(age, date, &b) {
                    let message = t!("quality.age_mismatch", event = label, who = g.record_label(p), ages = ages);
                    let code = if days_as_years(age, date, &b).is_some() { "age_read_as_days" } else { "age_mismatch" };
                    let mut found = issue(Severity::Warning, code, f, vec![i, j], message.into());
                    found.related = vec![p.to_string()];
                    out.push(found);
                }
            }
        }
    }
}

/// Two values of a vital event that are the same one: one date within the other (an exact date
/// within an estimate, `1819` and `12 MAR 1819`, equal dates) or one missing, and the same place or
/// one missing. Two estimates that only overlap (`EST 1747`, `ABT 1754`) are two readings to choose
/// between, not one event.
fn same_event(a: &Node, b: &Node) -> bool {
    let (da, db) = (a.child_val("DATE").unwrap_or("").trim(), b.child_val("DATE").unwrap_or("").trim());
    // `y` within `x`; an open bound (`BEF 1772`) contains everything on its side.
    let within = |x: Span, y: Span| {
        x.lo.is_none_or(|lo| y.lo.is_some_and(|l| lo <= l)) && x.hi.is_none_or(|hi| y.hi.is_some_and(|h| h <= hi))
    };
    let dates = da.is_empty()
        || db.is_empty()
        || da.eq_ignore_ascii_case(db)
        || match (Span::parse(da), Span::parse(db)) {
            (Some(x), Some(y)) => x == y || within(x, y) || within(y, x),
            _ => false,
        };
    dates && crate::merge::compatible(a, b)
}

// ---------------------------------------------------------------------------
// Conformance to the GEDCOM 7 schema
// ---------------------------------------------------------------------------

fn structure(g: &Gedcom, out: &mut Vec<Issue>) {
    for r in &g.records {
        let (Some(x), Some(def)) = (r.xref.as_deref(), schema::record(&r.tag)) else { continue };
        let who = g.record_label(x);
        validate(g, x, &who, r, def, &mut Vec::new(), out);
    }
}

fn validate(g: &Gedcom, x: &str, who: &str, node: &Node, def: &StructDef, path: &mut Vec<usize>, out: &mut Vec<Issue>) {
    let here = schema::label(&node.tag, def);
    for (i, c) in node.children.iter().enumerate() {
        // Extensions (`_XXX`): free, do not go into them. CONT is a continuation line, not a
        // structure.
        if c.tag.starts_with('_') || c.tag == "CONT" {
            continue;
        }
        path.push(i);
        match def.sub(&c.tag) {
            None => {
                // The genealogist's word for the tag when there is one (“Title”), else the tag.
                let what = crate::i18n::lookup(&format!("tag.{}", c.tag))
                    .or_else(|| crate::i18n::lookup(&format!("event.{}", c.tag)))
                    .unwrap_or(Cow::Borrowed(c.tag.as_str()));
                out.push(issue(
                    Severity::Warning,
                    "tag_not_allowed",
                    x,
                    path.clone(),
                    t!("quality.tag_not_allowed", who = who, what = what, here = here).into(),
                ))
            }
            Some(sub) => {
                let d = sub.def();
                if let Some(problem) = payload_problem(g, c, d.payload) {
                    let what = schema::label(&c.tag, d);
                    let code = if problem.0 { "wrong_pointer" } else { "invalid_value" };
                    out.push(issue(
                        Severity::Warning,
                        code,
                        x,
                        path.clone(),
                        t!("quality.bad_value", who = who, what = what, problem = problem.1).into(),
                    ));
                }
                validate(g, x, who, c, d, path, out);
            }
        }
        path.pop();
    }
    for sub in def.subs {
        let n = node.children.iter().filter(|c| c.tag == sub.tag).count();
        let what = schema::label(sub.tag, sub.def());
        // `FILE` without `FORM`: reported (and fixed) by `missing_form`.
        if n == 0 && sub.card.required() && !(sub.tag == "FORM" && node.tag == "FILE") {
            out.push(issue(
                Severity::Warning,
                "missing_required",
                x,
                path.clone(),
                t!("quality.missing_required", who = who, here = here, what = what, tag = sub.tag).into(),
            ));
        } else if n > 1 && sub.card.single() {
            out.push(issue(
                Severity::Warning,
                "too_many",
                x,
                path.clone(),
                t!("quality.too_many", who = who, n = n, what = what, tag = sub.tag, here = here).into(),
            ));
        }
    }
}

/// Problem with a value: `(pointer to the wrong type?, description)`.
fn payload_problem(g: &Gedcom, n: &Node, payload: Payload) -> Option<(bool, String)> {
    let v = n.val().trim();
    match payload {
        Payload::Pointer(tag) => match n.pointer() {
            Some("VOID") | None if v.is_empty() => None,
            Some("VOID") => None,
            // Link to a missing record: reported by `broken_link`.
            Some(p) => {
                let target = g.get(p)?;
                (target.tag != tag).then(|| {
                    let kind = RecordKind::from_tag(&target.tag).map(|k| k.label()).unwrap_or(t!("quality.record"));
                    let want = RecordKind::from_tag(tag).map(|k| k.label()).unwrap_or(Cow::Borrowed(tag));
                    let (kind, want) = (kind.to_lowercase(), want.to_lowercase());
                    (true, t!("quality.wrong_pointer", kind = kind, want = want).into())
                })
            }
            None => Some((false, t!("quality.not_a_pointer", value = v).into())),
        },
        Payload::Enum { list, values } => {
            if v.is_empty() {
                return None;
            }
            let items: Vec<&str> = if list { v.split(',').map(str::trim).collect() } else { vec![v] };
            let bad: Vec<&str> = items.into_iter().filter(|i| !i.starts_with('_') && !values.contains(i)).collect();
            (!bad.is_empty()).then(|| (false, t!("quality.unknown_value", value = bad.join(", ")).into()))
        }
        Payload::Date => {
            if v.is_empty() {
                return None;
            }
            match Date::parse(v) {
                Date::Other(_) => Some((false, t!("quality.unreadable_date", date = v).into())),
                d => d.validate().err().map(|e| (false, t!("quality.invalid_date", date = v, error = e).into())),
            }
        }
        Payload::YOrEmpty => (!v.is_empty() && v != "Y").then(|| (false, t!("quality.not_y", value = v).into())),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Empty items
// ---------------------------------------------------------------------------

fn note_is_empty(n: &Node) -> bool {
    n.text().trim().is_empty() && n.children.iter().all(|c| c.tag == "CONT")
}

fn empty(g: &Gedcom, out: &mut Vec<Issue>) {
    for r in &g.records {
        let Some(x) = r.xref.as_deref() else { continue };
        if r.tag == "SNOTE" {
            if r.text().trim().is_empty() {
                out.push(issue(Severity::Warning, "empty_note", x, vec![], t!("quality.empty_shared_note").into()));
            }
            continue;
        }
        let who = g.record_label(x);
        for (i, c) in r.children.iter().enumerate() {
            if let Some(label) = event_label(&c.tag)
                && matches!(r.tag.as_str(), "INDI" | "FAM")
                && c.val().trim().is_empty()
                && c.children.is_empty()
            {
                out.push(issue(
                    Severity::Warning,
                    "empty_fact",
                    x,
                    vec![i],
                    t!("quality.empty_fact", who = who, event = label).into(),
                ));
            }
        }
        // Empty notes, at any depth.
        let mut path = Vec::new();
        empty_notes(x, &who, r, &mut path, out);
    }
}

fn empty_notes(x: &str, who: &str, node: &Node, path: &mut Vec<usize>, out: &mut Vec<Issue>) {
    for (i, c) in node.children.iter().enumerate() {
        path.push(i);
        if c.tag == "NOTE" && note_is_empty(c) {
            out.push(issue(
                Severity::Warning,
                "empty_note",
                x,
                path.clone(),
                t!("quality.empty_note", who = who).into(),
            ));
        } else if !c.tag.starts_with('_') {
            empty_notes(x, who, c, path, out);
        }
        path.pop();
    }
}

// ---------------------------------------------------------------------------
// Records that nothing uses
// ---------------------------------------------------------------------------

fn unused(g: &Gedcom, out: &mut Vec<Issue>) {
    // Everything cited somewhere (except by itself).
    let mut cited: HashSet<&str> = HashSet::new();
    for (owner, n) in std::iter::once((None, &g.header)).chain(g.records.iter().map(|r| (r.xref.as_deref(), &**r))) {
        n.walk(&mut |c| {
            if let Some(p) = c.pointer()
                && Some(p) != owner
            {
                cited.insert(p);
            }
        });
    }

    for r in &g.records {
        let Some(x) = r.xref.as_deref() else { continue };
        match r.tag.as_str() {
            "FAM" => {
                let members = r.children.iter().filter(|c| matches!(c.tag.as_str(), "HUSB" | "WIFE" | "CHIL"));
                if members.filter(|c| c.pointer().is_some_and(|p| g.get(p).is_some())).count() == 0 {
                    out.push(issue(Severity::Warning, "empty_family", x, vec![], t!("quality.empty_family").into()));
                }
            }
            "OBJE" | "SOUR" | "REPO" | "SNOTE" if !cited.contains(x) => {
                // An empty note is already reported as such.
                if r.tag == "SNOTE" && r.text().trim().is_empty() {
                    continue;
                }
                let kind = RecordKind::from_tag(&r.tag).map(|k| k.label()).unwrap_or_default();
                out.push(issue(
                    Severity::Info,
                    "unused_record",
                    x,
                    vec![],
                    t!("quality.unused_record", kind = kind, name = g.record_label(x)).into(),
                ));
            }
            _ => {}
        }
    }

    // Individuals without any link to the root individual: one report per group of people connected
    // to each other (a separate tree). A link is a common family or an association (`ASSO`,
    // witnesses of a record…), in either direction.
    let Some(root) = g.root() else { return };
    let linked = |n: &Node| matches!(n.tag.as_str(), "INDI" | "FAM");
    let mut edges: HashMap<&str, Vec<&str>> = HashMap::new();
    for r in g.records.iter().filter(|r| linked(r)) {
        let Some(x) = r.xref.as_deref() else { continue };
        r.walk(&mut |c| {
            if let Some(p) = c.pointer()
                && p != x
                && matches!(c.tag.as_str(), "FAMC" | "FAMS" | "HUSB" | "WIFE" | "CHIL" | "ASSO")
                && g.get(p).is_some_and(linked)
            {
                edges.entry(x).or_default().push(p);
                edges.entry(p).or_default().push(x);
            }
        });
    }
    fn component<'a>(
        g: &'a Gedcom,
        edges: &HashMap<&'a str, Vec<&'a str>>,
        start: &str,
        seen: &mut HashSet<&'a str>,
    ) -> usize {
        let Some(start) = g.get(start).and_then(|r| r.xref.as_deref()) else { return 0 };
        let mut people = 0;
        seen.insert(start);
        let mut queue = VecDeque::from([start]);
        while let Some(x) = queue.pop_front() {
            if g.get(x).is_some_and(|r| r.tag == "INDI") {
                people += 1;
            }
            for &n in edges.get(x).into_iter().flatten() {
                if seen.insert(n) {
                    queue.push_back(n);
                }
            }
        }
        people
    }
    let mut seen: HashSet<&str> = HashSet::new();
    component(g, &edges, &root, &mut seen);
    for r in g.records_of(RecordKind::Individual) {
        let Some(x) = r.xref.as_deref() else { continue };
        if seen.contains(x) {
            continue;
        }
        let others = component(g, &edges, x, &mut seen).saturating_sub(1);
        let who = g.record_label(x);
        let message = match others {
            0 => t!("quality.no_link_to_root", who = who).into(),
            n => tn!("quality.separate_tree", n, who = who).into(),
        };
        out.push(issue(Severity::Info, "disconnected", x, vec![], message));
    }
}

// ---------------------------------------------------------------------------
// Media and files
// ---------------------------------------------------------------------------

/// `FILE` path comparable with those of the folder (`./Records\\x.jpg` → `Records/x.jpg`).
fn normalize(file: &str) -> String {
    let f = file.trim().strip_prefix("file://").unwrap_or(file.trim()).replace('\\', "/");
    f.strip_prefix("./").unwrap_or(&f).to_string()
}

fn file_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_lowercase()
}

fn media(g: &Gedcom, files: Option<&Files>, out: &mut Vec<Issue>) {
    // Files of the folder by name, to find a moved file.
    let mut by_name: HashMap<String, Vec<&str>> = HashMap::new();
    for f in files.map(|f| f.folder).unwrap_or_default() {
        by_name.entry(file_name(f)).or_default().push(f);
    }
    let mut seen: HashMap<Vec<String>, &str> = HashMap::new();
    let mut referenced: HashSet<String> = HashSet::new();
    for r in g.records.iter().filter(|r| r.tag == "OBJE") {
        let Some(x) = r.xref.as_deref() else { continue };
        let who = g.record_label(x);
        let mut paths = Vec::new();
        for (i, f) in r.children.iter().enumerate().filter(|(_, c)| c.tag == "FILE") {
            let v = f.val().trim();
            if v.is_empty() {
                continue;
            }
            paths.push(normalize(v));
            referenced.insert(normalize(v));
            if f.child("FORM").is_none() {
                out.push(issue(
                    Severity::Warning,
                    "missing_form",
                    x,
                    vec![i],
                    t!("quality.missing_form", who = who).into(),
                ));
            }
            let Some(files) = files.filter(|_| !is_web_url(v)) else { continue };
            if (files.exists)(v) {
                continue;
            }
            match by_name.get(&file_name(&normalize(v))).map(Vec::as_slice) {
                Some([found]) => {
                    // The found file is not “to attach”: fixing the path takes care of it.
                    referenced.insert(found.to_string());
                    let mut i = issue(
                        Severity::Warning,
                        "moved_file",
                        x,
                        vec![i],
                        t!("quality.moved_file", who = who, found = found).into(),
                    );
                    i.related = vec![found.to_string()];
                    out.push(i);
                }
                _ => out.push(issue(
                    Severity::Error,
                    "missing_file",
                    x,
                    vec![i],
                    t!("quality.missing_file", who = who, file = v).into(),
                )),
            }
        }
        if paths.is_empty() {
            continue;
        }
        match seen.get(&paths) {
            Some(first) => {
                let mut i = issue(
                    Severity::Warning,
                    "duplicate_media",
                    x,
                    vec![],
                    t!("quality.duplicate_media", a = who, b = g.record_label(first)).into(),
                );
                i.related = vec![first.to_string()];
                out.push(i);
            }
            None => {
                seen.insert(paths, x);
            }
        }
    }
    // Files of the folder that no media designates.
    for f in files.map(|f| f.folder).unwrap_or_default() {
        if !referenced.contains(f) {
            let mut i = issue(Severity::Info, "unattached_file", "", vec![], f.clone());
            i.related = vec![f.clone()];
            out.push(i);
        }
    }
}

// ---------------------------------------------------------------------------
// Lieux
// ---------------------------------------------------------------------------

/// Meaningful parts of a place name, to compare two spellings: without case, accents, hyphens or
/// punctuation, without codes (postal, INSEE), “St” and “Ste” expanded. Empty parts are removed.
pub(crate) fn place_parts(name: &str) -> Vec<String> {
    name.split(',')
        .map(|part| {
            let clean: String = sort_key(part).chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
            clean
                .split_whitespace()
                .map(|w| match w {
                    "st" => "saint",
                    "ste" => "sainte",
                    w => w,
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|p| !p.is_empty() && !p.chars().all(|c| c.is_ascii_digit() || c == ' '))
        .collect()
}

/// Is `short` an abbreviated spelling of `long` (same parts in the same order, some missing, the
/// first one identical)?
pub(crate) fn abbreviates(short: &[String], long: &[String]) -> bool {
    if short.len() >= long.len() || short.first() != long.first() {
        return false;
    }
    let mut rest = long.iter();
    short.iter().all(|s| rest.any(|l| l == s))
}

fn place_issue(code: &'static str, severity: Severity, places: &[&str], message: String) -> Issue {
    let mut i = issue(severity, code, "", vec![], message);
    i.related = places.iter().map(|p| p.to_string()).collect();
    i
}

fn places(g: &Gedcom, out: &mut Vec<Issue>) {
    let all = g.places();
    let form = g.place_form();
    for p in &all {
        // Outside the file's place format, its jurisdictions cannot be told apart (map, search,
        // completion from the gazetteer).
        if !crate::gazetteer::follows_form(&p.name, &form) {
            out.push(place_issue(
                "place_format",
                Severity::Info,
                &[&p.name],
                t!(
                    "quality.place_format",
                    place = p.name.clone(),
                    n = p.name.split(',').count(),
                    expected = form.len(),
                    form = form.join(", ")
                )
                .into(),
            ));
        }
        match (&p.latitude, &p.longitude) {
            (None, None) => out.push(place_issue("missing_coords", Severity::Info, &[&p.name], place_label(&p.name))),
            _ if p.coords().is_none() => out.push(place_issue(
                "bad_coords",
                Severity::Warning,
                &[&p.name],
                t!(
                    "quality.bad_coords",
                    place = place_label(&p.name),
                    lat = p.latitude.as_deref().unwrap_or("?"),
                    long = p.longitude.as_deref().unwrap_or("?")
                )
                .into(),
            )),
            _ => {}
        }
    }

    hierarchy(&all, out);
    let uses = |name: &str| all.iter().find(|p| p.name == name).map_or(0, |p| p.uses);
    let n = |name: &str| tn!("quality.uses", uses(name));
    for d in g.place_duplicates() {
        let severity = if d.level == crate::duplicates::Level::Likely { Severity::Warning } else { Severity::Info };
        let mut i = place_issue("possible_duplicate_place", severity, &[&d.a, &d.b], {
            let (la, lb) = place_labels(&d.a, &d.b);
            t!("quality.possible_duplicate_place", a = la, a_uses = n(&d.a), b = lb, b_uses = n(&d.b)).into()
        });
        // The message already names both places: the first clue (“X starts Y”) is left out when
        // others back it.
        let skip = usize::from(d.clues.len() > 1);
        i.detail = std::iter::once(d.level.label().into_owned())
            .chain(d.clues.into_iter().skip(skip))
            .collect::<Vec<_>>()
            .join(" · ");
        out.push(i);
    }
}

/// Pairs of places marked as different, as hidden issues (shown again from the page).
fn distinct_places(g: &Gedcom, out: &mut Vec<Issue>) {
    let all = g.places();
    let uses = |name: &str| all.iter().find(|p| p.name == name).map_or(0, |p| p.uses);
    let n = |name: &str| tn!("quality.uses", uses(name));
    for (a, b) in g.distinct_places() {
        let mut i = place_issue("possible_duplicate_place", Severity::Info, &[&a, &b], {
            let (la, lb) = place_labels(&a, &b);
            t!("quality.possible_duplicate_place", a = la, a_uses = n(&a), b = lb, b_uses = n(&b)).into()
        });
        i.ignored = true;
        out.push(i);
    }
}

/// Short labels of two places (“Leudon (Seine-et-Marne)”), unless they are the same for both.
fn place_labels(a: &str, b: &str) -> (String, String) {
    let (sa, sb) = (crate::model::short_place(a), crate::model::short_place(b));
    if sa == sb { (place_label(a), place_label(b)) } else { (sa, sb) }
}

/// Levels of a place name, at their position (empty ones included).
fn levels(name: &str) -> Vec<&str> {
    name.split(',').map(str::trim).collect()
}

/// The same division attached to two different higher divisions (“Loire” sometimes in
/// “Rhône-Alpes”, sometimes in “Auvergne-Rhône-Alpes”). The lowest level of a place (its
/// municipality, its locality) is not compared: two municipalities with the same name are often in
/// two departments.
fn hierarchy(all: &[Place], out: &mut Vec<Issue>) {
    // (parent level, parent) → value at the next level → number of places.
    let mut seen: HashMap<(usize, String), HashMap<&str, usize>> = HashMap::new();
    for p in all {
        let l = levels(&p.name);
        let Some(lowest) = l.iter().position(|x| !x.is_empty()) else { continue };
        for m in (lowest + 2)..l.len() {
            let (parent, child) = (l[m - 1], l[m]);
            let code = |x: &str| x.chars().all(|c| c.is_ascii_digit() || c == ' ');
            // Codes (postal, INSEE): two municipalities with the same name have different ones.
            if parent.is_empty() || child.is_empty() || code(parent) || code(child) {
                continue;
            }
            *seen.entry((m - 1, sort_key(parent))).or_default().entry(child).or_default() += p.uses;
        }
    }
    let mut keys: Vec<_> = seen.keys().cloned().collect();
    keys.sort();
    for key in keys {
        let values = &seen[&key];
        if values.len() < 2 {
            continue;
        }
        let mut v: Vec<(&str, usize)> = values.iter().map(|(k, n)| (*k, *n)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        let (to, _) = v[0];
        let parent = all
            .iter()
            .find_map(|p| levels(&p.name).get(key.0).filter(|x| sort_key(x) == key.1).map(|x| x.to_string()))
            .unwrap_or_default();
        for (from, n) in &v[1..] {
            let mut i = place_issue(
                "place_hierarchy",
                Severity::Warning,
                &[&parent, from, to],
                tn!("quality.place_hierarchy", *n, parent = parent, from = from, to = to).into(),
            );
            i.path = vec![key.0];
            out.push(i);
        }
    }
}

// ---------------------------------------------------------------------------
// Corrections
// ---------------------------------------------------------------------------

impl Gedcom {
    /// Applies the fix of a problem. Returns `false` if it has none or if the file changed since
    /// the check.
    pub fn fix_issue(&mut self, issue: &Issue) -> bool {
        self.fix_issues(std::slice::from_ref(issue)) > 0
    }

    /// Applies the fix of several problems. Returns the number fixed.
    pub fn fix_issues(&mut self, issues: &[Issue]) -> usize {
        let mut fixable: Vec<&Issue> = issues.iter().filter(|i| fix_of(i.code).is_some()).collect();
        // Remove the structures deepest in each record first, so the positions of the others stay
        // valid; record deletions at the end.
        fixable.sort_by(|a, b| (a.path.is_empty(), &b.xref, &b.path).cmp(&(b.path.is_empty(), &a.xref, &a.path)));
        // Place variants first: harmonizing renames the places they target.
        fixable.sort_by_key(|i| i.code == "place_hierarchy");
        let mut done = 0;
        let mut touched: HashSet<String> = HashSet::new();
        let mut merged: Vec<String> = Vec::new();
        for i in fixable {
            let ok = match i.code {
                "empty_fact" | "empty_note" if !i.path.is_empty() => self.remove_at(&i.xref, &i.path, &["NOTE"]),
                "empty_note" | "empty_family" | "unused_record" => self.delete(&i.xref).is_some(),
                "missing_backlink" => i.related.first().is_some_and(|f| self.add_backlink(&i.xref, f)),
                "broken_link" => i.related.first().is_some_and(|p| self.remove_pointers(&i.xref, p)),
                "moved_file" => i.related.first().is_some_and(|f| self.set_media_file(&i.xref, &i.path, f)),
                "missing_form" => self.infer_form(&i.xref, &i.path),
                "duplicate_media" => i.related.first().is_some_and(|keep| self.merge_duplicate_media(keep, &i.xref)),
                "duplicate_fact" => self.merge_repeated_fact(&i.xref, &i.path),
                "superseded_estimate" => self.delete_estimate(&i.xref, &i.path),
                "same_couple" => i.related.first().is_some_and(|keep| self.merge_families(keep, &i.xref).is_ok()),
                "stale_lead" => self.close_stale_lead(&i.xref, &i.path),
                "age_read_as_days" => self.read_age_in_years(&i.xref, &i.path),
                "url_in_page" => self.move_url_to_link(&i.xref, &i.path),
                "duplicate_source" => i.related.first().is_some_and(|keep| self.merge_sources(keep, &i.xref).is_ok()),
                "place_hierarchy" => match (&i.related[..], i.path.first()) {
                    ([parent, from, to], Some(&level)) => self.rename_jurisdiction(level, parent, from, to) > 0,
                    _ => false,
                },
                "unattached_file" => i.related.first().is_some_and(|f| {
                    self.media_for_file(f);
                    true
                }),
                _ => false,
            };
            if ok {
                done += 1;
                touched.insert(i.xref.clone());
                if matches!(i.code, "duplicate_fact" | "superseded_estimate" | "same_couple" | "duplicate_source") {
                    merged
                        .extend(std::iter::once(&i.xref).chain(&i.related).filter(|x| self.get(x).is_some()).cloned());
                }
            }
        }
        // A merge can give a lead's record its citation (two families of a couple, the lead in one
        // and the cited marriage in the other): those leads close in the same pass.
        if !merged.is_empty() {
            done += self.close_found_leads(&merged);
        }
        for x in touched {
            if let Some(r) = self.get_mut(&x) {
                r.touch();
            }
        }
        done
    }

    /// Merges the vital event at `path` into the first earlier one of the same kind it can be: the
    /// more precise date and place, the citations, notes and media of both. Later positions are
    /// merged first by [`Gedcom::fix_issues`], so a third birth joins the first like the second.
    fn merge_repeated_fact(&mut self, xref: &str, path: &[usize]) -> bool {
        let &[i] = path else { return false };
        let Some(r) = self.get_mut(xref) else { return false };
        let Some(e) = r.children.get(i).filter(|e| ONCE.contains(&e.tag.as_str())).cloned() else { return false };
        let Some(j) = r.children[..i]
            .iter()
            .position(|o| o.tag == e.tag && o.child_val("TYPE") == e.child_val("TYPE") && same_event(o, &e))
        else {
            return false;
        };
        r.children[j] = crate::merge::combine(&r.children[j], &e);
        r.children.remove(i);
        true
    }

    /// Deletes the estimated birth or death at `path` when an exact baptism or burial still makes it
    /// useless; its citations, notes and media go to that event.
    fn delete_estimate(&mut self, xref: &str, path: &[usize]) -> bool {
        let &[i] = path else { return false };
        let Some(r) = self.get_mut(xref) else { return false };
        let Some(e) = r.children.get(i).cloned() else { return false };
        let Some((j, _)) = superseding(r, &e) else { return false };
        for c in e.children.iter().filter(|c| !matches!(c.tag.as_str(), "DATE" | "PLAC")) {
            if !r.children[j].children.contains(c) {
                r.children[j].insert_child(c.clone());
            }
        }
        r.children.remove(i);
        true
    }

    /// Takes the web address out of the reference of the citation at `path`, and makes it a web
    /// link of the cited source, titled with the source and the reference, as a proposal does.
    fn move_url_to_link(&mut self, xref: &str, path: &[usize]) -> bool {
        let Some(c) = self.get(xref).and_then(|r| at_path(r, path)).filter(|c| c.tag == "SOUR") else { return false };
        let (Some(source), Some(page)) = (c.pointer().map(str::to_string), c.child_val("PAGE")) else { return false };
        let (rest, Some(url)) = crate::weblink::split_url(page) else { return false };
        let title =
            [self.get(&source).and_then(|s| s.child("TITL")).map(|t| t.text()).unwrap_or_default(), rest.clone()]
                .into_iter()
                .filter(|s| !s.trim().is_empty())
                .collect::<Vec<_>>()
                .join(", ");
        if self.add_web_link(&source, &url, &title).is_err() {
            return false;
        }
        let Some(r) = self.get_mut(xref) else { return false };
        let Some(c) = path.iter().try_fold(r, |n, &i| n.children.get_mut(i)) else { return false };
        if rest.is_empty() {
            c.children.retain(|p| p.tag != "PAGE");
        } else {
            c.set_child_val("PAGE", &rest);
        }
        true
    }

    /// Reads in years the age in days at `path` (an individual event, or a spouse of a family
    /// event) when it is still the age in years the dates give.
    fn read_age_in_years(&mut self, xref: &str, path: &[usize]) -> bool {
        let Some(r) = self.get(xref) else { return false };
        let (node, birth) = match path {
            [i] if r.tag == "INDI" => (r.children.get(*i), check::life(r).birth),
            [i, j] if r.tag == "FAM" => {
                let role = r.children.get(*i).and_then(|e| e.children.get(*j));
                let person = role.and_then(|n| r.child(&n.tag)).and_then(|n| n.pointer());
                (role, person.and_then(|p| self.get(p)).and_then(|p| check::life(p).birth))
            }
            _ => return false,
        };
        let date = match path {
            [i, _] => r.children.get(*i).and_then(|e| e.child_val("DATE")),
            _ => node.and_then(|n| n.child_val("DATE")),
        };
        let (Some(node), Some(birth)) = (node, birth) else { return false };
        let Some(n) = days_as_years(node.child_val("AGE"), date, &birth) else { return false };
        let Some(r) = self.get_mut(xref) else { return false };
        let node = match path {
            [i] => &mut r.children[*i],
            [i, j] => &mut r.children[*i].children[*j],
            _ => return false,
        };
        node.set_child_val("AGE", &format!("{n}y"));
        true
    }

    /// Closes as found the lead at `path` when its record is still cited.
    fn close_stale_lead(&mut self, xref: &str, path: &[usize]) -> bool {
        let &[i] = path else { return false };
        self.stale_leads().iter().any(|(o, at, _)| o == xref && *at == i) && self.close_lead_at(xref, i)
    }

    /// Removes the substructure at `path` if it is indeed an event or one of the `also` tags.
    fn remove_at(&mut self, xref: &str, path: &[usize], also: &[&str]) -> bool {
        let Some((last, parents)) = path.split_last() else { return false };
        let Some(mut n) = self.get_mut(xref) else { return false };
        for &i in parents {
            let Some(c) = n.children.get_mut(i) else { return false };
            n = c;
        }
        let ok = n.children.get(*last).is_some_and(|c| event_label(&c.tag).is_some() || also.contains(&c.tag.as_str()));
        if ok {
            n.children.remove(*last);
        }
        ok
    }

    /// Adds the individual to the family they cite without it mentioning them.
    pub fn add_backlink(&mut self, indi: &str, fam: &str) -> bool {
        let Some(ind) = self.get(indi) else { return false };
        let p = format!("@{indi}@");
        let as_child = ind.children_with("FAMC").any(|n| n.pointer() == Some(fam));
        let as_spouse = ind.children_with("FAMS").any(|n| n.pointer() == Some(fam));
        let sex = ind.child_val("SEX").unwrap_or("").to_string();
        let Some(f) = self.get_mut(fam) else { return false };
        if f.children.iter().any(|c| c.value.as_deref() == Some(p.as_str())) {
            return false;
        }
        let tag = if as_child {
            "CHIL"
        } else if as_spouse {
            match (sex.as_str(), f.child("HUSB").is_some(), f.child("WIFE").is_some()) {
                ("F", _, false) => "WIFE",
                ("M", false, _) => "HUSB",
                (_, false, _) => "HUSB",
                (_, _, false) => "WIFE",
                _ => return false,
            }
        } else {
            return false;
        };
        f.insert_child(Node::with_value(tag, p));
        true
    }

    /// The `FILE` at `path` in the media (position among its substructures).
    fn media_file_at(&mut self, media: &str, path: &[usize]) -> Option<&mut Node> {
        let [i] = path else { return None };
        let m = self.get_mut(media).filter(|m| m.tag == "OBJE")?;
        m.children.get_mut(*i).filter(|f| f.tag == "FILE")
    }

    /// Changes the path of a media file (file moved or found by hand) and its format.
    pub fn set_media_file(&mut self, media: &str, path: &[usize], value: &str) -> bool {
        let Some(f) = self.media_file_at(media, path) else { return false };
        f.value = Some(value.to_string());
        f.set_child_val("FORM", mime_for(value));
        true
    }

    /// Infers `FORM` from the file extension.
    fn infer_form(&mut self, media: &str, path: &[usize]) -> bool {
        let Some(f) = self.media_file_at(media, path) else { return false };
        if f.child("FORM").is_some() {
            return false;
        }
        let form = mime_for(f.val());
        f.set_child_val("FORM", form);
        true
    }

    /// Merges media `dup` into `keep` (same file): links to `dup` point to `keep`, its notes and
    /// sources are added to it, then `dup` is deleted.
    pub fn merge_duplicate_media(&mut self, keep: &str, dup: &str) -> bool {
        if keep == dup || self.get(keep).is_none_or(|n| n.tag != "OBJE") {
            return false;
        }
        let Some(src) = self.get(dup).filter(|n| n.tag == "OBJE").cloned() else { return false };
        let target = self.get_mut(keep).unwrap();
        for c in src.children.iter().filter(|c| !matches!(c.tag.as_str(), "FILE" | "CREA" | "CHAN")) {
            if !target.children.contains(c) {
                target.insert_child(c.clone());
            }
        }
        target.touch();
        let p = format!("@{keep}@");
        self.rewrite_links(
            dup,
            |l| {
                l.value = Some(p.clone());
                vec![]
            },
            &[keep],
        );
        self.delete(dup).is_some()
    }

    /// In the places whose level `level` is `parent`, replaces `from` with `to` at the next level.
    /// Returns the number of places renamed.
    pub fn rename_jurisdiction(&mut self, level: usize, parent: &str, from: &str, to: &str) -> usize {
        let mut n = 0;
        for p in self.places() {
            let l = levels(&p.name);
            if l.get(level).is_some_and(|x| sort_key(x) == sort_key(parent)) && l.get(level + 1) == Some(&from) {
                let mut new: Vec<&str> = l.clone();
                new[level + 1] = to;
                let new = new.join(", ");
                let (lat, long) = (p.latitude.clone().unwrap_or_default(), p.longitude.clone().unwrap_or_default());
                self.update_place(&p.name, &new, &lat, &long);
                n += 1;
            }
        }
        n
    }

    /// Removes from the record the structures that point to `target`.
    fn remove_pointers(&mut self, xref: &str, target: &str) -> bool {
        let p = format!("@{target}@");
        let Some(r) = self.get_mut(xref) else { return false };
        fn strip(n: &mut Node, p: &str) -> usize {
            let before = n.children.len();
            n.children.retain(|c| c.value.as_deref() != Some(p));
            before - n.children.len() + n.children.iter_mut().map(|c| strip(c, p)).sum::<usize>()
        }
        strip(r, &p) > 0
    }
}
