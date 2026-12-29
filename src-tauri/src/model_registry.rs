use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    Parakeet,
    Whisper,
    FastConformer,
}

pub struct ModelDef {
    pub id: &'static str,
    pub name: &'static str,
    pub engine: Engine,
    pub description: &'static str,
    /// Who made the original model.
    pub author: &'static str,
    /// Hugging Face repository of the original model. `files` may come from a converted copy.
    pub source_repo: &'static str,
    pub license: &'static str,
    pub files: &'static [ModelFile],
}

impl ModelDef {
    pub fn total_bytes(&self) -> u64 {
        self.files.iter().map(|f| f.bytes).sum()
    }

    /// Hugging Face repository the files are downloaded from.
    pub fn files_repo(&self) -> &'static str {
        self.files
            .first()
            .and_then(|f| f.url.strip_prefix("https://huggingface.co/"))
            .and_then(|path| path.split_once("/resolve/"))
            .map_or(self.source_repo, |(repo, _)| repo)
    }
}

pub struct ModelFile {
    pub url: &'static str,
    /// Rename the downloaded file to this name (if Some).
    pub rename_to: Option<&'static str>,
    /// Exact size. An installed file of any other size is an older version.
    pub bytes: u64,
}

pub const DEFAULT_MODEL_ID: &str = "parakeet-tdt-0.6b-v3";

