//! Media attachments, for the “Media” window: what the gallery of an individual, a family, an event
//! or a source shows, and where a media imported or linked from it is attached.
//!
//! A media can be linked:
//! - to a record (`1 OBJE` under `INDI`, `FAM`, `SOUR`): portrait, family photo, image of a source
//!   that contains only one record;
//! - to an event (`2 OBJE` under `BIRT`, `MARR`…): announcement, photo;
//! - to a record of a source: `OBJE` under each citation of the record (same `PAGE` and same date),
//!   and on the source, as record entry does.
//!
//! The file name (File Settings › Media) is then inferred from these links, see
//! [`crate::media_naming`].

use std::collections::HashSet;

use crate::document::Gedcom;
use crate::model::{Event, Media, event_label};
use crate::node::Node;
use crate::vital_record::{VitalRecordKey, key_of};

/// Where a media is linked.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum MediaHost {
    /// `OBJE` at level 1 of an individual, a family or a source.
    Record(String),
    /// `OBJE` under event `ix` of `owner`.
    Event { owner: String, ix: usize },
    /// `OBJE` under the citations of a record of the source.
    VitalRecord { source: String, key: VitalRecordKey },
}

/// What the gallery is opened for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GalleryTarget {
    Record(String),
    Event { owner: String, ix: usize },
}

/// A group of the gallery: an event, a record, the portraits…
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GalleryGroup {
    pub title: String,
    pub subtitle: String,
    /// Where a file dropped on the group is attached (`None`: read-only group).
    pub host: Option<MediaHost>,
    /// Media of the group, with the link to undo to detach them.
    pub items: Vec<(String, MediaHost)>,
}

fn ptrs(n: &Node) -> Vec<String> {
    n.children.iter().filter(|c| c.tag == "OBJE").filter_map(|c| c.pointer()).map(str::to_string).collect()
}

fn is_event(n: &Node) -> bool {
    event_label(&n.tag).is_some()
}

impl Gedcom {
    /// Local media (not a web page).
    fn is_file_media(&self, m: &str) -> bool {
        self.get(m).is_some_and(|n| n.tag == "OBJE" && !Media::new(n).is_web())
    }

    /// Citations of the source in individuals and families (level 1 or under an event), with their
    /// record.
    fn source_citations(&self, source: &str) -> Vec<(&Node, VitalRecordKey)> {
        let p = format!("@{source}@");
        let mut out = Vec::new();
        for r in self.records.iter().filter(|r| r.tag == "INDI" || r.tag == "FAM") {
            for c in &r.children {
                if c.tag == "SOUR" && c.val() == p {
                    out.push((c, key_of(c)));
                } else {
                    for cc in c.children.iter().filter(|cc| cc.tag == "SOUR" && cc.val() == p) {
                        out.push((cc, key_of(cc)));
                    }
                }
            }
        }
        out
    }

    /// A “register” source contains several records, told apart by their reference (`PAGE`): its
    /// images are grouped by record. A source without a reference, or with only one, describes one
    /// record: simple gallery, images on the source (named after the event that cites it).
    pub fn is_register(&self, source: &str) -> bool {
        let mut pages: Vec<&str> = Vec::new();
        for (c, _) in self.source_citations(source) {
            let p = c.child_val("PAGE").unwrap_or("").trim();
            if !p.is_empty() && !pages.contains(&p) {
                pages.push(p);
                if pages.len() > 1 {
                    return true;
                }
            }
        }
        false
    }

    /// Where to attach the image of the record that `c` cites: its citations in a register,
    /// otherwise the source itself.
    fn cited_vital_record_host(&self, source: &str, c: &Node) -> MediaHost {
        if self.is_register(source) {
            MediaHost::VitalRecord { source: source.to_string(), key: key_of(c) }
        } else {
            MediaHost::Record(source.to_string())
        }
    }

