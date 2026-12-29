//! Runs NVIDIA's small Croatian FastConformer transducer. It is fast enough for
//! live dictation on older computers without a graphics card.

use anyhow::{Context, Result};
use ort::session::{builder::GraphOptimizationLevel, Session};
use ort::value::Tensor;
use rustfft::{num_complex::Complex, FftPlanner};
use std::path::Path;

const SAMPLE_RATE: usize = 16000;
const N_FFT: usize = 512;
const WINDOW: usize = 400;
const HOP: usize = 160;
const MELS: usize = 80;
const PREEMPHASIS: f32 = 0.97;
const STATE: usize = 640;
/// Guards against a frame that never yields a blank.
const MAX_TOKENS_PER_FRAME: usize = 10;

pub struct FastConformer {
    encoder: Session,
    decoder: Session,
    joiner: Session,
    tokens: Vec<String>,
    blank: usize,
    filters: Vec<Vec<f32>>,
}

impl FastConformer {
    pub fn load(dir: &Path) -> Result<Self> {
        // Hyper-threads do not help here, and the user is working in another app.
        let threads = num_cpus::get_physical().clamp(1, 4);
        let session = |name: &str| -> Result<Session> {
            let build = || -> ort::Result<Session> {
                Session::builder()?
                    .with_optimization_level(GraphOptimizationLevel::Level3)?
                    .with_intra_threads(threads)?
                    .commit_from_file(dir.join(name))
            };
            build().map_err(|e| anyhow::anyhow!("Failed to load {}: {}", name, e))
        };

        let tokens: Vec<String> = std::fs::read_to_string(dir.join("tokens.txt"))
            .context("Failed to read tokens.txt")?
            .lines()
            .filter_map(|line| line.rsplit_once(' ').map(|(token, _)| token.to_string()))
            .collect();
        let blank = tokens.iter().position(|t| t == "<blk>").context("tokens.txt has no blank token")?;

        Ok(Self {
            encoder: session("encoder.int8.onnx")?,
            decoder: session("decoder.int8.onnx")?,
            joiner: session("joiner.int8.onnx")?,
            tokens,
            blank,
            filters: mel_filters(),
        })
    }

    pub fn transcribe(&mut self, samples: &[f32]) -> Result<String> {
        if samples.len() < WINDOW * 2 {
            return Ok(String::new());
        }
        let ids = self.decode(samples).map_err(|e| anyhow::anyhow!("Transcription failed: {}", e))?;
        let text: String = ids.iter().map(|&id| self.tokens[id].as_str()).filter(|t| *t != "<unk>").collect();
        Ok(tidy(&text.replace('\u{2581}', " ")))
    }

    fn decode(&mut self, samples: &[f32]) -> ort::Result<Vec<usize>> {
        let (features, frames) = log_mel(samples, &self.filters);
        let encoded = self.encoder.run(ort::inputs![
            "audio_signal" => Tensor::from_array(([1, MELS, frames], features))?,
            "length" => Tensor::from_array(([1], vec![frames as i64]))?,
        ])?;
        let (shape, encoded_data) = encoded["outputs"].try_extract_tensor::<f32>()?;
        let (dim, stride) = (shape[1] as usize, shape[2] as usize);
        let steps = (encoded["encoded_lengths"].try_extract_tensor::<i64>()?.1[0] as usize).min(stride);

        let mut ids = Vec::new();
        let mut state = (vec![0.0; STATE], vec![0.0; STATE]);
        let mut predicted = predict(&mut self.decoder, self.blank, &mut state)?;
        for t in 0..steps {
            let frame: Vec<f32> = (0..dim).map(|d| encoded_data[d * stride + t]).collect();
            for _ in 0..MAX_TOKENS_PER_FRAME {
                let joined = self.joiner.run(ort::inputs![
                    "encoder_outputs" => Tensor::from_array(([1, dim, 1], frame.clone()))?,
                    "decoder_outputs" => Tensor::from_array(([1, STATE, 1], predicted.clone()))?,
                ])?;
                let (_, scores) = joined["outputs"].try_extract_tensor::<f32>()?;
                let best = (0..scores.len()).max_by(|&a, &b| scores[a].total_cmp(&scores[b])).unwrap_or(self.blank);
                if best == self.blank {
                    break;
                }
                ids.push(best);
                predicted = predict(&mut self.decoder, best, &mut state)?;
            }
        }
        Ok(ids)
    }
}

