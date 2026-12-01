//! O adaptador cpal/WASAPI da thread de controle: [`CpalBackend`] implementa a fronteira
//! [`StreamBackend`] (abrir, play/pausa, enumerar, conferir o padrão) com as chamadas do cpal.
//! Toda chamada daqui roda na thread de controle, no MTA (`audio_control`).
//!
//! O padrão do Windows é aberto pelo endpoint, com `Activate` síncrono, e não pela ativação
//! assíncrona do cpal (`ActivateAudioInterfaceAsync`, no pool de threads do Windows): ver
//! [`OutputTarget`] e [`DefaultRoute`] (V13-1).

use std::sync::Arc;
use std::time::{Duration, Instant};

use application::ports::{LostReason, OutputDevice, StreamInfo, VoiceSamples, Waker};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use domain::BufferMargin;
use engine::{Engine, SoundBank};

use crate::audio_control::StreamBackend;
use crate::default_route::DefaultRoute;
use crate::stream_callback::{CallbackRunner, StreamEnds, StreamErrors, StreamShared, open_error};

/// Prazo passado ao cpal para a ativação do cliente de áudio. Só a ativação assíncrona o
/// usa, e o app não a usa mais (o padrão abre pelo endpoint, com `Activate` síncrono); fica
/// como guarda caso o cpal volte a ativar assim. A guarda real contra uma chamada travada na
/// thread de controle são os prazos do `CpalAudioPort` (§4.4).
const ACTIVATION_TIMEOUT: Duration = Duration::from_secs(2);

/// As chamadas do cpal/WASAPI.
pub(crate) struct CpalBackend;

/// O stream aberto e, se ele toca no padrão do Windows, a rota que confere se o padrão mudou.
/// Opaco fora deste módulo (campos privados, sem construtor): é `pub(crate)` só por ser o
/// `Stream` da fronteira [`StreamBackend`], que o Rust exige tão visível quanto ela.
pub(crate) struct OpenStream {
    stream: cpal::Stream,
    route: Option<DefaultRoute>,
}

impl StreamBackend for CpalBackend {
    type Stream = OpenStream;

    fn open(
        &mut self,
        device: Option<&str>,
        margin: BufferMargin,
        voice: Option<&VoiceSamples>,
        waker: Arc<dyn Waker>,
    ) -> Result<(OpenStream, StreamInfo, StreamEnds), LostReason> {
        open_stream(device, margin, voice, waker)
    }

    fn set_playing(&mut self, stream: &OpenStream, active: bool) {
        let result = if active {
            stream.stream.play()
        } else {
            stream.stream.pause()
        };
        if let Err(e) = result {
            log::warn!("play/pause: {e}");
        }
    }

    fn enumerate(&mut self) -> Vec<OutputDevice> {
        enumerate()
    }

    fn watched(&self, stream: &OpenStream) -> bool {
        stream.route.as_ref().is_some_and(DefaultRoute::pending)
    }

    fn watch(&mut self, stream: &mut OpenStream) {
        if let Some(route) = stream.route.as_mut() {
            route.check(|| default_output_id(&cpal::default_host()));
        }
    }
}

fn device_name(device: &cpal::Device) -> String {
    device
        .description()
        .map(|d| d.name().to_owned())
        .unwrap_or_else(|_| "Dispositivo sem nome".to_owned())
}

/// O endpoint que é o padrão do Windows agora (`None` = nenhum).
fn default_output_id(host: &cpal::Host) -> Option<String> {
    host.default_output_device()
        .and_then(|d| d.id().ok())
        .map(|id| id.to_string())
}

fn enumerate() -> Vec<OutputDevice> {
    let host = cpal::default_host();
    let default_id = default_output_id(&host);
    match host.output_devices() {
        Ok(devices) => devices
            .filter_map(|d| {
                let id = d.id().ok()?.to_string();
                Some(OutputDevice {
                    is_default: Some(&id) == default_id.as_ref(),
                    name: device_name(&d),
                    id,
                })
            })
            .collect(),
        Err(e) => {
            log::warn!("enumeração de dispositivos falhou: {e}");
            Vec::new()
        }
    }
}

/// O dispositivo de um endpoint (pelo `DeviceId` em texto), se ele está ativo.
fn device_by_text_id(host: &cpal::Host, id: &str) -> Option<cpal::Device> {
    let parsed = id.parse::<cpal::DeviceId>().ok()?;
    host.device_by_id(&parsed)
}

