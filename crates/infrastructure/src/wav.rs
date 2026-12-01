//! Leitor RIFF/WAV da contagem falada e o preparo do áudio (pico normalizado, silêncio
//! inicial cortado).

/// Áudio decodificado de um WAV (mono).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pcm {
    pub sample_rate: u32,
    pub samples: Vec<f32>,
}

/// Lê um WAV percorrendo os chunks RIFF (sem supor cabeçalho de 44 bytes).
pub(crate) fn decode_wav(bytes: &[u8]) -> Result<Pcm, String> {
    let u16_at = |o: usize| {
        bytes
            .get(o..o + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
    };
    let u32_at = |o: usize| {
        bytes
            .get(o..o + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    if bytes.get(0..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        return Err("não é um arquivo WAV".into());
    }
    let mut format: Option<(u16, u16, u32, u16)> = None;
    let mut data: Option<&[u8]> = None;
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let declared = u32_at(pos + 4).unwrap_or(0);
        let body = pos + 8;
        // `data` de tamanho 0 ou 0xFFFFFFFF (WAV de streaming) vai até o fim do arquivo.
        let size = if id == b"data" && (declared == 0 || declared == u32::MAX) {
            bytes.len() - body
        } else {
            usize::try_from(declared).unwrap_or(usize::MAX)
        };
        let end = body.saturating_add(size).min(bytes.len());
        match id {
            b"fmt " => {
                if size < 16 || end - body < 16 {
                    return Err("chunk fmt curto".into());
                }
                let tag = u16_at(body).ok_or("fmt curto")?;
                let channels = u16_at(body + 2).ok_or("fmt curto")?;
                let rate = u32_at(body + 4).ok_or("fmt curto")?;
                let bits = u16_at(body + 14).ok_or("fmt curto")?;
                // WAVE_FORMAT_EXTENSIBLE: o formato real fica no subformato.
                let tag = if tag == 0xFFFE && size >= 26 {
                    u16_at(body + 24).ok_or("fmt curto")?
                } else {
                    tag
                };
                format = Some((tag, channels, rate, bits));
            }
            b"data" => data = Some(&bytes[body..end]),
            _ => {}
        }
        pos = end.saturating_add(size & 1);
    }
    let (tag, channels, rate, bits) = format.ok_or("WAV sem chunk fmt")?;
    if rate == 0 {
        return Err("WAV com taxa de amostragem 0".into());
    }
    let data = data.ok_or("WAV sem chunk data")?;
    let channels = usize::from(channels.max(1));
    let frames: Vec<f32> = match (tag, bits) {
        (1, 16) => data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0)
            .collect(),
        (3, 32) => data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            // Um não finito vira silêncio no lugar (descartá-lo desalinharia os canais).
            .map(|s| if s.is_finite() { s } else { 0.0 })
            .collect(),
        (1, 8) => data
            .iter()
            .map(|b| (f32::from(*b) - 128.0) / 128.0)
            .collect(),
        _ => return Err(format!("formato WAV não suportado ({tag}/{bits} bits)")),
    };
    #[allow(clippy::cast_precision_loss)]
    let samples = frames
        .chunks(channels)
        .map(|c| c.iter().sum::<f32>() / c.len() as f32)
        .collect();
    Ok(Pcm {
        sample_rate: rate,
        samples,
    })
}

/// Normaliza o pico em 0,9 e corta o silêncio inicial (§4.7): até o 1º pico acima de
/// −40 dBFS, mantendo 1 ms de ataque. O fim fica intacto (finais suaves não se perdem).
pub(crate) fn normalize_and_trim(mut pcm: Pcm) -> Pcm {
    const THRESHOLD: f32 = 0.01; // −40 dBFS, depois de normalizar
    let peak = pcm.samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    if peak > 0.0 {
        let k = 0.9 / peak;
        pcm.samples.iter_mut().for_each(|s| *s *= k);
    }
    let attack = usize::try_from(pcm.sample_rate / 1000).unwrap_or(48);
    let first = pcm
        .samples
        .iter()
        .position(|s| s.abs() > THRESHOLD)
        .unwrap_or(0);
    pcm.samples.drain(..first.saturating_sub(attack));
    pcm
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(chunks: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
        let mut body = b"WAVE".to_vec();
        for (id, data) in chunks {
            body.extend_from_slice(*id);
            body.extend_from_slice(&u32::try_from(data.len()).unwrap().to_le_bytes());
            body.extend_from_slice(data);
            if data.len() % 2 == 1 {
                body.push(0);
            }
        }
        let mut out = b"RIFF".to_vec();
        out.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
        out.extend(body);
        out
    }

    fn fmt(tag: u16, channels: u16, rate: u32, bits: u16) -> Vec<u8> {
        let mut f = Vec::new();
        f.extend_from_slice(&tag.to_le_bytes());
        f.extend_from_slice(&channels.to_le_bytes());
        f.extend_from_slice(&rate.to_le_bytes());
        let block = u32::from(bits / 8) * u32::from(channels);
        f.extend_from_slice(&(rate * block).to_le_bytes());
        f.extend_from_slice(&u16::try_from(block).unwrap().to_le_bytes());
        f.extend_from_slice(&bits.to_le_bytes());
        f
    }

    #[test]
    fn reads_chunks_in_any_order_and_mixes_down() {
        let samples: Vec<u8> = [1000i16, 3000, -2000, -2000]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let bytes = wav(&[
            (b"LIST", vec![1, 2, 3]),
            (b"fmt ", fmt(1, 2, 22_050, 16)),
            (b"data", samples),
        ]);
        let pcm = decode_wav(&bytes).unwrap();
        assert_eq!(pcm.sample_rate, 22_050);
        assert_eq!(pcm.samples.len(), 2);
        assert!((pcm.samples[0] - 2000.0 / 32768.0).abs() < 1e-6);
    }

    #[test]
    fn reads_float_and_extensible_formats() {
        let float: Vec<u8> = [0.5f32, -0.25]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let pcm = decode_wav(&wav(&[(b"fmt ", fmt(3, 1, 16_000, 32)), (b"data", float)])).unwrap();
        assert_eq!(pcm.samples, vec![0.5, -0.25]);
        let mut ext = fmt(0xFFFE, 1, 16_000, 16);
        ext.extend_from_slice(&22u16.to_le_bytes()); // cbSize
        ext.extend_from_slice(&16u16.to_le_bytes()); // bits válidos
        ext.extend_from_slice(&0u32.to_le_bytes()); // máscara de canais
        ext.extend_from_slice(&1u16.to_le_bytes()); // subformato PCM
        ext.extend_from_slice(&[0; 14]);
        let data: Vec<u8> = 16_384i16.to_le_bytes().to_vec();
        let pcm = decode_wav(&wav(&[(b"fmt ", ext), (b"data", data)])).unwrap();
        assert!((pcm.samples[0] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn non_finite_float_samples_become_silence_without_shifting_channels() {
        let float: Vec<u8> = [f32::NAN, 0.5, 0.25, 0.25, f32::INFINITY, -0.5]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let pcm = decode_wav(&wav(&[(b"fmt ", fmt(3, 2, 16_000, 32)), (b"data", float)])).unwrap();
        assert_eq!(
            pcm.samples,
            vec![0.25, 0.25, -0.25],
            "pares (E, D) mantidos"
        );
    }

    #[test]
    fn streaming_data_size_and_truncation() {
        let mut bytes = wav(&[
            (b"fmt ", fmt(1, 1, 8_000, 16)),
            (b"data", vec![0, 64, 0, 64]),
        ]);
        let data_size_at = bytes.len() - 8;
        bytes[data_size_at..data_size_at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(
            decode_wav(&bytes).unwrap().samples.len(),
            2,
            "até o fim do arquivo"
        );
        let truncated = &bytes[..bytes.len() - 1];
        assert_eq!(decode_wav(truncated).unwrap().samples.len(), 1);
    }

    #[test]
    fn rejects_garbage_short_fmt_and_zero_rate() {
        assert!(decode_wav(b"nada").is_err());
        assert!(decode_wav(&wav(&[(b"fmt ", vec![1, 0, 1, 0]), (b"data", vec![0, 0])])).is_err());
        assert!(decode_wav(&wav(&[(b"fmt ", fmt(1, 1, 0, 16)), (b"data", vec![0, 0])])).is_err());
    }

    #[test]
    fn trims_leading_silence_after_normalizing_and_keeps_the_tail() {
        let mut samples = vec![0.0f32; 4800];
        samples.extend([0.05, 0.06, 0.02]);
        samples.extend(vec![0.0005; 100]);
        let pcm = normalize_and_trim(Pcm {
            sample_rate: 48_000,
            samples,
        });
        assert_eq!(pcm.samples.len(), 48 + 3 + 100);
        assert!((pcm.samples.iter().fold(0.0f32, |m, s| m.max(*s)) - 0.9).abs() < 1e-6);
    }
}
