//! Runs the real model. Ignored by default (it needs the 1.1 GB model):
//! `GEDROOTS_TRANSCRIBE_MODEL_DIR=… cargo test --release -p gedroots-transcribe -- --ignored`
//!
//! The fixture is a column of *Le Messager* (Lewiston, Maine), 2 August 1906,
//! public domain, from the Library of Congress's Chronicling America.

use std::sync::atomic::AtomicBool;

use gedroots_transcribe::{Engine, LIGHTON_OCR};

#[test]
#[ignore = "needs the model, see the file header"]
fn reads_a_newspaper_column() {
    let (weights, projector) = LIGHTON_OCR.installed().expect("no model: set GEDROOTS_TRANSCRIBE_MODEL_DIR");
    let mut engine = Engine::load(&weights, &projector).unwrap();
    let image = image::open(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/marriages-1906.jpg")).unwrap();
    let text = engine.transcribe(&image, None, &AtomicBool::new(false), |_| {}).unwrap();
    for name in ["Louis Foisy", "Edouard Côté", "Georgiana Blais", "Amanda Dulac", "Lewiston"] {
        assert!(text.text.contains(name), "{name} not in:\n{}", text.text);
    }
    assert!(!text.truncated);
    // Every word has a confidence, and most of a clean print are sure.
    let sure = text.words.iter().filter(|w| w.confidence >= 0.6).count();
    assert!(sure * 10 >= text.words.len() * 9, "{sure} of {}", text.words.len());
}