    /// Media of a record: those of its citations.
    fn vital_record_media(&self, source: &str, key: &VitalRecordKey) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for (c, k) in self.source_citations(source) {
            if &k == key {
                for m in ptrs(c) {
                    if !out.contains(&m) && self.is_file_media(&m) {
                        out.push(m);
                    }
                }
            }
        }
        out
    }

    /// Media held by the source that no record claims (cover, indexes…).
    fn loose_source_media(&self, source: &str) -> Vec<String> {
        let claimed: HashSet<String> = self.source_citations(source).into_iter().flat_map(|(c, _)| ptrs(c)).collect();
        let mut out: Vec<String> = Vec::new();
        for m in self.get(source).map(ptrs).unwrap_or_default() {
            if !claimed.contains(&m) && !out.contains(&m) && self.is_file_media(&m) {
                out.push(m);
            }
        }
        out
    }

    /// Media of an event: its own, those of the records it cites, then those held by the cited
    /// sources (except those of another record of a register).
    fn event_groups(&self, owner: &str, ix: usize, e: &Node) -> Vec<GalleryGroup> {
        let mut groups = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for c in e.children.iter().filter(|c| c.tag == "SOUR") {
            let Some(s) = c.pointer() else { continue };
            if self.get(s).is_none_or(|n| n.tag != "SOUR") {
                continue;
            }
            let key = key_of(c);
            let vital_record = MediaHost::VitalRecord { source: s.to_string(), key: key.clone() };
            let mut items: Vec<(String, MediaHost)> = Vec::new();
            for m in self.vital_record_media(s, &key) {
                if seen.insert(m.clone()) {
                    items.push((m, vital_record.clone()));
                }
            }
            let host = self.cited_vital_record_host(s, c);
            let carried = if self.is_register(s) {
                self.loose_source_media(s)
            } else {
                self.get(s).map(ptrs).unwrap_or_default().into_iter().filter(|m| self.is_file_media(m)).collect()
            };
            for m in carried {
                if seen.insert(m.clone()) {
                    items.push((m, MediaHost::Record(s.to_string())));
                }
            }
            groups.push(GalleryGroup {
                title: self.record_label(s),
                subtitle: key.page.clone(),
                host: Some(host),
                items,
            });
        }
        let own: Vec<(String, MediaHost)> = ptrs(e)
            .into_iter()
            .filter(|m| self.is_file_media(m) && seen.insert(m.clone()))
            .map(|m| (m, MediaHost::Event { owner: owner.to_string(), ix }))
            .collect();
        // A sourced event files its media under the record: the event's own group only appears if
        // it already holds media.
        if !own.is_empty() || groups.is_empty() {
            groups.insert(
                0,
                GalleryGroup {
                    title: "Événement".into(),
                    subtitle: String::new(),
                    host: Some(MediaHost::Event { owner: owner.to_string(), ix }),
                    items: own,
                },
            );
        }
        groups
    }

    /// Short title of an event: “Birth · 1 Oct 1902”.
    pub fn event_heading(&self, owner: &str, ix: usize) -> String {
        let Some(e) = self.get(owner).and_then(|n| n.children.get(ix)) else { return String::new() };
        let title = self.event_title(owner, ix).unwrap_or_default();
        match (Event { node: e }).date() {
            Some(d) => format!("{title} · {}", d.display()),
            None => title,
        }
    }

    /// Groups of the gallery, from the most direct to the most distant. Empty groups are kept when
    /// files can be dropped on them (event, record).
    pub fn gallery(&self, target: &GalleryTarget) -> Vec<GalleryGroup> {
        match target {
            GalleryTarget::Event { owner, ix } => {
                let Some(e) = self.get(owner).and_then(|n| n.children.get(*ix)).filter(|e| is_event(e)) else {
                    return Vec::new();
                };
                self.event_groups(owner, *ix, e)
            }
            GalleryTarget::Record(x) => {
                let Some(n) = self.get(x) else { return Vec::new() };
                match n.tag.as_str() {
                    "SOUR" => self.source_groups(x),
                    "INDI" | "FAM" => self.person_groups(x, n),
                    _ => Vec::new(),
                }
            }
        }
    }

    fn source_groups(&self, source: &str) -> Vec<GalleryGroup> {
        let host = MediaHost::Record(source.to_string());
        if !self.is_register(source) {
            let mut items: Vec<(String, MediaHost)> = Vec::new();
            let mut seen = HashSet::new();
            for (c, k) in self.source_citations(source) {
                for m in ptrs(c) {
                    if self.is_file_media(&m) && seen.insert(m.clone()) {
                        items.push((m, MediaHost::VitalRecord { source: source.to_string(), key: k.clone() }));
                    }
                }
            }
            for m in self.get(source).map(ptrs).unwrap_or_default() {
                if self.is_file_media(&m) && seen.insert(m.clone()) {
                    items.push((m, host.clone()));
                }
            }
            return vec![GalleryGroup { title: String::new(), subtitle: String::new(), host: Some(host), items }];
        }
        let mut groups = vec![GalleryGroup {
            title: t!("media_links.whole_register").into(),
            subtitle: String::new(),
            host: Some(host.clone()),
            items: self.loose_source_media(source).into_iter().map(|m| (m, host.clone())).collect(),
        }];
        for vital_record in self.vital_records(source) {
            let key = vital_record.original.clone().unwrap_or_default();
            let host = MediaHost::VitalRecord { source: source.to_string(), key: key.clone() };
            groups.push(GalleryGroup {
                title: vital_record.title(),
                subtitle: vital_record.subtitle(),
                host: Some(host.clone()),
                items: self.vital_record_media(source, &key).into_iter().map(|m| (m, host.clone())).collect(),
            });
        }
        groups
    }

    /// Individual or family: its media, those of its unions (individual), then event by event.
    /// Empty event groups are left out.
    fn person_groups(&self, x: &str, n: &Node) -> Vec<GalleryGroup> {
        let mut seen: HashSet<String> = HashSet::new();
        let host = MediaHost::Record(x.to_string());
        let own: Vec<(String, MediaHost)> = ptrs(n)
            .into_iter()
            .filter(|m| self.is_file_media(m) && seen.insert(m.clone()))
            .map(|m| (m, host.clone()))
            .collect();
        let mut groups = vec![GalleryGroup {
            title: if n.tag == "INDI" {
                t!("media_links.portraits").into()
            } else {
                t!("media_links.union_photos").into()
            },
            subtitle: String::new(),
            host: Some(host),
            items: own,
        }];
        if n.tag == "INDI" {
            for f in n.children.iter().filter(|c| c.tag == "FAMS").filter_map(|c| c.pointer()) {
                let Some(fam) = self.get(f) else { continue };
                let host = MediaHost::Record(f.to_string());
                let items: Vec<(String, MediaHost)> = ptrs(fam)
                    .into_iter()
                    .filter(|m| self.is_file_media(m) && seen.insert(m.clone()))
                    .map(|m| (m, host.clone()))
                    .collect();
                if !items.is_empty() {
                    groups.push(GalleryGroup {
                        title: self.record_label(f),
                        subtitle: String::new(),
                        host: Some(host),
                        items,
                    });
                }
            }
        }
        // Events in chronological order, as in the record page.
        let events: Vec<(String, usize)> = if n.tag == "INDI" {
            self.person_events(x).into_iter().map(|e| (e.owner, e.index)).collect()
        } else {
            let mut evs = self.events_of(x);
            evs.sort_by_key(|(_, e)| e.date().map(|d| d.sort_key()).unwrap_or((i32::MAX, 0, 0)));
            evs.into_iter().map(|(ix, _)| (x.to_string(), ix)).collect()
        };
        for (o, ix) in events {
            let Some(e) = self.get(&o).and_then(|r| r.children.get(ix)) else { continue };
            let mut items: Vec<(String, MediaHost)> = Vec::new();
            for g in self.event_groups(&o, ix, e) {
                for (m, h) in g.items {
                    if seen.insert(m.clone()) {
                        items.push((m, h));
                    }
                }
            }
            if !items.is_empty() {
                groups.push(GalleryGroup {
                    title: self.event_heading(&o, ix),
                    subtitle: String::new(),
                    host: Some(MediaHost::Event { owner: o.clone(), ix }),
                    items,
                });
            }
        }
        groups
    }

    /// Where to attach a file imported or linked from the gallery, the default choice first: for an
    /// event, the record it cites, then the event, then the person or the union.
    pub fn media_hosts(&self, target: &GalleryTarget) -> Vec<(String, MediaHost)> {
        match target {
            GalleryTarget::Event { owner, ix } => {
                let Some(e) = self.get(owner).and_then(|n| n.children.get(*ix)).filter(|e| is_event(e)) else {
                    return Vec::new();
                };
                let mut out: Vec<(String, MediaHost)> = Vec::new();
                for c in e.children.iter().filter(|c| c.tag == "SOUR") {
                    let Some(s) = c.pointer().filter(|s| self.get(s).is_some_and(|n| n.tag == "SOUR")) else {
                        continue;
                    };
                    let host = self.cited_vital_record_host(s, c);
                    let label = match &host {
                        MediaHost::VitalRecord { key, .. } if !key.page.is_empty() => {
                            format!("{} · {}", self.record_label(s), key.page)
                        }
                        _ => self.record_label(s),
                    };
                    if !out.iter().any(|(_, h)| *h == host) {
                        out.push((label, host));
                    }
                }
                let what = self.event_title(owner, *ix).unwrap_or_default();
                out.push((
                    format!("L'événement {}", what.to_lowercase()),
                    MediaHost::Event { owner: owner.clone(), ix: *ix },
                ));
                out.push((self.record_label(owner), MediaHost::Record(owner.clone())));
                out
            }
            GalleryTarget::Record(x) => {
                let Some(n) = self.get(x) else { return Vec::new() };
                match n.tag.as_str() {
                    "SOUR" if self.is_register(x) => {
                        let mut out =
                            vec![(t!("media_links.whole_register").into_owned(), MediaHost::Record(x.clone()))];
                        for vital_record in self.vital_records(x) {
                            let key = vital_record.original.clone().unwrap_or_default();
                            out.push((vital_record.title(), MediaHost::VitalRecord { source: x.clone(), key }));
                        }
                        out
                    }
                    "INDI" | "FAM" => {
                        // The person, then each of their events, in chronological order. A sourced
                        // event offers the cited record (where its media goes by default), only
                        // once.
                        let mut out = vec![(self.record_label(x), MediaHost::Record(x.clone()))];
                        let events: Vec<(String, usize)> = if n.tag == "INDI" {
                            self.person_events(x).into_iter().map(|e| (e.owner, e.index)).collect()
                        } else {
                            self.events_of(x).into_iter().map(|(ix, _)| (x.clone(), ix)).collect()
                        };
                        for (owner, ix) in events {
                            let target = GalleryTarget::Event { owner: owner.clone(), ix };
                            if let Some((_, host)) = self.media_hosts(&target).into_iter().next()
                                && !out.iter().any(|(_, h)| *h == host)
                            {
                                let label = match &host {
                                    MediaHost::Event { .. } => self.event_heading(&owner, ix),
                                    MediaHost::VitalRecord { source, key } if !key.page.is_empty() => {
                                        format!("{} · {}", self.record_label(source), key.page)
                                    }
                                    MediaHost::VitalRecord { source: x, .. } | MediaHost::Record(x) => {
                                        self.record_label(x)
                                    }
                                };
                                out.push((label, host));
                            }
                        }
                        out
                    }
                    "SOUR" => vec![(self.record_label(x), MediaHost::Record(x.clone()))],
                    _ => Vec::new(),
                }
            }
        }
    }

    /// Links a media where `host` says (without duplicates).
    pub fn link_media(&mut self, host: &MediaHost, media: &str) -> Result<(), String> {
        if self.get(media).is_none_or(|m| m.tag != "OBJE") {
            return Err(t!("error.media_not_found").into());
        }
        match host {
            MediaHost::Record(x) => self.attach_media(x, media),
            MediaHost::Event { owner, ix } => self.attach_media_to_event(owner, *ix, media),
            MediaHost::VitalRecord { source, key } => {
                let p = format!("@{media}@");
                let sp = format!("@{source}@");
                let mut found = false;
                let cites = |c: &Node| c.tag == "SOUR" && c.val() == sp && key_of(c) == *key;
                let holds = |r: &Node| (r.tag == "INDI" || r.tag == "FAM") && r.any(&cites);
                for r in self.records_where_mut(holds) {
                    let mut touched = false;
                    for c in r.children.iter_mut() {
                        let mut targets: Vec<&mut Node> = Vec::new();
                        if cites(c) {
                            targets.push(c);
                        } else {
                            targets.extend(c.children.iter_mut().filter(|cc| cites(cc)));
                        }
                        for t in targets {
                            found = true;
                            if !t.children.iter().any(|o| o.tag == "OBJE" && o.val() == p) {
                                t.children.push(Node::with_value("OBJE", p.clone()));
                                touched = true;
                            }
                        }
                    }
                    if touched {
                        r.touch();
                    }
                }
                if !found {
                    return Err(t!("error.vital_record_not_found").into());
                }
                // As in record entry: the source holds the image too.
                self.attach_media(source, media)
            }
        }
    }

    /// Undoes the `host` → media link (the media stays in the file).
    pub fn unlink_media(&mut self, host: &MediaHost, media: &str) -> Result<(), String> {
        match host {
            MediaHost::Record(x) => {
                self.detach_media(x, media);
                Ok(())
            }
            MediaHost::Event { owner, ix } => self.detach_media_from_event(owner, *ix, media),
            MediaHost::VitalRecord { source, key } => {
                let p = format!("@{media}@");
                let sp = format!("@{source}@");
                let cites = |c: &Node| c.tag == "SOUR" && c.val() == sp && key_of(c) == *key;
                let holds = |r: &Node| (r.tag == "INDI" || r.tag == "FAM") && r.any(&cites);
                for r in self.records_where_mut(holds) {
                    let mut touched = false;
                    for c in r.children.iter_mut() {
                        let mut targets: Vec<&mut Node> = Vec::new();
                        if cites(c) {
                            targets.push(c);
                        } else {
                            targets.extend(c.children.iter_mut().filter(|cc| cites(cc)));
                        }
                        for t in targets {
                            let before = t.children.len();
                            t.children.retain(|o| !(o.tag == "OBJE" && o.val() == p));
                            touched |= t.children.len() != before;
                        }
                    }
                    if touched {
                        r.touch();
                    }
                }
                // The source keeps the image if another record still uses it.
                let still = self.source_citations(source).iter().any(|(c, _)| ptrs(c).iter().any(|m| m == media));
                if !still {
                    self.detach_media(source, media);
                }
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const G: &str = "0 HEAD\n1 GEDC\n2 VERS 7.0\n\
0 @I1@ INDI\n1 NAME Rémi /GUYOT/\n1 BIRT\n2 DATE 1 OCT 1902\n2 SOUR @S1@\n3 PAGE Acte n° 14\n1 OBJE @M1@\n\
0 @I2@ INDI\n1 NAME Marcel /HURAUX/\n1 BIRT\n2 DATE 3 OCT 1902\n2 SOUR @S1@\n3 PAGE Acte n° 15\n\
0 @I3@ INDI\n1 NAME Jeanne /DORME/\n1 DEAT\n2 SOUR @S2@\n2 OBJE @M4@\n\
0 @S1@ SOUR\n1 TITL Registre des naissances, 1902\n1 OBJE @M2@\n\
0 @S2@ SOUR\n1 TITL Acte de décès de Jeanne DORME\n1 OBJE @M3@\n\
0 @M1@ OBJE\n1 FILE Portraits/remi.jpg\n2 FORM image/jpeg\n\
0 @M2@ OBJE\n1 FILE couverture.jpg\n2 FORM image/jpeg\n\
0 @M3@ OBJE\n1 FILE deces.jpg\n2 FORM image/jpeg\n\
0 @M4@ OBJE\n1 FILE faire-part.jpg\n2 FORM image/jpeg\n\
0 @M5@ OBJE\n1 FILE nouveau.jpg\n2 FORM image/jpeg\n0 TRLR\n";

    fn ged() -> Gedcom {
        Gedcom::parse(G).unwrap()
    }

    fn key(page: &str) -> VitalRecordKey {
        VitalRecordKey { page: page.into(), date: String::new() }
    }

    #[test]
    fn register_media_go_to_the_vital_record_citations() {
        let mut g = ged();
        assert!(g.is_register("S1"));
        assert!(!g.is_register("S2"));
        let host = MediaHost::VitalRecord { source: "S1".into(), key: key("Acte n° 15") };
        g.link_media(&host, "M5").unwrap();
        let groups = g.gallery(&GalleryTarget::Record("S1".into()));
        assert_eq!(groups[0].title, "Whole Register");
        assert_eq!(groups[0].items, vec![("M2".to_string(), MediaHost::Record("S1".into()))]);
        let act15 = groups.iter().find(|gr| gr.subtitle.contains("15") || gr.title.contains("15"));
        assert!(act15.is_some_and(|gr| gr.items == vec![("M5".to_string(), host.clone())]));
        // Gallery of Paul's event: not the image of record no. 15.
        let ev = g.gallery(&GalleryTarget::Event { owner: "I1".into(), ix: 1 });
        assert!(!ev.iter().flat_map(|gr| &gr.items).any(|(m, _)| m == "M5"));
        g.unlink_media(&host, "M5").unwrap();
        assert!(!g.get("S1").unwrap().children.iter().any(|c| c.val() == "@M5@"));
    }

    #[test]
    fn event_gallery_and_default_host() {
        let g = ged();
        let t = GalleryTarget::Event { owner: "I3".into(), ix: 1 };
        let groups = g.gallery(&t);
        assert_eq!(groups[0].items, vec![("M4".to_string(), MediaHost::Event { owner: "I3".into(), ix: 1 })]);
        assert_eq!(groups[1].items, vec![("M3".to_string(), MediaHost::Record("S2".into()))]);
        // Source of a single record: the image goes on the source.
        let hosts = g.media_hosts(&t);
        assert_eq!(hosts[0].1, MediaHost::Record("S2".into()));
        assert_eq!(hosts.last().unwrap().1, MediaHost::Record("I3".into()));
        // Gallery of the person: portrait, then the event.
        let p = g.gallery(&GalleryTarget::Record("I1".into()));
        assert_eq!(p[0].items[0].0, "M1");
        let d = g.gallery(&GalleryTarget::Record("I3".into()));
        assert_eq!(d.iter().flat_map(|gr| gr.items.iter().map(|(m, _)| m.clone())).collect::<Vec<_>>(), ["M4", "M3"]);
    }

    #[test]
    fn person_hosts_offer_the_cited_vital_records() {
        let g = ged();
        let hosts: Vec<(String, MediaHost)> = g.media_hosts(&GalleryTarget::Record("I1".into()));
        assert_eq!(hosts[0].1, MediaHost::Record("I1".into()));
        assert_eq!(hosts[1].1, MediaHost::VitalRecord { source: "S1".into(), key: key("Acte n° 14") });
        assert_eq!(hosts[1].0, "Registre des naissances, 1902 · Acte n° 14");
        // Sourced event without its own media: only the record's group.
        let ev = g.gallery(&GalleryTarget::Event { owner: "I1".into(), ix: 1 });
        assert!(ev.iter().all(|gr| gr.title != "Événement"));
    }
}
