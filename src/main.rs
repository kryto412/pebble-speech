//! pebble-speech: turns a 16 kHz mono 16-bit WAV file into text with tinyasr.
//!
//! pebble-speech --models <folder> --file <wav> --lang <auto|en|ru|uz|uz-Cyrl> [--threads <n>] [--words "a, b"]
//!
//! The text goes to standard output, a reason for a failure to standard error. It never uses the network.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use tinyasr::{DEFAULT_BEAM, DEFAULT_CONTEXT_SCORE, Models, Transcription, lid};

const VAD: &str = "silero_vad.onnx";
const DETECTOR: &str = "tinylid.bin";
const RATE: u32 = 16_000;
/// The start of a recording that decides its language.
const DETECT_SECONDS: usize = 60;

struct Args {
    models: PathBuf,
    file: PathBuf,
    lang: String,
    threads: usize,
    words: Vec<String>,
}

fn parse(mut list: impl Iterator<Item = String>) -> Result<Args, String> {
    let (mut models, mut file, mut lang, mut threads, mut words) = (None, None, "auto".to_string(), 1, Vec::new());
    while let Some(name) = list.next() {
        let value = list.next().ok_or_else(|| format!("{name} needs a value"))?;
        match name.as_str() {
            "--models" => models = Some(PathBuf::from(value)),
            "--file" => file = Some(PathBuf::from(value)),
            "--lang" => lang = value,
            "--threads" => threads = value.parse().map_err(|_| "--threads needs a number")?,
            "--words" => words = value.split(',').map(|w| w.trim().to_string()).filter(|w| !w.is_empty()).collect(),
            _ => return Err(format!("unknown option {name}")),
        }
    }
    Ok(Args {
        models: models.ok_or("--models is missing")?,
        file: file.ok_or("--file is missing")?,
        lang,
        threads: threads.clamp(1, 64),
        words,
    })
}

/// The samples of a 16 kHz mono 16-bit WAV file.
fn samples(wav: &[u8]) -> Result<Vec<f32>, &'static str> {
    if wav.len() < 12 || &wav[..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return Err("not a WAV file");
    }
    let mut at = 12;
    let mut fits = false;
    while let Some(head) = wav.get(at..at + 8) {
        let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        let body = &wav[at + 8..wav.len().min((at + 8).saturating_add(size))];
        if &head[..4] == b"fmt " && body.len() >= 16 {
            let short = |i: usize| u16::from_le_bytes([body[i], body[i + 1]]);
            let rate = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
            fits = short(0) == 1 && short(2) == 1 && rate == RATE && short(14) == 16;
        }
        if &head[..4] == b"data" {
            if !fits {
                return Err("the sound must be 16 kHz, mono, 16-bit");
            }
            return Ok(body.chunks_exact(2).map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32_768.0).collect());
        }
        at = (at + 8).saturating_add(size).saturating_add(size % 2);
    }
    Err("the WAV file has no sound")
}

/// The model file that knows a language.
fn pack(lang: &str) -> Result<&'static str, String> {
    match lang {
        "en" | "ru" => Ok("en-ru-uk.tzf"),
        "uz-Latn" | "uz-Cyrl" => Ok("uz.tzf"),
        _ => Err(format!("unknown language {lang}")),
    }
}

/// None when nobody speaks.
fn detect(folder: &Path, sound: &[f32], threads: usize) -> Result<Option<String>, String> {
    let mut model = lid::Model::from_file(folder.join(DETECTOR))?;
    let vad = std::fs::read(folder.join(VAD)).map_err(|_| "cannot read the voice detector")?;
    model.set_vad(&vad)?;
    model.set_threads(threads);
    let start = &sound[..sound.len().min(DETECT_SECONDS * RATE as usize)];
    Ok(model.detect(start, &["en", "ru", "uz-Latn"]).map(|(lang, _)| lang))
}

