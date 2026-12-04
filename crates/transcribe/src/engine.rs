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
/// load it once and keep it while transcriptions are likely (the act editor is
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
        let engine = Self { model, projector: projector.to_owned(), threads, max_tokens: 4096, upscale: false };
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
            let text = read(&self.model, &mut vision, self.max_tokens, &mut context, &part, cancel, |tokens| {
                progress(Progress { strip, strips, tokens })
            })?;
            result.append(text);
        }
        Ok(result)
    }
}

/// Reads one strip: greedy decoding, keeping each token's probability.
fn read(
    model: &LlamaModel,
    vision: &mut MtmdContext,
    max_tokens: usize,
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

    let vocab = model.vocab();
    let mut tokens: Vec<i32> = Vec::new();
    let mut pieces: Vec<(Vec<u8>, f32)> = Vec::new();
    let mut batch = LlamaBatch::new(1, 1);
    let mut truncated = false;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let (token, probability) = greedy(context.get_logits_ith(-1));
        if vocab.is_eog(token) {
            break;
        }
        tokens.push(token.0);
        pieces.push((vocab.token_to_piece(token, false, None), probability));
        progress(tokens.len());
        if let Some(start) = repetition_start(&tokens) {
            pieces.truncate(start);
            truncated = true;
            break;
        }
        if tokens.len() >= max_tokens || position as u32 >= CONTEXT - 1 {
            truncated = true;
            break;
        }
        batch.clear();
        batch.add(token, position, &[0], true).map_err(|e| Error::Engine(e.to_string()))?;
        context.decode(&mut batch).map_err(|e| Error::Engine(format!("decode: {e}")))?;
        position += 1;
    }
    let mut builder = TextBuilder::default();
    for (piece, probability) in &pieces {
        builder.push(piece, *probability);
    }
    Ok(builder.finish(truncated))
}

/// The most likely token and its probability (softmax of the logits).
fn greedy(logits: &[f32]) -> (LlamaToken, f32) {
    let (best, max) = logits
        .iter()
        .copied()
        .enumerate()
        .fold((0, f32::NEG_INFINITY), |acc, (i, l)| if l > acc.1 { (i, l) } else { acc });
    let sum: f32 = logits.iter().map(|l| (l - max).exp()).sum();
    (LlamaToken(best as i32), 1.0 / sum)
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
}