/// Onde o stream vai tocar.
struct OutputTarget {
    device: cpal::Device,
    /// O endpoint do padrão do Windows, se é ele (a rota a seguir); `None` para o escolhido.
    follows_default: Option<String>,
}

impl OutputTarget {
    /// O dispositivo salvo, se ainda existe; senão o padrão do Windows, aberto pelo endpoint
    /// que é o padrão agora (`Activate` síncrono nesta thread) e não pelo padrão virtual do
    /// cpal (`ActivateAudioInterfaceAsync`, V13-1).
    fn resolve(host: &cpal::Host, saved: Option<&str>) -> Option<Self> {
        if let Some(device) = saved.and_then(|id| device_by_text_id(host, id)) {
            return Some(Self {
                device,
                follows_default: None,
            });
        }
        let endpoint = default_output_id(host)?;
        let device = device_by_text_id(host, &endpoint)?;
        Some(Self {
            device,
            follows_default: Some(endpoint),
        })
    }
}

/// Erros em que vale tentar de novo com o buffer padrão do driver: a configuração foi
/// recusada. O tempo-limite da ativação (um `BackendError` que a classificação dá como
/// serviço indisponível) não entra: repetir estouraria o prazo do port (§4.4).
fn buffer_refused(error: &cpal::Error) -> bool {
    matches!(
        error.kind(),
        cpal::ErrorKind::UnsupportedConfig
            | cpal::ErrorKind::InvalidInput
            | cpal::ErrorKind::BackendError
    ) && open_error(error) != LostReason::HostUnavailable
}

/// A rota de um stream que toca no padrão (`follows_default`): a troca do padrão chega pelo
/// mesmo estado de erro do callback do cpal (a classificação e a regra da 1ª perda são uma
/// só, e a UI é acordada do mesmo jeito).
fn route_for(
    follows_default: Option<String>,
    shared: &Arc<StreamShared>,
    waker: &Arc<dyn Waker>,
) -> Option<DefaultRoute> {
    follows_default.map(|endpoint| {
        DefaultRoute::new(
            endpoint,
            StreamErrors::new(Arc::clone(shared), Arc::clone(waker)),
        )
    })
}

