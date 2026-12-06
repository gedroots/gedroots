//! From generated tokens to text: words with a confidence, and the loop guard.

/// A word of the transcription and how sure the model was of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    /// Byte range of the word in [`Transcription::text`].
    pub range: std::ops::Range<usize>,
    /// Lowest probability among the tokens that wrote the word, from 0 to 1.
    pub confidence: f32,
    /// What the model first read, when a name of the tree replaced it (see
    /// [`crate::Engine::candidates`]).
    pub read_as: Option<String>,
}

/// The text read on an image, with a confidence for each word.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Transcription {
    pub text: String,
    pub words: Vec<Word>,
    /// The model started repeating itself and was stopped: the end may be missing.
    pub truncated: bool,
}

impl Transcription {
    /// The words read with a confidence under `threshold`: the ones to check.
    pub fn uncertain(&self, threshold: f32) -> impl Iterator<Item = (&str, &Word)> {
        self.words
            .iter()
            .filter(move |word| word.confidence < threshold)
            .map(|word| (&self.text[word.range.clone()], word))
    }

    /// Appends another transcription (the next strip of a page) on a new line.
    pub(crate) fn append(&mut self, other: Transcription) {
        if other.text.trim().is_empty() {
            self.truncated |= other.truncated;
            return;
        }
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push('\n');
        }
        let offset = self.text.len();
        self.text.push_str(&other.text);
        self.words.extend(
            other
                .words
                .into_iter()
                .map(|word| Word { range: word.range.start + offset..word.range.end + offset, ..word }),
        );
        self.truncated |= other.truncated;
    }
}

/// Builds the text from token pieces, keeping each character's probability.
///
/// A piece can end in the middle of a multi-byte character: its bytes wait for
/// the next piece, and the character gets the lowest probability of the tokens
/// that wrote it.
#[derive(Default)]
pub(crate) struct TextBuilder {
    /// Each character, its probability, and the original reading of the word
    /// it belongs to when it was replaced (index in `read_as`).
    chars: Vec<(char, f32, Option<usize>)>,
    pending: Vec<u8>,
    pending_prob: f32,
    read_as: Vec<String>,
    current_read_as: Option<usize>,
}

impl TextBuilder {
    /// Adds a piece that replaced what the model first read (`read_as`).
    pub fn push_replacement(&mut self, piece: &[u8], prob: f32, read_as: &str) {
        self.read_as.push(read_as.to_owned());
        self.current_read_as = Some(self.read_as.len() - 1);
        self.push(piece, prob);
        self.current_read_as = None;
    }

    pub fn push(&mut self, piece: &[u8], prob: f32) {
        if self.pending.is_empty() {
            self.pending_prob = prob;
        } else {
            self.pending_prob = self.pending_prob.min(prob);
        }
        self.pending.extend_from_slice(piece);
        loop {
            match std::str::from_utf8(&self.pending) {
                Ok(text) => {
                    let p = self.pending_prob;
                    self.chars.extend(text.chars().map(|c| (c, p, self.current_read_as)));
                    self.pending.clear();
                    return;
                }
                Err(error) => {
                    let valid = error.valid_up_to();
                    if valid > 0 {
                        let text = std::str::from_utf8(&self.pending[..valid]).unwrap_or_default();
                        let p = self.pending_prob;
                        self.chars.extend(text.chars().map(|c| (c, p, self.current_read_as)));
                        self.pending.drain(..valid);
                    }
                    match error.error_len() {
                        // Incomplete character at the end: wait for the next piece.
                        None => return,
                        // Invalid bytes: replace them and go on.
                        Some(len) => {
                            self.chars.push((char::REPLACEMENT_CHARACTER, self.pending_prob, self.current_read_as));
                            self.pending.drain(..len);
                        }
                    }
                }
            }
        }
    }

    pub fn finish(self, truncated: bool) -> Transcription {
        // Drop the spaces at the end of lines (the model writes Markdown line
        // breaks, "two spaces then newline").
        let mut cleaned: Vec<(char, f32, Option<usize>)> = Vec::with_capacity(self.chars.len());
        for (c, prob, read_as) in self.chars {
            if c == '\n' {
                while cleaned.last().is_some_and(|(c, _, _)| *c != '\n' && c.is_whitespace()) {
                    cleaned.pop();
                }
            }
            cleaned.push((c, prob, read_as));
        }
        // Trim the blank lines and spaces around the text.
        let start = cleaned.iter().position(|(c, _, _)| !c.is_whitespace());
        let end = cleaned.iter().rposition(|(c, _, _)| !c.is_whitespace());
        let chars = match (start, end) {
            (Some(start), Some(end)) => &cleaned[start..=end],
            _ => &[][..],
        };
        let mut text = String::new();
        let mut words = Vec::new();
        let mut current: Option<Word> = None;
        for &(c, prob, read_as) in chars {
            let at = text.len();
            text.push(c);
            if c.is_whitespace() {
                words.extend(current.take());
            } else {
                let current = current.get_or_insert(Word { range: at..at, confidence: prob, read_as: None });
                current.range.end = text.len();
                current.confidence = current.confidence.min(prob);
                if let Some(i) = read_as {
                    current.read_as.get_or_insert_with(|| self.read_as[i].clone());
                }
            }
        }
        words.extend(current);
        Transcription { text, words, truncated }
    }
}

