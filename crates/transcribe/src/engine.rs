//! Running the model on an image, through llama.cpp.

use std::num::NonZeroU32;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use image::{DynamicImage, GenericImageView, RgbImage};
use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::mtmd::{MtmdBitmap, MtmdContext, MtmdContextParams, MtmdInputText, mtmd_default_marker};
use llama_cpp_2::token::LlamaToken;

use crate::text::{TextBuilder, Transcription, repetition_start};
use crate::{Error, tiles};

/// The chat prompt of LightOnOCR: the image alone, no instruction (the model
/// was trained to transcribe whatever it is shown).
const PROMPT_BEFORE: &str = "<|im_start|>system<|im_end|>\n<|im_start|>user\n";
const PROMPT_AFTER: &str = "<|im_end|>\n<|im_start|>assistant\n";

/// Room for the image (up to about 3,000 tokens at 1540 px) and the text.
const CONTEXT: u32 = 8192;
const BATCH: u32 = 512;
/// Pixels per side of an image token (14 px patches merged 2 by 2).
const PATCH: u32 = 28;

/// Head start of a name of the tree over the model's reading, in log-probability
/// (a name of the tree is about 7 times likelier a priori than an unknown word).
/// On the benchmark, 2 and 3 fix the same names (Dorme, Guyot, Venceslas…) and
/// replace nothing that was right.
pub const TREE_PRIOR: f32 = 2.0;

/// Gives the names a doubtful word may be (see [`Engine::candidates`]).
pub type Candidates = dyn Fn(&str) -> Vec<String> + Send;

/// A part of the image, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Where a transcription is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// Strip being read, from 0.
    pub strip: usize,
    pub strips: usize,
    /// Tokens written for this strip.
    pub tokens: usize,
}

/// The loaded model. Loading takes a few seconds and about 1.5 GB of memory:
/// load it once and keep it while transcriptions are likely (the record editor is
/// open). It is used from a single thread.
pub struct Engine {
    model: LlamaModel,
    projector: String,
    threads: i32,
    /// Tokens written at most per strip, a guard against endless output.
    pub max_tokens: usize,
    /// Enlarge images smaller than [`tiles::MODEL_EDGE`] to that size, as
    /// llama.cpp does by default. On the 9 samples of the benchmark: 2 more key
    /// facts out of 134, but twice as slow overall and up to 10 times on small
    /// crops (the image costs up to 2,500 tokens instead of a few hundred).
    pub upscale: bool,
    /// Names that a doubtful word may be, given the word as read: in the app,
    /// the names and places of the open tree close to it in spelling. The model
    /// scores the reading and each name against the image, the names getting a
    /// head start ([`TREE_PRIOR`]), and keeps the likeliest; the word then
    /// remembers its first reading ([`crate::Word::read_as`]).
    pub candidates: Option<Box<Candidates>>,
}

fn backend() -> Result<&'static LlamaBackend, Error> {
    static BACKEND: OnceLock<LlamaBackend> = OnceLock::new();
    static INIT: Mutex<()> = Mutex::new(());
    let _guard = INIT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(backend) = BACKEND.get() {
        return Ok(backend);
    }
    // llama.cpp writes a lot on stderr: keep the app's output readable.
    llama_cpp_2::send_logs_to_tracing(llama_cpp_2::LogOptions::default().with_logs_enabled(false));
    let backend = LlamaBackend::init().map_err(|e| Error::Engine(e.to_string()))?;
    Ok(BACKEND.get_or_init(|| backend))
}

impl Engine {
    /// Loads the weights and the projector (see [`crate::Model::installed`]).
    pub fn load(weights: &Path, projector: &Path) -> Result<Self, Error> {
        if !crate::supported() {
            return Err(Error::Unsupported);
        }
        let backend = backend()?;
        let model = LlamaModel::load_from_file(backend, weights, &LlamaModelParams::default())
            .map_err(|e| Error::Engine(format!("model: {e}")))?;
        let threads = std::thread::available_parallelism().map(|n| n.get().min(8) as i32).unwrap_or(4);
        let projector = projector.to_str().ok_or_else(|| Error::Engine(format!("path {}", projector.display())))?;
        let engine = Self {
            model,
            projector: projector.to_owned(),
            threads,
            max_tokens: 4096,
            upscale: false,
            candidates: None,
        };
        // Check the projector now rather than at the first transcription.
        engine.vision(None)?;
        Ok(engine)
    }

