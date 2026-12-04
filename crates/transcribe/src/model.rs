//! The transcription model: which files, where they live, and their download.
//!
//! The model is not shipped with the app (about 1.1 GB): it is downloaded once,
//! on first use, into the app's data folder, then works offline. A download
//! resumes where it stopped, can be cancelled, and is checked against its SHA-256
//! before use.

use std::fs::{self, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use sha2::{Digest, Sha256};

use crate::Error;

/// One file of a model.
#[derive(Debug, Clone, Copy)]
pub struct ModelFile {
    pub name: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub size: u64,
}

/// A transcription model: the language model and its image encoder (projector).
#[derive(Debug, Clone, Copy)]
pub struct Model {
    /// Folder name under the models folder; changes with every new file.
    pub id: &'static str,
    pub weights: ModelFile,
    pub projector: ModelFile,
}

/// LightOnOCR-3 1B (Apache-2.0, LightOn), converted to GGUF for llama.cpp by
/// prithivMLmods on Hugging Face: weights and projector in Q8_0 (the projector
/// in Q8_0 reads as well as in F16). Pinned to one commit of that repository and
/// checked by SHA-256, so the files cannot change under the app. Best of the 2026-12 benchmark on French
/// records (84 % of the key facts read right), multilingual.
pub const LIGHTON_OCR: Model = Model {
    id: "lightonocr-3-1b-q8_0-ff5c331",
    weights: ModelFile {
        name: "LightOnOCR-3-1B.Q8_0.gguf",
        url: "https://huggingface.co/prithivMLmods/LightOnOCR-3-1B-GGUF/resolve/ff5c331ec2cfee9de1c8054c21ccf88b8c5b0faa/LightOnOCR-3-1B.Q8_0.gguf",
        sha256: "2cf9771aaf236a1c25f389a344510c9ad4daa863e5fdd82651cf7d7834fede1c",
        size: 639_443_584,
    },
    projector: ModelFile {
        name: "LightOnOCR-3-1B.mmproj-q8_0.gguf",
        url: "https://huggingface.co/prithivMLmods/LightOnOCR-3-1B-GGUF/resolve/ff5c331ec2cfee9de1c8054c21ccf88b8c5b0faa/LightOnOCR-3-1B.mmproj-q8_0.gguf",
        sha256: "7bbf40e6f3e91626843fdcbba67c7fe774821f3f0c537dcc8c769026a528839a",
        size: 449_452_288,
    },
};

/// Environment variable naming a folder that already holds the model files (for
/// development and tests): nothing is downloaded or checked.
pub const MODEL_DIR_ENV: &str = "GEDROOTS_TRANSCRIBE_MODEL_DIR";

impl Model {
    pub fn files(&self) -> [ModelFile; 2] {
        [self.weights, self.projector]
    }

    /// Total download size in bytes.
    pub fn size(&self) -> u64 {
        self.weights.size + self.projector.size
    }

    /// Folder holding this model's files.
    pub fn dir(&self) -> Option<PathBuf> {
        if let Some(dir) = std::env::var_os(MODEL_DIR_ENV) {
            return Some(PathBuf::from(dir));
        }
        Some(dirs::data_dir()?.join("GEDRoots").join("models").join(self.id))
    }

    /// Paths of the weights and the projector, if both are downloaded.
    pub fn installed(&self) -> Option<(PathBuf, PathBuf)> {
        let dir = self.dir()?;
        let path = |file: &ModelFile| dir.join(file.name);
        let (weights, projector) = (path(&self.weights), path(&self.projector));
        let present = |path: &Path| path.is_file();
        (present(&weights) && present(&projector)).then_some((weights, projector))
    }

    /// Downloads the missing files. `progress` receives the bytes received and the
    /// total; setting `cancel` stops the download, keeping what was received for
    /// next time.
    pub fn download(
        &self,
        cancel: &AtomicBool,
        mut progress: impl FnMut(u64, u64),
    ) -> Result<(PathBuf, PathBuf), Error> {
        let dir = self.dir().ok_or(Error::NoDataFolder)?;
        fs::create_dir_all(&dir)?;
        // Proxy settings of the system (HTTPS_PROXY…), common in offices and libraries.
        let agent = ureq::AgentBuilder::new().try_proxy_from_env(true).build();
        let total = self.size();
        let mut done_before = 0;
        for file in self.files() {
            let path = dir.join(file.name);
            if !path.is_file() {
                fetch(&agent, &file, &path, cancel, |received| progress(done_before + received, total))?;
            }
            done_before += file.size;
            progress(done_before, total);
        }
        self.installed().ok_or(Error::NoDataFolder)
    }
}

/// Downloads one file to `path`: into `path.part` first, resumed if it exists,
/// renamed once its checksum matches.
fn fetch(
    agent: &ureq::Agent,
    file: &ModelFile,
    path: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64),
) -> Result<(), Error> {
    let part = path.with_extension("part");
    let mut out = OpenOptions::new().create(true).append(true).read(true).open(&part)?;
    let mut have = out.metadata()?.len();
    if have > file.size {
        out.set_len(0)?;
        have = 0;
    }
    if have < file.size {
        let mut request = agent.get(file.url);
        if have > 0 {
            request = request.set("Range", &format!("bytes={have}-"));
        }
        let response = request.call().map_err(|e| Error::Download(e.to_string()))?;
        if have > 0 && response.status() != 206 {
            // The server sent the whole file: start over.
            out.set_len(0)?;
            have = 0;
        }
        let mut reader = response.into_reader();
        let mut buffer = vec![0; 1 << 16];
        progress(have);
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            let n = match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(Error::Download(e.to_string())),
            };
            out.write_all(&buffer[..n])?;
            have += n as u64;
            progress(have);
        }
        out.flush()?;
    }
    if have != file.size {
        return Err(Error::Download(format!("{}: received {have} bytes of {}", file.name, file.size)));
    }
    out.rewind()?;
    if sha256(&mut out)? != file.sha256 {
        drop(out);
        fs::remove_file(&part)?;
        return Err(Error::Checksum(file.name));
    }
    drop(out);
    fs::rename(&part, path)?;
    Ok(())
}

