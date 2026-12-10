//! The views an agent opens in its Archives tabs, noted by GEDRoots in the research log of the
//! lead it works on ([`gedcom::leads::LogKind::Views`]), whatever the agent notes itself: the
//! next search, the user's or any agent's, starts after them.
//!
//! The lead of a view is, in this order: the lead of its tab (opened with `browse`'s `person` and
//! `goal`); the lead of the person the agent reads (their sheet, their research), when the
//! register's title names its kind or the person has a single lead open; the lead the agent last
//! noted on. Otherwise the views wait, in memory only, for the lead the agent names next (a note,
//! a proposed record).
//!
//! Once a tab's register has a lead, the next views of that register in that tab go to the same
//! lead: subagents share their agent's name, so what one of them reads or notes meanwhile does not
//! move the views of another one's tab.

use super::*;
use crate::agent::Viewed;
use gedcom::leads::Goal;
use gedcom::research::current_year;
use gedcom::research_log::TaskState;

/// Views kept for a lead not known yet, by agent: past this, the oldest are dropped.
const UNPLACED: usize = 400;

impl Workspace {
    /// An agent read a view in its Archives tab: noted in its lead's log, or kept until the agent
    /// names its lead.
    pub(super) fn agent_viewed(&mut self, agent: &str, v: Viewed, cx: &mut Context<Self>) {
        let tab = (agent.to_string(), v.tab.clone());
        match pinned(&self.research.tab_leads, agent, &v).or_else(|| self.lead_of_view(agent, &v)) {
            Some(key) => {
                self.research.tab_leads.insert(tab, (v.register.clone(), key.clone()));
                self.note_views(agent, &key, vec![v], cx)
            }
            None => {
                let kept = self.research.unplaced.entry(agent.to_string()).or_default();
                kept.push(v);
                if kept.len() > UNPLACED {
                    kept.remove(0);
                }
            }
        }
    }

    /// The agent named a lead (a note, a proposed record): the views it read without a lead, of
    /// a register of that kind, go to it.
    pub(super) fn place_views(&mut self, agent: &str, key: &str, cx: &mut Context<Self>) {
        let Some(goal) = key_goal(key) else { return };
        let Some(kept) = self.research.unplaced.get_mut(agent) else { return };
        let (fit, rest): (Vec<Viewed>, Vec<Viewed>) = kept.drain(..).partition(|v| v.goal.is_none_or(|g| g == goal));
        *kept = rest;
        if !fit.is_empty() {
            self.note_views(agent, key, fit, cx);
        }
    }

    fn lead_of_view(&self, agent: &str, v: &Viewed) -> Option<String> {
        if let Some(key) = &v.lead {
            return Some(key.clone());
        }
        let live = self.research.live.get(agent)?;
        let g = &self.doc.as_ref()?.ged;
        let fits = |key: &str| key_goal(key).is_some_and(|goal| v.goal.is_none_or(|g| g == goal));
        // The lead it noted on, while it still reads that lead's person.
        let noted = live.lead.as_deref().filter(|k| fits(k));
        if let (Some(key), Some(person)) = (noted, live.person.as_deref())
            && key_is_about(g, key, person)
        {
            return Some(key.to_string());
        }
        // The person it reads: their lead of the register's kind, or their only lead open.
        if let Some(person) = live.person.as_deref() {
            let open: Vec<String> = g
                .leads_of(person, current_year())
                .into_iter()
                .filter(|l| !matches!(l.state, TaskState::Found | TaskState::Ignored))
                .map(|l| super::research::lead_key(&l))
                .collect();
            let of_kind: Vec<&String> = open.iter().filter(|k| fits(k)).collect();
            match (v.goal, of_kind.as_slice(), open.as_slice()) {
                (Some(_), [one], _) => return Some((*one).clone()),
                (None, _, [one]) => return Some(one.clone()),
                _ => {}
            }
        }
        noted.map(str::to_string)
    }

    /// Writes the views in the lead's log, one entry per register (no undo point: the log of
    /// what was read, like the agent's own notes; saved with the file).
    fn note_views(&mut self, agent: &str, key: &str, views: Vec<Viewed>, cx: &mut Context<Self>) {
        let (Some((owner, _)), Some(goal)) = (key.split_once('|'), key_goal(key)) else { return };
        let Some(doc) = &mut self.doc else { return };
        let mut by_register: Vec<(String, Vec<u32>, String)> = Vec::new();
        for v in views {
            match by_register.iter_mut().find(|(r, _, _)| *r == v.register) {
                Some((_, nums, url)) => {
                    nums.extend(v.view);
                    *url = v.url;
                }
                None => by_register.push((v.register, v.view.into_iter().collect(), v.url)),
            }
        }
        let mut changed = false;
        for (register, nums, url) in by_register {
            changed |= doc.ged.note_views(owner, goal, &register, &nums, &url, agent);
        }
        if changed {
            doc.dirty = true;
            self.rebuild_rows(cx);
            cx.notify();
        }
    }
}

/// The lead the tab's register was read for so far, when the tab was not opened for a lead.
fn pinned(tab_leads: &TabLeads, agent: &str, v: &Viewed) -> Option<String> {
    match (&v.lead, tab_leads.get(&(agent.to_string(), v.tab.clone()))) {
        (None, Some((register, key))) if *register == v.register => Some(key.clone()),
        _ => None,
    }
}

pub(super) type TabLeads = std::collections::HashMap<(String, String), (String, String)>;

/// `I5|DEAT` → death.
fn key_goal(key: &str) -> Option<Goal> {
    key.split_once('|').and_then(|(_, tag)| Goal::from_tag(tag))
}

/// The lead `key` is about `person` (theirs, or their marriage's).
fn key_is_about(g: &gedcom::Gedcom, key: &str, person: &str) -> bool {
    let Some((owner, _)) = key.split_once('|') else { return false };
    owner == person || g.family(owner).is_some_and(|f| f.husband() == Some(person) || f.wife() == Some(person))
}

#[cfg(test)]
mod tests {
    use super::{TabLeads, Viewed, pinned};

    fn view(tab: &str, register: &str, lead: Option<&str>) -> Viewed {
        Viewed {
            lead: lead.map(str::to_string),
            tab: tab.into(),
            register: register.into(),
            goal: None,
            view: Some(3),
            url: String::new(),
        }
    }

    #[test]
    fn a_tab_keeps_the_lead_of_its_register() {
        let mut leads = TabLeads::new();
        leads.insert(("Claude Code".into(), "t1".into()), ("AD35 · Rennes deaths".into(), "I1|DEAT".into()));
        // Another subagent noting on another lead meanwhile does not move t1's views.
        let v = view("t1", "AD35 · Rennes deaths", None);
        assert_eq!(pinned(&leads, "Claude Code", &v).as_deref(), Some("I1|DEAT"));
        // Another register, another tab, another agent, or a tab opened for a lead: not pinned.
        assert_eq!(pinned(&leads, "Claude Code", &view("t1", "AD35 · Rennes births", None)), None);
        assert_eq!(pinned(&leads, "Claude Code", &view("t2", "AD35 · Rennes deaths", None)), None);
        assert_eq!(pinned(&leads, "Codex", &v), None);
        assert_eq!(pinned(&leads, "Claude Code", &view("t1", "AD35 · Rennes deaths", Some("I2|DEAT"))), None);
    }
}