    /// The image encoder, for images of at most `max_tokens` (cheap to create:
    /// the file is mapped, not read).
    fn vision(&self, max_tokens: Option<i32>) -> Result<MtmdContext, Error> {
        let params = MtmdContextParams {
            n_threads: self.threads,
            print_timings: false,
            image_max_tokens: max_tokens.unwrap_or(-1),
            ..MtmdContextParams::default()
        };
        MtmdContext::init_from_file(&self.projector, &self.model, &params)
            .map_err(|e| Error::Engine(format!("projector: {e}")))
    }

    /// Reads the text on `image`, or on `region` of it. A tall image is read in
    /// strips (see [`tiles`]). `progress` is called as tokens are written;
    /// setting `cancel` stops the reading.
    pub fn transcribe(
        &mut self,
        image: &DynamicImage,
        region: Option<Region>,
        cancel: &AtomicBool,
        mut progress: impl FnMut(Progress),
    ) -> Result<Transcription, Error> {
        let image = match region {
            Some(r) => {
                let (w, h) = image.dimensions();
                let x = r.x.min(w.saturating_sub(1));
                let y = r.y.min(h.saturating_sub(1));
                let width = r.width.min(w - x).max(1);
                let height = r.height.min(h - y).max(1);
                image.crop_imm(x, y, width, height)
            }
            None => image.clone(),
        };
        let rgb = image.to_rgb8();
        let cuts = tiles::strips(&image.to_luma8());
        let strips = cuts.len() - 1;

        let backend = backend()?;
        let params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(CONTEXT))
            .with_n_batch(BATCH)
            .with_n_threads(self.threads)
            .with_n_threads_batch(self.threads);
        let mut context =
            self.model.new_context(backend, params).map_err(|e| Error::Engine(format!("context: {e}")))?;

        let mut result = Transcription::default();
        for (strip, rows) in cuts.windows(2).enumerate() {
            let part = image::imageops::crop_imm(&rgb, 0, rows[0], rgb.width(), rows[1] - rows[0]).to_image();
            progress(Progress { strip, strips, tokens: 0 });
            // llama.cpp enlarges every image to the model's edge: keep small ones
            // at their size, the way the model was trained (and 10 times faster).
            let (w, h) = part.dimensions();
            let native = (w.div_ceil(PATCH) * h.div_ceil(PATCH)) as i32;
            let limit = (!self.upscale && w.max(h) < tiles::MODEL_EDGE).then_some(native);
            let mut vision = self.vision(limit)?;
            let text = self.read(&mut vision, &mut context, &part, cancel, |tokens| {
                progress(Progress { strip, strips, tokens })
            })?;
            result.append(text);
        }
        Ok(result)
    }

    /// Reads one strip: greedy decoding, keeping each token's probability.
    fn read(
        &self,
        vision: &mut MtmdContext,
        context: &mut LlamaContext,
        image: &RgbImage,
        cancel: &AtomicBool,
        mut progress: impl FnMut(usize),
    ) -> Result<Transcription, Error> {
        context.clear_kv_cache();
        let bitmap = MtmdBitmap::from_image_data(image.width(), image.height(), image.as_raw())
            .map_err(|e| Error::Engine(format!("image: {e}")))?;
        let prompt = MtmdInputText {
            text: format!("{PROMPT_BEFORE}{}{PROMPT_AFTER}", mtmd_default_marker()),
            add_special: true,
            parse_special: true,
        };
        let chunks = vision.tokenize(prompt, &[&bitmap]).map_err(|e| Error::Engine(format!("tokenize: {e}")))?;
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let mut position = chunks
            .eval_chunks(vision, context, 0, 0, BATCH as i32, true)
            .map_err(|e| Error::Engine(format!("image encoding: {e}")))?;

        let start = position;
        let vocab = self.model.vocab();
        let mut tokens: Vec<i32> = Vec::new();
        let mut pieces: Vec<Piece> = Vec::new();
        let mut batch = LlamaBatch::new(1, 1);
        let mut truncated = false;
        let mut forced = false;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            let logits = context.get_logits_ith(-1);
            let (token, probability) = if tokens.is_empty() {
                // The model was also trained on documents: on a lone line or a
                // table row it may describe the image ("<figure>…"), lay it out
                // as a table, or write nothing. The person selected text to read,
                // so the first token must start that text.
                let first = greedy_where(logits, |token| {
                    !vocab.is_eog(token) && !opens_markup(&vocab.token_to_piece(token, false, None))
                });
                forced = first.0 != greedy(logits).0;
                first
            } else {
                greedy(logits)
            };
            if vocab.is_eog(token) {
                break;
            }
            tokens.push(token.0);
            pieces.push(Piece { bytes: vocab.token_to_piece(token, false, None), probability, read_as: None });
            progress(tokens.len());
            if let Some(start) = repetition_start(&tokens) {
                pieces.truncate(start);
                truncated = true;
                break;
            }
            if tokens.len() >= self.max_tokens || position as u32 >= CONTEXT - 1 {
                truncated = true;
                break;
            }
            batch.clear();
            batch.add(token, position, &[0], true).map_err(|e| Error::Engine(e.to_string()))?;
            context.decode(&mut batch).map_err(|e| Error::Engine(format!("decode: {e}")))?;
            position += 1;
        }
        if let Some(candidates) = self.candidates.as_deref() {
            tokens.truncate(pieces.len());
            rerank(&self.model, context, start, &mut tokens, &mut pieces, candidates)?;
        }
        let mut builder = TextBuilder::default();
        for piece in &pieces {
            match &piece.read_as {
                Some(read_as) => builder.push_replacement(&piece.bytes, piece.probability, read_as),
                None => builder.push(&piece.bytes, piece.probability),
            }
        }
        let text = builder.finish(truncated);
        // When the model did not want to write text, keep what it was made to
        // write only if some of it is read with confidence: on a faint line it
        // is otherwise noise, sometimes in another script.
        if forced && text.words.iter().all(|word| word.confidence < FORCED_KEEP) {
            return Ok(Transcription { truncated, ..Transcription::default() });
        }
        Ok(text)
    }
}