fn run() -> Result<String, String> {
    let args = parse(std::env::args().skip(1))?;
    let sound = samples(&std::fs::read(&args.file).map_err(|_| "cannot read the recording")?)?;
    let lang = match args.lang.as_str() {
        "auto" => match detect(&args.models, &sound, args.threads)? {
            Some(lang) => lang,
            None => return Ok(String::new()),
        },
        "uz" => "uz-Latn".to_string(),
        other => other.to_string(),
    };
    let mut models = Models::load_file(args.models.join(pack(&lang)?), args.models.join(VAD))?;
    models.set_threads(args.threads);
    let mut work = Transcription::new(&models, &lang, DEFAULT_BEAM)?;
    if !args.words.is_empty() {
        let words: Vec<&str> = args.words.iter().map(String::as_str).collect();
        work.set_context_phrases(&words, DEFAULT_CONTEXT_SCORE);
    }
    let mut text = String::new();
    // In pieces, so a long recording stays small in memory.
    for piece in sound.chunks(RATE as usize * 30) {
        work.push(piece);
        write_words(&mut work, &mut text);
    }
    work.finish();
    write_words(&mut work, &mut text);
    Ok(if lang == "uz-Latn" { usual_letters(&text) } else { text })
}

/// The model writes Uzbek with the letters of the newer alphabet; most people write sh, ch, o' and g'.
fn usual_letters(text: &str) -> String {
    let all: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 16);
    for (i, &letter) in all.iter().enumerate() {
        let next = all.get(i + 1).copied();
        let pair = match letter {
            'ş' => "sh",
            'ç' => "ch",
            'ö' => "o'",
            'ğ' => "g'",
            'Ş' => "Sh",
            'Ç' => "Ch",
            'Ö' => "O'",
            'Ğ' => "G'",
            'ʼ' | 'ʻ' | '’' | '‘' => "'",
            // Two sounds, as in Is'hoq.
            's' | 'S' if next.is_some_and(|n| matches!(n, 'h' | 'H')) => {
                out.push(letter);
                "'"
            }
            _ => {
                out.push(letter);
                continue;
            }
        };
        let before = i.checked_sub(1).map(|b| all[b]);
        let shouting = letter.is_uppercase() && next.filter(|n| n.is_alphabetic()).or(before).is_some_and(char::is_uppercase);
        if shouting { out.push_str(&pair.to_uppercase()) } else { out.push_str(pair) }
    }
    out
}

fn write_words(work: &mut Transcription, text: &mut String) {
    while let Some(words) = work.next() {
        for word in words {
            if !text.is_empty() && !word.join {
                text.push(' ');
            }
            text.push_str(&word.text);
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(reason) => {
            eprintln!("{reason}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(rate: u32, extra: bool) -> Vec<u8> {
        let mut out = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        out.extend(rate.to_le_bytes());
        out.extend((rate * 2).to_le_bytes());
        out.extend([2, 0, 16, 0]);
        if extra {
            out.extend(b"LIST\x03\0\0\0abc\0");
        }
        out.extend(b"data\x04\0\0\0\0\x40\0\xc0");
        out
    }

    #[test]
    fn reads_sound_also_behind_other_parts() {
        assert_eq!(samples(&wav(16_000, false)).unwrap(), vec![0.5, -0.5]);
        assert_eq!(samples(&wav(16_000, true)).unwrap(), vec![0.5, -0.5]);
    }

    #[test]
    fn refuses_other_files() {
        assert!(samples(b"hello").is_err());
        assert!(samples(&wav(44_100, false)).is_err());
        assert!(samples(&wav(16_000, false)[..40]).is_err());
    }

    #[test]
    fn writes_uzbek_the_usual_way() {
        assert_eq!(usual_letters("Şuningdek, çoy özi toğda eʼlon"), "Shuningdek, choy o'zi tog'da e'lon");
        assert_eq!(usual_letters("BOŞ ŞAHAR Ş"), "BOSH SHAHAR Sh");
        assert_eq!(usual_letters("Ishoq"), "Is'hoq");
    }

    #[test]
    fn reads_the_options() {
        let args = |list: &[&str]| parse(list.iter().map(|s| s.to_string()));
        let got = args(&["--models", "m", "--file", "a.wav", "--threads", "0", "--words", "Pebble, , Tashkent"]).unwrap();
        assert_eq!((got.lang.as_str(), got.threads), ("auto", 1));
        assert_eq!(got.words, ["Pebble", "Tashkent"]);
        assert!(args(&["--file", "a.wav"]).is_err());
        assert!(args(&["--models"]).is_err());
        assert!(pack("de").is_err());
    }
}
