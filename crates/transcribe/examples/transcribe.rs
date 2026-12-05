//! Transcribes an image from the command line, marking the words to check:
//! `cargo run --release -p gedroots-transcribe --example transcribe -- act.jpg [x y width height]`
//!
//! Downloads the model on first run, unless `GEDROOTS_TRANSCRIBE_MODEL_DIR` names
//! a folder that holds it. `UPSCALE=1` enlarges small images first (see
//! `Engine::upscale`). `LEXICON=names.json` (a JSON object whose keys are names)
//! stands in for the open tree: doubtful words close to one of its names are
//! re-scored against them (`Engine::candidates`).

use std::sync::atomic::AtomicBool;
use std::time::Instant;

use gedroots_transcribe::{CHECK_BELOW, Engine, LIGHTON_OCR, Region};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = args.first().ok_or("usage: transcribe IMAGE [X Y WIDTH HEIGHT]")?;
    let region = match args[1..] {
        [ref x, ref y, ref width, ref height] => {
            Some(Region { x: x.parse()?, y: y.parse()?, width: width.parse()?, height: height.parse()? })
        }
        _ => None,
    };
    let cancel = AtomicBool::new(false);
    let (weights, projector) = match LIGHTON_OCR.installed() {
        Some(paths) => paths,
        None => LIGHTON_OCR.download(&cancel, |done, total| {
            eprint!("\rdownloading the model: {} %", done * 100 / total.max(1));
        })?,
    };
    let start = Instant::now();
    let mut engine = Engine::load(&weights, &projector)?;
    engine.upscale = std::env::var_os("UPSCALE").is_some();
    if let Some(path) = std::env::var_os("LEXICON") {
        let lexicon: std::collections::HashMap<String, u32> = serde_json::from_str(&std::fs::read_to_string(path)?)?;
        let names: Vec<(String, String)> =
            lexicon.into_keys().filter(|n| n.chars().count() >= 4 && !n.contains(' ')).map(|n| (fold(&n), n)).collect();
        engine.candidates = Some(Box::new(move |word: &str| {
            let w = fold(word);
            let limit = (w.chars().count() / 4).max(1);
            names.iter().filter(|(f, n)| n != word && distance(f, &w) <= limit).map(|(_, n)| n.clone()).collect()
        }));
    }
    eprintln!("model loaded in {:.1} s", start.elapsed().as_secs_f32());
    let image = image::open(path)?;
    let start = Instant::now();
    let text = engine.transcribe(&image, region, &cancel, |p| {
        if p.tokens == 1 {
            eprintln!("\nimage read in {:.1} s", start.elapsed().as_secs_f32());
        }
        eprint!("\rstrip {}/{}: {} tokens  ", p.strip + 1, p.strips, p.tokens);
    })?;
    eprintln!("\nread in {:.1} s", start.elapsed().as_secs_f32());
    // The words to check, between ⟦ ⟧ with their confidence (and what the model
    // first read, when a name of the lexicon replaced it).
    let mut out = String::new();
    let mut at = 0;
    for word in &text.words {
        out.push_str(&text.text[at..word.range.start]);
        let w = &text.text[word.range.clone()];
        if let Some(read_as) = &word.read_as {
            out.push_str(&format!("⟦{w}|read {read_as}|{:.2}⟧", word.confidence));
        } else if word.confidence < CHECK_BELOW {
            out.push_str(&format!("⟦{w}|{:.2}⟧", word.confidence));
        } else {
            out.push_str(w);
        }
        at = word.range.end;
    }
    out.push_str(&text.text[at..]);
    println!("{out}");
    if text.truncated {
        eprintln!("(stopped: the model was repeating itself)");
    }
    Ok(())
}

/// Lowercase without accents.
fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut previous = row[0];
        row[0] = i;
        for j in 1..=b.len() {
            let current = row[j];
            row[j] = (row[j] + 1).min(row[j - 1] + 1).min(previous + usize::from(a[i - 1] != b[j - 1]));
            previous = current;
        }
    }
    row[b.len()]
}