/// Small vision models sometimes loop on forms and tables ("2,2,2,2,…" or the
/// same line over and over). If the end of `tokens` is one sequence of up to
/// [`MAX_PERIOD`] tokens repeated so that it covers at least [`MIN_SPAN`] tokens,
/// returns where the repetition started, so that only its first occurrence is kept.
pub(crate) fn repetition_start(tokens: &[i32]) -> Option<usize> {
    let n = tokens.len();
    for period in 1..=MAX_PERIOD.min(n / 2) {
        let mut span = period;
        while span < n && tokens[n - 1 - span] == tokens[n - 1 - span + period] {
            span += 1;
        }
        // `span` tokens at the end repeat with this period.
        if span >= MIN_SPAN.max(period * MIN_REPEATS) {
            return Some(n - span + period);
        }
    }
    None
}

const MAX_PERIOD: usize = 64;
const MIN_SPAN: usize = 48;
const MIN_REPEATS: usize = 4;

#[cfg(test)]
mod tests {
    use super::*;

    fn build(pieces: &[(&[u8], f32)]) -> Transcription {
        let mut builder = TextBuilder::default();
        for (piece, prob) in pieces {
            builder.push(piece, *prob);
        }
        builder.finish(false)
    }

    #[test]
    fn words_take_the_lowest_token_probability() {
        let t = build(&[(b"Le", 0.99), (b" sieur", 0.95), (b" D", 0.9), (b"orne", 0.41), (b",\nmaire", 0.97)]);
        assert_eq!(t.text, "Le sieur Dorne,\nmaire");
        let words: Vec<_> = t.words.iter().map(|w| &t.text[w.range.clone()]).collect();
        assert_eq!(words, ["Le", "sieur", "Dorne,", "maire"]);
        assert_eq!(t.words[2].confidence, 0.41);
        let uncertain: Vec<_> = t.uncertain(0.6).map(|(w, _)| w).collect();
        assert_eq!(uncertain, ["Dorne,"]);
    }

    #[test]
    fn replaced_words_keep_their_first_reading() {
        let mut builder = TextBuilder::default();
        builder.push(b"nous", 0.99);
        builder.push_replacement(b" Dorme", 0.8, "Dorne");
        builder.push(b" maire", 0.99);
        let t = builder.finish(false);
        assert_eq!(t.text, "nous Dorme maire");
        assert_eq!(t.words[1].read_as.as_deref(), Some("Dorne"));
        assert_eq!(t.words[0].read_as, None);
        assert_eq!(t.words[2].read_as, None);
    }

    #[test]
    fn characters_split_across_tokens() {
        // "é" is 0xC3 0xA9: its two bytes come in two tokens.
        let t = build(&[(b"S\xC3", 0.9), (b"\xA9zanne", 0.5)]);
        assert_eq!(t.text, "Sézanne");
        assert_eq!(t.words[0].confidence, 0.5);
    }

    #[test]
    fn surrounding_blank_is_trimmed() {
        let t = build(&[(b"\n\n Acte", 0.9), (b" \n", 0.9)]);
        assert_eq!(t.text, "Acte");
        assert_eq!(t.words.len(), 1);
        let t = build(&[(b"sui-  \nvantes", 0.9)]);
        assert_eq!(t.text, "sui-\nvantes");
    }

    #[test]
    fn strips_are_appended_on_new_lines() {
        let mut page = build(&[(b"first", 0.9)]);
        page.append(build(&[(b"second", 0.3)]));
        assert_eq!(page.text, "first\nsecond");
        assert_eq!(&page.text[page.words[1].range.clone()], "second");
        assert_eq!(page.words[1].confidence, 0.3);
    }

    #[test]
    fn loops_are_detected() {
        let mut tokens: Vec<i32> = (100..140).collect();
        assert_eq!(repetition_start(&tokens), None);
        // "2," repeated: period 2.
        tokens.extend([7, 8].repeat(30));
        assert_eq!(repetition_start(&tokens), Some(42));
        // A whole line repeated: period 10.
        let mut lines: Vec<i32> = (0..5).collect();
        let line: Vec<i32> = (50..60).collect();
        lines.extend(line.repeat(6));
        assert_eq!(repetition_start(&lines), Some(15));
    }

    #[test]
    fn short_repetitions_are_kept() {
        // Dots in a form or a short run of the same token are normal.
        let mut tokens: Vec<i32> = (100..140).collect();
        tokens.extend([5].repeat(20));
        assert_eq!(repetition_start(&tokens), None);
    }
}