/// See the end of [`Engine::read`].
const FORCED_KEEP: f32 = 0.5;

/// A generated token's text, or a name that replaced several tokens.
struct Piece {
    bytes: Vec<u8>,
    probability: f32,
    read_as: Option<String>,
}

/// For each doubtful word, scores the original reading and the candidate names
/// against the image (teacher forcing) and keeps the likeliest.
fn rerank(
    model: &LlamaModel,
    context: &mut LlamaContext,
    start: i32,
    tokens: &mut Vec<i32>,
    pieces: &mut Vec<Piece>,
    candidates: &Candidates,
) -> Result<(), Error> {
    let vocab = model.vocab();
    // Byte offsets of each token in the whole text.
    let mut bytes = Vec::new();
    let mut offsets = Vec::new();
    for piece in pieces.iter() {
        offsets.push(bytes.len());
        bytes.extend_from_slice(&piece.bytes);
    }
    offsets.push(bytes.len());
    let text = String::from_utf8_lossy(&bytes).into_owned();
    if text.len() != bytes.len() {
        return Ok(());
    }
    // Words: (byte range, token range).
    let mut words = Vec::new();
    let mut at = None;
    for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (c.is_whitespace(), at) {
            (false, None) => at = Some(i),
            (true, Some(s)) => {
                let first = offsets.partition_point(|&o| o <= s) - 1;
                let last = offsets.partition_point(|&o| o < i);
                words.push((s..i, first..last));
                at = None;
            }
            _ => {}
        }
    }
    for (range, toks) in words.into_iter().rev() {
        let confidence = pieces[toks.clone()].iter().map(|p| p.probability).fold(1.0f32, f32::min);
        if confidence >= crate::CHECK_BELOW || toks.start == 0 {
            continue;
        }
        let word = &text[range.clone()];
        let core = word.trim_matches(|c: char| !c.is_alphabetic());
        if core.chars().count() < 3 {
            continue;
        }
        let names = candidates(core);
        if names.is_empty() {
            continue;
        }
        let span = String::from_utf8_lossy(&bytes[offsets[toks.start]..offsets[toks.end]]).into_owned();
        let mut variants: Vec<(Vec<LlamaToken>, String)> =
            vec![(tokens[toks.clone()].iter().map(|&t| LlamaToken(t)).collect(), span.clone())];
        for name in names {
            let variant = span.replacen(core, &name, 1);
            if variant != span {
                variants.push((vocab.tokenize(variant.as_bytes(), false, false), variant));
            }
        }
        let previous = LlamaToken(tokens[toks.start - 1]);
        let next = tokens.get(toks.end).map(|&t| LlamaToken(t));
        let mut scores = Vec::new();
        for (i, (seq, _)) in variants.iter().enumerate() {
            let mut seq = seq.clone();
            seq.extend(next);
            let prior = if i == 0 { 0.0 } else { TREE_PRIOR };
            scores.push(score(context, start + toks.start as i32 - 1, previous, &seq)? + prior);
        }
        let (best, &best_score) =
            scores.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).expect("one variant at least");
        if best != 0 {
            let total: f32 = scores.iter().map(|s| (s - best_score).exp()).sum();
            let (seq, variant) = variants.swap_remove(best);
            let piece = Piece { bytes: variant.into_bytes(), probability: 1.0 / total, read_as: Some(core.to_owned()) };
            // Words are handled from the end: the ones left only use the tokens
            // before this one, whose indexes do not change.
            pieces.splice(toks.clone(), [piece]);
            tokens.splice(toks.clone(), seq.first().map(|t| t.0));
        }
    }
    Ok(())
}

