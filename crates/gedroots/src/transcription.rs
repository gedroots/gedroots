//! Transcribe Image in the record editor: the local model (downloaded once), run off the main
//! thread, and the names of the open tree that a doubtful word may be.
//!
//! The model stays loaded once used (about 1.5 GB of memory): loading it takes a few seconds and
//! a person transcribing usually goes on with the next record.

use gedcom::{Gedcom, Individual, RecordKind};
use gedroots_transcribe::{Engine, LIGHTON_OCR, Lexicon, Region, Transcription};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub use gedroots_transcribe::{CHECK_BELOW, Error};

/// The engine, loaded on first use and kept.
static ENGINE: Mutex<Option<Engine>> = Mutex::new(None);

/// Whether this computer can transcribe (see [`gedroots_transcribe::supported`]).
pub fn supported() -> bool {
    gedroots_transcribe::supported()
}

/// Whether the model is on this computer.
pub fn installed() -> bool {
    LIGHTON_OCR.installed().is_some()
}

/// Size of the model to download, in bytes.
pub fn download_size() -> u64 {
    LIGHTON_OCR.size()
}

/// Where a transcription is, read by the view while it runs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Phase {
    /// Bytes received of the total.
    Downloading(u64, u64),
    #[default]
    Loading,
    /// Strip being read (from 0) and number of strips.
    Reading(usize, usize),
}

/// A transcription in progress: shared with the thread doing it.
#[derive(Clone, Default)]
pub struct Job {
    pub cancel: Arc<AtomicBool>,
    pub phase: Arc<Mutex<Phase>>,
}

impl Job {
    pub fn phase(&self) -> Phase {
        *self.phase.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn set(&self, phase: Phase) {
        *self.phase.lock().unwrap_or_else(|e| e.into_inner()) = phase;
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Downloads the model if needed, loads it, and reads `image` (or `region` of it). Blocking:
    /// run it off the main thread. The doubtful words close to a name of `names` are scored
    /// against those names too (see [`Engine::candidates`]).
    pub fn run(&self, image: PathBuf, region: Option<Region>, names: Lexicon) -> Result<Transcription, Error> {
        let (weights, projector) = match LIGHTON_OCR.installed() {
            Some(paths) => paths,
            None => LIGHTON_OCR.download(&self.cancel, |done, total| self.set(Phase::Downloading(done, total)))?,
        };
        let picture = image::open(&image).map_err(|e| Error::Engine(e.to_string()))?;
        let mut guard = ENGINE.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            self.set(Phase::Loading);
            *guard = Some(Engine::load(&weights, &projector)?);
        }
        let engine = guard.as_mut().expect("loaded above");
        engine.candidates = (!names.is_empty()).then(|| {
            let names = names.clone();
            Box::new(move |word: &str| names.close(word)) as Box<gedroots_transcribe::Candidates>
        });
        if self.cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        self.set(Phase::Reading(0, 1));
        let text = engine.transcribe(&picture, region, &self.cancel, |p| self.set(Phase::Reading(p.strip, p.strips)));
        if self.cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        text
    }
}

/// A name of the tree that a doubtful word may be.
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub name: String,
    /// A person of this record bears it.
    pub in_record: bool,
    /// Individuals and places of the tree that bear it.
    pub uses: usize,
}

/// The names of the open tree, the record's people first: what the doubtful words are compared
/// with.
#[derive(Clone, Default)]
pub struct TreeNames {
    lexicon: Lexicon,
    record: Vec<String>,
    uses: HashMap<String, usize>,
}

impl TreeNames {
    /// `record`: the names of the record's people (typed or linked).
    pub fn new(ged: &Gedcom, record: Vec<String>) -> Self {
        let mut uses: HashMap<String, usize> = HashMap::new();
        let mut add = |name: &str, n: usize| {
            for word in name.split([' ', ',']) {
                let word = word.trim_matches(|c: char| !c.is_alphabetic());
                if word.chars().count() >= 4 {
                    *uses.entry(word.to_owned()).or_default() += n;
                }
            }
        };
        for node in ged.records_of(RecordKind::Individual) {
            let person = Individual::new(node);
            for form in person.names() {
                add(&form.surname, 1);
                add(&form.given, 1);
            }
        }
        for place in ged.places() {
            for part in place.parts() {
                add(part, place.records.len().max(1));
            }
        }
        let mut tree: Vec<(&String, &usize)> = uses.iter().collect();
        tree.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        let lexicon = Lexicon::new(record.iter().cloned().chain(tree.into_iter().map(|(n, _)| n.clone())));
        let record = record
            .iter()
            .flat_map(|n| n.split([' ', ',']))
            .map(|w| w.trim_matches(|c: char| !c.is_alphabetic()).to_owned())
            .filter(|w| !w.is_empty())
            .collect();
        Self { lexicon, record, uses }
    }

    pub fn lexicon(&self) -> Lexicon {
        self.lexicon.clone()
    }

    /// The names `word` may be: the record's people's first (allowing a letter more of difference,
    /// since they are expected here), then the closest of the tree, the most used first.
    pub fn suggest(&self, word: &str) -> Vec<Suggestion> {
        let core = word.trim_matches(|c: char| !c.is_alphabetic());
        let folded = gedroots_transcribe::fold(core);
        let len = folded.chars().count();
        let mut names: Vec<String> = self
            .record
            .iter()
            .filter(|n| n.as_str() != core && n.chars().count() >= 3)
            .filter(|n| gedroots_transcribe::distance(&gedroots_transcribe::fold(n), &folded) <= (len / 3).max(1))
            .cloned()
            .collect();
        names.dedup();
        for name in self.lexicon.close(core) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
            .into_iter()
            .take(4)
            .map(|name| Suggestion {
                in_record: self.record.contains(&name),
                uses: self.uses.get(&name).copied().unwrap_or(0),
                name,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::TreeNames;
    use gedcom::Gedcom;

    const TREE: &str = "0 HEAD\n1 GEDC\n2 VERS 7.0\n\
        0 @I1@ INDI\n1 NAME Jean /Dorme/\n1 BIRT\n2 PLAC Fontaine-Denis, Marne\n\
        0 @I2@ INDI\n1 NAME Prosper /Dorme/\n\
        0 @I3@ INDI\n1 NAME Louis /Morel/\n0 TRLR\n";

    #[test]
    fn record_people_first_then_the_tree() {
        let ged = Gedcom::parse(TREE).unwrap();
        let names = TreeNames::new(&ged, vec!["Goybit".into(), "Sapience".into()]);
        // A person of the record is offered even two letters away.
        let s = names.suggest("Guybis");
        assert_eq!(s.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Goybit"]);
        assert!(s[0].in_record);
        // The tree's names: one letter away, with how many bear them.
        let s = names.suggest("Dorne,");
        assert_eq!((s[0].name.as_str(), s[0].in_record, s[0].uses), ("Dorme", false, 2));
        assert_eq!(names.suggest("Fontaime-Denis")[0].name, "Fontaine-Denis");
        assert!(names.suggest("Guyot").is_empty());
    }
}
