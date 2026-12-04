//! Transcribes an image from the command line, marking the words to check:
//! `cargo run --release -p gedroots-transcribe --example transcribe -- act.jpg [x y width height]`
//!
//! Downloads the model on first run, unless `GEDROOTS_TRANSCRIBE_MODEL_DIR` names
//! a folder that holds it. `UPSCALE=1` enlarges small images first (see
//! `Engine::upscale`).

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
    // The words to check, between ⟦ ⟧ with their confidence.
    let mut out = String::new();
    let mut at = 0;
    for word in &text.words {
        out.push_str(&text.text[at..word.range.start]);
        let w = &text.text[word.range.clone()];
        if word.confidence < CHECK_BELOW {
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