fn open_stream(
    device_id: Option<&str>,
    margin: BufferMargin,
    voice: Option<&VoiceSamples>,
    waker: Arc<dyn Waker>,
) -> Result<(OpenStream, StreamInfo, StreamEnds), LostReason> {
    let host = cpal::default_host();
    let OutputTarget {
        device,
        follows_default,
    } = OutputTarget::resolve(&host, device_id).ok_or(LostReason::DeviceGone)?;
    let default = device.default_output_config().map_err(|e| open_error(&e))?;
    let channels = default.channels();
    let sample_rate = default.sample_rate();
    let words = voice.map(|v| (v.words.as_slice(), v.sample_rate));
    let bank = Arc::new(SoundBank::build(sample_rate, words));
    let voice_installed = bank.has_voice();

    let attempt = |buffer: cpal::BufferSize| -> Result<(cpal::Stream, StreamEnds), cpal::Error> {
        let config = cpal::StreamConfig {
            channels,
            sample_rate,
            buffer_size: buffer,
        };
        let (mut runner, ends) = CallbackRunner::new(Engine::new(Arc::clone(&bank)), channels);
        let on_error = StreamErrors::new(Arc::clone(&ends.shared), Arc::clone(&waker)).callback();
        let data_callback = move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
            let ts = info.timestamp();
            let latency = ts.playback.saturating_duration_since(ts.callback);
            runner.render(data, latency, Instant::now());
        };
        let stream = device.build_output_stream::<f32, _, _>(
            config,
            data_callback,
            on_error,
            Some(ACTIVATION_TIMEOUT),
        )?;
        Ok((stream, ends))
    };

    let requested = margin
        .frames()
        .map_or(cpal::BufferSize::Default, cpal::BufferSize::Fixed);
    let (stream, ends) = match attempt(requested) {
        Ok(ok) => ok,
        Err(first) if requested != cpal::BufferSize::Default && buffer_refused(&first) => {
            log::warn!("buffer fixo recusado ({first}); usando o padrão");
            attempt(cpal::BufferSize::Default).map_err(|e| open_error(&e))?
        }
        Err(e) => return Err(open_error(&e)),
    };
    let info = StreamInfo {
        device_name: device_name(&device),
        sample_rate,
        channels,
        period_frames: stream.buffer_size().ok(),
        voice_installed,
    };
    let route = route_for(follows_default, &ends.shared, &waker);
    Ok((OpenStream { stream, route }, info, ends))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stream_callback::LostCode;
    use crate::stream_callback::tests::runner;
    use crate::test_support::CountingWaker;

    /// A rota do stream no padrão informa pelo estado de erro do stream: outro padrão dá
    /// `Invalidated` e acorda a UI; nenhum padrão dá `DeviceGone`; o escolhido não tem rota
    /// (I13-5).
    #[test]
    fn the_route_reports_through_the_stream_errors_and_wakes_the_ui() {
        for (current, lost) in [
            (Some("caixas".to_owned()), LostCode::Invalidated),
            (None, LostCode::DeviceGone),
        ] {
            let (_, ends) = runner();
            let counting = Arc::new(CountingWaker::default());
            let waker: Arc<dyn Waker> = counting.clone();
            let mut route = route_for(Some("fone".into()), &ends.shared, &waker).expect("rota");
            route.check(|| Some("fone".into()));
            assert_eq!(ends.shared.lost(), LostCode::None, "o mesmo padrão");
            assert_eq!(counting.count(), 0);
            route.check(|| current.clone());
            assert_eq!(ends.shared.lost(), lost, "{current:?}");
            assert_eq!(counting.count(), 1, "a UI acordou");
        }
        let (_, ends) = runner();
        let waker: Arc<dyn Waker> = Arc::new(CountingWaker::default());
        assert!(
            route_for(None, &ends.shared, &waker).is_none(),
            "o escolhido não segue o padrão"
        );
    }

    /// O padrão do Windows abre pelo endpoint (`Activate` síncrono), não pelo dispositivo
    /// padrão virtual do cpal, cuja ativação (`ActivateAudioInterfaceAsync`) roda no pool de
    /// threads do Windows e falha com `RPC_E_CHANGED_MODE` quando uma delas virou STA; e só o
    /// padrão é seguido (V13-1). Precisa de uma saída de áudio: sem nenhuma, o teste avisa
    /// que pulou.
    #[cfg(windows)]
    #[test]
    fn the_default_output_opens_through_its_endpoint_and_is_followed() {
        let _apartment = crate::com_apartment::MultiThreadedApartment::enter();
        let host = cpal::default_host();
        let Some(virtual_default) = host.default_output_device() else {
            eprintln!("pulado: nenhuma saída de áudio nesta máquina");
            return;
        };
        let endpoint = default_output_id(&host).expect("id do padrão");
        let target = OutputTarget::resolve(&host, None).expect("o padrão");
        assert!(
            target.device != virtual_default,
            "aberto pelo endpoint, não pelo padrão virtual do cpal"
        );
        assert_eq!(
            target.device.id().ok().map(|id| id.to_string()),
            Some(endpoint.clone())
        );
        assert_eq!(target.follows_default.as_deref(), Some(endpoint.as_str()));
        let gone = OutputTarget::resolve(&host, Some("wasapi:sumiu")).expect("o padrão");
        assert_eq!(
            gone.follows_default.as_deref(),
            Some(endpoint.as_str()),
            "o salvo sumiu: toca no padrão e o segue"
        );
        let chosen = OutputTarget::resolve(&host, Some(&endpoint)).expect("o escolhido");
        assert_eq!(
            chosen.follows_default, None,
            "o escolhido não segue o padrão"
        );
    }

    #[test]
    fn only_a_refused_configuration_retries_with_the_default_buffer() {
        use cpal::{Error, ErrorKind as K};
        assert!(buffer_refused(&Error::new(K::UnsupportedConfig)));
        assert!(buffer_refused(&Error::new(K::InvalidInput)));
        assert!(buffer_refused(&Error::with_message(
            K::BackendError,
            "AUDCLNT_E_BUFFER_SIZE_ERROR"
        )));
        // Tempo-limite da ativação: repetir estouraria o prazo de 4 s do port.
        let timeout = std::io::Error::from_raw_os_error(-2_147_023_436).to_string();
        assert!(!buffer_refused(&Error::with_message(
            K::BackendError,
            timeout
        )));
        assert!(!buffer_refused(&Error::new(K::DeviceBusy)));
        assert!(!buffer_refused(&Error::new(K::HostUnavailable)));
    }
}