pub static MODELS: &[ModelDef] = &[
    // Parakeet and FastConformer URLs point at fixed commits so upstream changes cannot alter what users get.
    // To ship newer files, update the commit and the sizes together.
    ModelDef {
        id: "parakeet-tdt-0.6b-v3",
        name: "Parakeet TDT 0.6b v3",
        engine: Engine::Parakeet,
        description: "Fast and accurate. Detects 25 European languages, including English.",
        author: "NVIDIA",
        source_repo: "nvidia/parakeet-tdt-0.6b-v3",
        license: "CC BY 4.0",
        files: &[
            ModelFile { url: "https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/14bad591109f9512ad41f964d38c55b3c5d4a67e/encoder-model.int8.onnx", rename_to: Some("encoder-model.onnx"), bytes: 636_386_400 },
            ModelFile { url: "https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/14bad591109f9512ad41f964d38c55b3c5d4a67e/decoder_joint-model.int8.onnx", rename_to: Some("decoder_joint-model.onnx"), bytes: 23_543_873 },
            ModelFile { url: "https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/14bad591109f9512ad41f964d38c55b3c5d4a67e/vocab.txt", rename_to: None, bytes: 93_939 },
            ModelFile { url: "https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/14bad591109f9512ad41f964d38c55b3c5d4a67e/config.json", rename_to: None, bytes: 221 },
            ModelFile { url: "https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/14bad591109f9512ad41f964d38c55b3c5d4a67e/nemo128.onnx", rename_to: None, bytes: 138_778 },
        ],
    },
    ModelDef {
        id: "parakeet-ultra-0.6b",
        name: "Parakeet Ultra 0.6b",
        engine: Engine::Parakeet,
        description: "Parakeet v3 tuned further by Moondream, including for background noise. Same 25 languages.",
        author: "Moondream, based on NVIDIA Parakeet v3",
        source_repo: "moondream/parakeet-ultra",
        license: "CC BY 4.0",
        files: &[
            ModelFile { url: "https://huggingface.co/Masterx/parakeet-tdt-0.6b-ultra-onnx/resolve/99b09f030a5a6efeaa13cf2cf54592100ce2c3f1/encoder-model.int8.onnx", rename_to: Some("encoder-model.onnx"), bytes: 652_183_214 },
            ModelFile { url: "https://huggingface.co/Masterx/parakeet-tdt-0.6b-ultra-onnx/resolve/99b09f030a5a6efeaa13cf2cf54592100ce2c3f1/decoder_joint-model.int8.onnx", rename_to: Some("decoder_joint-model.onnx"), bytes: 18_202_004 },
            ModelFile { url: "https://huggingface.co/Masterx/parakeet-tdt-0.6b-ultra-onnx/resolve/99b09f030a5a6efeaa13cf2cf54592100ce2c3f1/vocab.txt", rename_to: None, bytes: 93_939 },
        ],
    },
    ModelDef {
        id: "fastconformer-hr",
        name: "Croatian/Bosnian Compact",
        engine: Engine::FastConformer,
        description: "For Croatian, also works for Bosnian. Best choice for dictation in these languages, and fast on older computers.",
        author: "NVIDIA",
        source_repo: "nvidia/stt_hr_fastconformer_hybrid_large_pc",
        license: "CC BY 4.0",
        files: &[
            ModelFile { url: "https://huggingface.co/Sporer/sherpa-onnx-stt-hr-fastconformer-hybrid-large-pc-int8/resolve/0cb38e63da3c8c16adc38a877a01f3bf7e524c89/encoder.int8.onnx", rename_to: None, bytes: 131_113_680 },
            ModelFile { url: "https://huggingface.co/Sporer/sherpa-onnx-stt-hr-fastconformer-hybrid-large-pc-int8/resolve/0cb38e63da3c8c16adc38a877a01f3bf7e524c89/decoder.int8.onnx", rename_to: None, bytes: 3_464_343 },
            ModelFile { url: "https://huggingface.co/Sporer/sherpa-onnx-stt-hr-fastconformer-hybrid-large-pc-int8/resolve/0cb38e63da3c8c16adc38a877a01f3bf7e524c89/joiner.int8.onnx", rename_to: None, bytes: 913_590 },
            ModelFile { url: "https://huggingface.co/Sporer/sherpa-onnx-stt-hr-fastconformer-hybrid-large-pc-int8/resolve/0cb38e63da3c8c16adc38a877a01f3bf7e524c89/tokens.txt", rename_to: None, bytes: 2_043 },
        ],
    },
    ModelDef {
        id: "whisper-large-v3-turbo-q5_0",
        name: "Whisper Large v3 Turbo (Q5)",
        engine: Engine::Whisper,
        description: "Multilingual, highly accurate. Supports 100+ languages.",
        author: "OpenAI",
        source_repo: "openai/whisper-large-v3-turbo",
        license: "MIT",
        files: &[
            ModelFile { url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin", rename_to: Some("model.bin"), bytes: 574_041_195 },
        ],
    },
    ModelDef {
        id: "whisper-large-v3-turbo-q8_0",
        name: "Whisper Large v3 Turbo (Q8)",
        engine: Engine::Whisper,
        description: "Multilingual, highest accuracy. Higher quality quantization.",
        author: "OpenAI",
        source_repo: "openai/whisper-large-v3-turbo",
        license: "MIT",
        files: &[
            ModelFile { url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q8_0.bin", rename_to: Some("model.bin"), bytes: 874_188_075 },
        ],
    },
    ModelDef {
        id: "whisper-medium-q5_0",
        name: "Whisper Medium (Q5)",
        engine: Engine::Whisper,
        description: "Multilingual, moderate speed and accuracy. Good middle ground.",
        author: "OpenAI",
        source_repo: "openai/whisper-medium",
        license: "MIT",
        files: &[
            ModelFile { url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-medium-q5_0.bin", rename_to: Some("model.bin"), bytes: 539_212_467 },
        ],
    },
    ModelDef {
        id: "whisper-small-q5_1",
        name: "Whisper Small (Q5)",
        engine: Engine::Whisper,
        description: "Multilingual, fastest Whisper model. Smallest download.",
        author: "OpenAI",
        source_repo: "openai/whisper-small",
        license: "MIT",
        files: &[
            ModelFile { url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small-q5_1.bin", rename_to: Some("model.bin"), bytes: 190_085_487 },
        ],
    },
];

pub fn find_model(id: &str) -> Option<&'static ModelDef> {
    MODELS.iter().find(|m| m.id == id)
}

fn models_base_dir() -> PathBuf {
    let data_dir = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
    let app_id = "io.audioshift.desktop";
    data_dir.join(app_id).join("models")
}

pub fn model_dir(id: &str) -> PathBuf {
    models_base_dir().join(id)
}

pub fn model_ready(id: &str) -> bool {
    let def = match find_model(id) {
        Some(d) => d,
        None => return false,
    };
    let dir = model_dir(id);
    for file in def.files {
        let name = file_dest_name(file);
        if !dir.join(name).exists() {
            return false;
        }
    }
    true
}

/// True if the installed file has a different size from the one we ship now.
fn file_outdated(dir: &Path, file: &ModelFile) -> bool {
    std::fs::metadata(dir.join(file_dest_name(file))).is_ok_and(|m| m.len() != file.bytes)
}

/// True if the model works but newer files are available. An outdated model stays usable.
pub fn model_update_available(id: &str) -> bool {
    let Some(def) = find_model(id) else {
        return false;
    };
    let dir = model_dir(id);
    model_ready(id) && def.files.iter().any(|f| file_outdated(&dir, f))
}

/// Files that are missing from `dir` or differ from the current version.
pub fn files_to_download<'a>(def: &'a ModelDef, dir: &Path) -> Vec<&'a ModelFile> {
    def.files
        .iter()
        .filter(|f| !dir.join(file_dest_name(f)).exists() || file_outdated(dir, f))
        .collect()
}

pub fn model_disk_size(id: &str) -> u64 {
    let dir = model_dir(id);
    if !dir.exists() {
        return 0;
    }
    std::fs::read_dir(&dir)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok())
                .filter_map(|e| e.metadata().ok().map(|m| m.len()))
                .sum()
        })
        .unwrap_or(0)
}