/// Log-probability of `seq` following `previous` (at `position`), given what the
/// context holds before `position`.
fn score(context: &mut LlamaContext, position: i32, previous: LlamaToken, seq: &[LlamaToken]) -> Result<f32, Error> {
    context.clear_kv_cache_seq(Some(0), Some(position as u32), None).map_err(|e| Error::Engine(e.to_string()))?;
    let mut batch = LlamaBatch::new(seq.len() + 1, 1);
    batch.add(previous, position, &[0], true).map_err(|e| Error::Engine(e.to_string()))?;
    for (i, &token) in seq.iter().enumerate() {
        batch.add(token, position + 1 + i as i32, &[0], true).map_err(|e| Error::Engine(e.to_string()))?;
    }
    context.decode(&mut batch).map_err(|e| Error::Engine(format!("decode: {e}")))?;
    let mut total = 0.0;
    for (i, token) in seq.iter().enumerate() {
        let logits = context.get_logits_ith(i as i32);
        let max = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let sum: f32 = logits.iter().map(|l| (l - max).exp()).sum();
        total += logits[token.0 as usize] - max - sum.ln();
    }
    Ok(total)
}

/// The most likely token and its probability (softmax of the logits).
fn greedy(logits: &[f32]) -> (LlamaToken, f32) {
    greedy_where(logits, |_| true)
}

/// The most likely token among the `allowed` ones, and its probability among
/// all tokens (so that a forced choice reads as doubtful).
fn greedy_where(logits: &[f32], allowed: impl Fn(LlamaToken) -> bool) -> (LlamaToken, f32) {
    let max = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let sum: f32 = logits.iter().map(|l| (l - max).exp()).sum();
    // Most tokens are allowed: look at the best ones first.
    let mut order: Vec<usize> = (0..logits.len()).collect();
    order.sort_unstable_by(|&a, &b| logits[b].total_cmp(&logits[a]));
    let best = order.into_iter().find(|&i| allowed(LlamaToken(i as i32))).unwrap_or(0);
    (LlamaToken(best as i32), (logits[best] - max).exp() / sum)
}

/// Whether a token starts Markdown or HTML layout rather than text: "<figure",
/// "<table", "|", "#", "```", "![".
fn opens_markup(piece: &[u8]) -> bool {
    let piece = String::from_utf8_lossy(piece);
    let piece = piece.trim_start();
    piece.starts_with(['<', '|', '#', '`']) || piece.starts_with("![")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greedy_gives_the_softmax_probability() {
        let (token, p) = greedy(&[0.0, 2.0, 0.0]);
        assert_eq!(token, LlamaToken(1));
        let expected = 2f32.exp() / (2.0 + 2f32.exp());
        assert!((p - expected).abs() < 1e-6);
    }

    #[test]
    fn forced_choice_keeps_its_real_probability() {
        let (token, p) = greedy_where(&[0.0, 2.0, 1.0], |t| t != LlamaToken(1));
        assert_eq!(token, LlamaToken(2));
        let expected = 1f32.exp() / (1.0 + 2f32.exp() + 1f32.exp());
        assert!((p - expected).abs() < 1e-6);
    }

    #[test]
    fn markup_openers() {
        for piece in ["<", "<figure", " <table", "|", "##", "![", "\n#", "``"] {
            assert!(opens_markup(piece.as_bytes()), "{piece}");
        }
        for piece in ["Le", " 22", "N°", "-", "("] {
            assert!(!opens_markup(piece.as_bytes()), "{piece}");
        }
    }
}