fn sha256(reader: &mut impl Read) -> io::Result<String> {
    let mut hasher = Sha256::new();
    io::copy(reader, &mut hasher)?;
    Ok(hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Removes the downloaded model (to free the space).
pub fn remove(model: &Model) -> io::Result<()> {
    match model.dir() {
        Some(dir) if dir.is_dir() && std::env::var_os(MODEL_DIR_ENV).is_none() => fs::remove_dir_all(dir),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum_is_lowercase_hex() {
        let digest = sha256(&mut &b"abc"[..]).unwrap();
        assert_eq!(digest, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        for file in LIGHTON_OCR.files() {
            assert_eq!(file.sha256.len(), 64);
            assert!(file.sha256.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
            assert!(file.url.ends_with(file.name));
        }
    }

    /// Serves `body` on a local port, honouring `Range: bytes=N-`.
    fn serve(body: &'static [u8]) -> String {
        use std::io::{BufRead, BufReader};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut from = 0;
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap() > 2 {
                    if let Some(range) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                        from = range.trim().trim_end_matches('-').parse().unwrap();
                    }
                    line.clear();
                }
                let mut stream = stream;
                let status = if from > 0 { "206 Partial Content" } else { "200 OK" };
                let rest = &body[from..];
                write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", rest.len())
                    .unwrap();
                stream.write_all(rest).unwrap();
            }
        });
        format!("http://{addr}/file")
    }

    #[test]
    fn download_resumes_and_checks() {
        const BODY: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
        let url: &'static str = serve(BODY).leak();
        let sha: &'static str = sha256(&mut &BODY[..]).unwrap().leak();
        let dir = std::env::temp_dir().join(format!("gedroots-transcribe-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("model.gguf");
        let file = ModelFile { name: "model.gguf", url, sha256: sha, size: BODY.len() as u64 };
        let agent = ureq::Agent::new();
        // A previous download stopped after 10 bytes.
        fs::write(path.with_extension("part"), &BODY[..10]).unwrap();
        let mut seen = Vec::new();
        fetch(&agent, &file, &path, &AtomicBool::new(false), |n| seen.push(n)).unwrap();
        assert_eq!(fs::read(&path).unwrap(), BODY);
        assert_eq!(seen.first(), Some(&10));
        assert_eq!(seen.last(), Some(&(BODY.len() as u64)));
        assert!(!path.with_extension("part").exists());

        // A corrupted file is thrown away.
        let bad = ModelFile { sha256: "0000000000000000000000000000000000000000000000000000000000000000", ..file };
        let other = dir.join("other.gguf");
        let error = fetch(&agent, &bad, &other, &AtomicBool::new(false), |_| {}).unwrap_err();
        assert!(matches!(error, Error::Checksum(_)));
        assert!(!other.exists() && !other.with_extension("part").exists());

        // Cancelling keeps nothing renamed.
        let third = dir.join("third.gguf");
        let error = fetch(&agent, &file, &third, &AtomicBool::new(true), |_| {}).unwrap_err();
        assert!(matches!(error, Error::Cancelled));
        assert!(!third.exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