pub fn any_model_ready() -> bool {
    MODELS.iter().any(|m| model_ready(m.id))
}

/// Get the destination filename for a model file (after optional rename).
pub fn file_dest_name(file: &ModelFile) -> &str {
    if let Some(name) = file.rename_to {
        name
    } else {
        file.url.rsplit('/').next().unwrap_or("unknown")
    }
}

/// Format approximate bytes as a human-readable label.
pub fn size_label(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.1} GB", bytes as f64 / 1_000_000_000.0)
    } else {
        format!("{} MB", bytes / 1_000_000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: &[ModelFile] = &[
        ModelFile { url: "https://example.com/a.int8.onnx", rename_to: Some("a.onnx"), bytes: 3 },
        ModelFile { url: "https://example.com/vocab.txt", rename_to: None, bytes: 2 },
    ];

    #[test]
    fn files_repo_comes_from_the_download_url() {
        assert_eq!(find_model("fastconformer-hr").unwrap().files_repo(), "Sporer/sherpa-onnx-stt-hr-fastconformer-hybrid-large-pc-int8");
        assert!(MODELS.iter().all(|m| m.files_repo() != m.source_repo));
    }

    #[test]
    fn selects_missing_and_outdated_files() {
        let def = ModelDef {
            id: "test",
            name: "Test",
            engine: Engine::Parakeet,
            description: "",
            author: "Test",
            source_repo: "test/test",
            license: "MIT",
            files: FILES,
        };
        let dir = std::env::temp_dir().join(format!("audioshift-registry-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let names = || -> Vec<&str> {
            files_to_download(&def, &dir).into_iter().map(file_dest_name).collect()
        };

        assert_eq!(names(), ["a.onnx", "vocab.txt"]);
        std::fs::write(dir.join("a.onnx"), "old!").unwrap();
        std::fs::write(dir.join("vocab.txt"), "ok").unwrap();
        assert_eq!(names(), ["a.onnx"]);
        std::fs::write(dir.join("a.onnx"), "new").unwrap();
        assert!(names().is_empty());

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn model_ids_are_unique() {
        for (i, m) in MODELS.iter().enumerate() {
            assert!(MODELS[i + 1..].iter().all(|other| other.id != m.id), "duplicate id {}", m.id);
        }
        assert!(find_model(DEFAULT_MODEL_ID).is_some());
    }
}
