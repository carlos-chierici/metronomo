//! Contagem falada via `Windows.Media.SpeechSynthesis` (`WinRtVoiceSynthesizer`). Só a
//! síntese fica aqui, com o `unsafe` do WinRT; o WAV é lido em `wav` e a thread que entrega o
//! resultado é a de `voice_worker`.
#![allow(unsafe_code)]

use application::ports::{VoiceSamples, VoiceSynthesizer};
use domain::TimeSignature;

use crate::voice_worker::voice_unavailable;

const PT_WORDS: [&str; 16] = [
    "um",
    "dois",
    "três",
    "quatro",
    "cinco",
    "seis",
    "sete",
    "oito",
    "nove",
    "dez",
    "onze",
    "doze",
    "treze",
    "catorze",
    "quinze",
    "dezesseis",
];
const EN_WORDS: [&str; 16] = [
    "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven",
    "twelve", "thirteen", "fourteen", "fifteen", "sixteen",
];
// Uma palavra por tempo do maior compasso, nas duas línguas (o limite vem do domain).
const _: () = assert!(
    PT_WORDS.len() >= TimeSignature::MAX_BEATS as usize && EN_WORDS.len() == PT_WORDS.len()
);

/// Sintetizador WinRT (roda numa thread própria).
pub struct WinRtVoiceSynthesizer;

impl VoiceSynthesizer for WinRtVoiceSynthesizer {
    fn synthesize_counts(&self, max: u8) -> Result<VoiceSamples, String> {
        synthesize(usize::from(max).clamp(1, PT_WORDS.len()))
            .map_err(|e| voice_unavailable(Some(&e)))
    }
}

#[cfg(windows)]
fn synthesize(count: usize) -> Result<VoiceSamples, String> {
    use windows::Media::SpeechSynthesis::{
        SpeechAppendedSilence, SpeechSynthesizer, VoiceInformation,
    };
    use windows::Storage::Streams::DataReader;
    use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
    use windows::core::HSTRING;

    use crate::wav::{decode_wav, normalize_and_trim};

    /// Desfaz o `RoInitialize` ao sair (só se esta thread o fez).
    struct WinRt(bool);
    impl Drop for WinRt {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: par do `RoInitialize` bem-sucedido nesta mesma thread.
                unsafe { RoUninitialize() };
            }
        }
    }

    // SAFETY: inicializa o WinRT nesta thread (MTA); chamada sem ponteiros.
    let init = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let _winrt = match init {
        Ok(()) => WinRt(true),
        // Já inicializado em outro modo: dá para usar assim mesmo.
        Err(e) if e.code() == RPC_E_CHANGED_MODE => WinRt(false),
        Err(e) => return Err(format!("WinRT indisponível: {}", e.message())),
    };
    let err = |e: windows::core::Error| e.message();
    let synth = SpeechSynthesizer::new().map_err(err)?;
    let language_of = |v: &VoiceInformation| {
        v.Language()
            .map(|l| l.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    };
    // Preferência: a voz padrão se for pt; pt-BR; qualquer pt; a padrão se for en; qualquer en.
    let default = SpeechSynthesizer::DefaultVoice().ok();
    let voices = SpeechSynthesizer::AllVoices().map_err(err)?;
    let all: Vec<VoiceInformation> = (0..voices.Size().map_err(err)?)
        .filter_map(|i| voices.GetAt(i).ok())
        .collect();
    let pick = |prefix: &str| -> Option<VoiceInformation> {
        default
            .clone()
            .filter(|d| language_of(d).starts_with(prefix))
            .or_else(|| {
                (prefix == "pt")
                    .then(|| all.iter().find(|v| language_of(v) == "pt-br").cloned())
                    .flatten()
            })
            .or_else(|| {
                all.iter()
                    .find(|v| language_of(v).starts_with(prefix))
                    .cloned()
            })
    };
    let (voice, words) = match (pick("pt"), pick("en")) {
        (Some(v), _) => (v, &PT_WORDS),
        (None, Some(v)) => (v, &EN_WORDS),
        (None, None) => return Err("nenhuma voz em português ou inglês instalada".into()),
    };
    let language = language_of(&voice);
    synth.SetVoice(&voice).map_err(err)?;
    if let Ok(options) = synth.Options() {
        let _ = options.SetAppendedSilence(SpeechAppendedSilence::Min);
    }
    let mut out = Vec::with_capacity(count);
    let mut rate = 0;
    for word in words.iter().take(count) {
        let stream = synth
            .SynthesizeTextToStreamAsync(&HSTRING::from(*word))
            .map_err(err)?
            .join()
            .map_err(err)?;
        let size = u32::try_from(stream.Size().map_err(err)?)
            .map_err(|_| "áudio grande demais".to_owned())?;
        let reader =
            DataReader::CreateDataReader(&stream.GetInputStreamAt(0).map_err(err)?).map_err(err)?;
        let loaded = reader.LoadAsync(size).map_err(err)?.join().map_err(err)?;
        let mut buffer = vec![0u8; usize::try_from(loaded.min(size)).unwrap_or(0)];
        reader.ReadBytes(&mut buffer).map_err(err)?;
        let pcm = normalize_and_trim(decode_wav(&buffer)?);
        if rate == 0 {
            rate = pcm.sample_rate;
        }
        let samples = if pcm.sample_rate == rate {
            pcm.samples
        } else {
            engine::resample_linear(&pcm.samples, pcm.sample_rate, rate)
        };
        out.push(samples);
    }
    Ok(VoiceSamples {
        sample_rate: rate,
        words: out,
        language,
    })
}

#[cfg(not(windows))]
fn synthesize(_count: usize) -> Result<VoiceSamples, String> {
    Err("disponível só no Windows".into())
}
