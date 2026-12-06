//! Local transcription of record images.
//!
//! GEDRoots reads the text of a record image on the user's computer, without
//! sending it anywhere, with LightOnOCR-3 1B fine-tuned on historical handwriting
//! (CC BY-NC 4.0, see [`LIGHTON_OCR`]) run by llama.cpp. The
//! model is downloaded once on first use ([`Model::download`]). Each word comes
//! with the model's confidence: the doubtful ones (names, places) are the ones to
//! check, and the record editor offers names from the tree for them.
//!
//! ```no_run
//! use std::sync::atomic::AtomicBool;
//! use gedroots_transcribe::{Engine, LIGHTON_OCR};
//!
//! let cancel = AtomicBool::new(false);
//! let (weights, projector) = match LIGHTON_OCR.installed() {
//!     Some(paths) => paths,
//!     None => LIGHTON_OCR.download(&cancel, |done, total| eprintln!("{done}/{total}"))?,
//! };
//! let mut engine = Engine::load(&weights, &projector)?;
//! let image = image::open("record.jpg").unwrap();
//! let text = engine.transcribe(&image, None, &cancel, |_| {})?;
//! for (word, _) in text.uncertain(gedroots_transcribe::CHECK_BELOW) {
//!     println!("to check: {word}");
//! }
//! # Ok::<(), gedroots_transcribe::Error>(())
//! ```

mod engine;
mod lexicon;
mod model;
mod text;
pub mod tiles;

pub use engine::{Candidates, Engine, Progress, Region, TREE_PRIOR};
pub use lexicon::{Lexicon, distance, fold};
pub use model::{LIGHTON_OCR, MODEL_DIR_ENV, Model, ModelFile, remove};
pub use text::{Transcription, Word};

/// Whether this computer can run the engine. On x86 processors, llama.cpp is
/// built for the x86-64-v3 instructions (AVX2, FMA, F16C: Intel since 2013,
/// AMD since 2015, see `.cargo/config.toml`); without them it would crash.
pub fn supported() -> bool {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        std::arch::is_x86_feature_detected!("avx2")
            && std::arch::is_x86_feature_detected!("fma")
            && std::arch::is_x86_feature_detected!("f16c")
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        true
    }
}

/// Words read with a lower confidence are worth checking. In the benchmark,
/// the words under 0.6 were exactly the misread names and places.
pub const CHECK_BELOW: f32 = 0.6;

#[derive(Debug)]
pub enum Error {
    /// No data folder on this system to keep the model in.
    NoDataFolder,
    Io(std::io::Error),
    Download(String),
    /// The downloaded file does not match its checksum (it was deleted).
    Checksum(&'static str),
    Cancelled,
    /// The processor lacks the instructions the engine is built for ([`supported`]).
    Unsupported,
    Engine(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NoDataFolder => write!(f, "no data folder to keep the model in"),
            Error::Io(e) => write!(f, "{e}"),
            Error::Download(e) => write!(f, "download failed: {e}"),
            Error::Checksum(name) => write!(f, "{name} is damaged, download it again"),
            Error::Cancelled => write!(f, "cancelled"),
            Error::Unsupported => write!(f, "this processor is too old for local transcription"),
            Error::Engine(e) => write!(f, "transcription failed: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}