/// The model puts a space before punctuation.
fn tidy(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        if !out.is_empty() && !word.starts_with(['.', ',', '?', '!']) {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// Advances the prediction network by one token.
fn predict(decoder: &mut Session, token: usize, state: &mut (Vec<f32>, Vec<f32>)) -> ort::Result<Vec<f32>> {
    let out = decoder.run(ort::inputs![
        "targets" => Tensor::from_array(([1, 1], vec![token as i32]))?,
        "target_length" => Tensor::from_array(([1], vec![1i32]))?,
        "states.1" => Tensor::from_array(([1, 1, STATE], state.0.clone()))?,
        "onnx::LSTM_3" => Tensor::from_array(([1, 1, STATE], state.1.clone()))?,
    ])?;
    *state = (
        out["states"].try_extract_tensor::<f32>()?.1.to_vec(),
        out["74"].try_extract_tensor::<f32>()?.1.to_vec(),
    );
    Ok(out["outputs"].try_extract_tensor::<f32>()?.1.to_vec())
}

/// Log-mel features as NeMo computes them, normalized per band. Laid out as [mel][frame].
fn log_mel(samples: &[f32], filters: &[Vec<f32>]) -> (Vec<f32>, usize) {
    let mut padded = vec![0.0; N_FFT / 2];
    padded.push(samples[0]);
    padded.extend(samples.windows(2).map(|w| w[1] - PREEMPHASIS * w[0]));
    padded.resize(padded.len() + N_FFT / 2, 0.0);

    let window: Vec<f32> = (0..WINDOW)
        .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / (WINDOW - 1) as f32).cos())
        .collect();
    let offset = (N_FFT - WINDOW) / 2;
    let fft = FftPlanner::<f32>::new().plan_fft_forward(N_FFT);
    let frames = samples.len() / HOP;
    let mut out = vec![0.0; MELS * frames];
    let mut buffer = vec![Complex::default(); N_FFT];

    for t in 0..frames {
        buffer.fill(Complex::default());
        for (i, w) in window.iter().enumerate() {
            buffer[offset + i].re = padded[t * HOP + offset + i] * w;
        }
        fft.process(&mut buffer);
        let power: Vec<f32> = buffer[..=N_FFT / 2].iter().map(|c| c.norm_sqr()).collect();
        for (m, filter) in filters.iter().enumerate() {
            let energy: f32 = filter.iter().zip(&power).map(|(f, p)| f * p).sum();
            out[m * frames + t] = (energy + 2f32.powi(-24)).ln();
        }
    }
    for band in out.chunks_exact_mut(frames) {
        let mean = band.iter().sum::<f32>() / frames as f32;
        let variance = band.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / (frames as f32 - 1.0).max(1.0);
        let scale = variance.sqrt() + 1e-5;
        band.iter_mut().for_each(|v| *v = (*v - mean) / scale);
    }
    (out, frames)
}

/// Triangular mel filters on the Slaney scale, matching librosa's defaults.
fn mel_filters() -> Vec<Vec<f32>> {
    let log_step = 6.4f64.ln() / 27.0;
    let to_mel = |hz: f64| if hz < 1000.0 { hz * 3.0 / 200.0 } else { 15.0 + (hz / 1000.0).ln() / log_step };
    let to_hz = |mel: f64| if mel < 15.0 { mel * 200.0 / 3.0 } else { 1000.0 * ((mel - 15.0) * log_step).exp() };
    let top = to_mel(SAMPLE_RATE as f64 / 2.0);
    let points: Vec<f64> = (0..MELS + 2).map(|i| to_hz(top * i as f64 / (MELS + 1) as f64)).collect();
    points
        .windows(3)
        .map(|p| {
            (0..=N_FFT / 2)
                .map(|k| {
                    let hz = (k * SAMPLE_RATE) as f64 / N_FFT as f64;
                    let rise = (hz - p[0]) / (p[1] - p[0]);
                    let fall = (p[2] - hz) / (p[2] - p[1]);
                    (rise.min(fall).max(0.0) * 2.0 / (p[2] - p[0])) as f32
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn removes_spaces_before_punctuation() {
        assert_eq!(super::tidy("  nema temperaturu . Pluća uredna , srce "), "nema temperaturu. Pluća uredna, srce");
    }
}
