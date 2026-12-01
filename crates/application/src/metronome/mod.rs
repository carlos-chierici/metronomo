//! `MetronomeService`: dono do preset corrente e fachada da reprodução.
//!
//! Compõe a fila de comandos (`CommandQueue`), o espelho do motor (`EngineMirror`), o
//! supervisor do stream (`StreamSupervisor`), o timer do exercício, a pausa ociosa e o
//! relógio do TAP. Política de envio (§4.3): no máximo um `Update` por `update()`, só
//! quando a configuração do motor mudou; Start/Stop/Preview/Notify ficam na fila local
//! até entrarem na porta.

mod commands;
mod mirror;
mod policies;
mod stream;

use std::sync::Arc;
use std::time::{Duration, Instant};

use domain::{BufferMargin, Pitch, PlaybackMode, Preset, SoundKind, XorShift64};
use engine::{ControlEvent, EngineCommand, EngineConfig};

use crate::deadlines::Deadlines;
use crate::ports::{
    AudioPort, LatencyInfo, OutputDevice, PortStatus, StreamInfo, TimedTick, VoiceSamples,
};

use commands::CommandQueue;
use mirror::{EngineFact, EngineMirror};
use policies::{IdleCheck, IdlePolicy, TapClock, TimerCheck, TimerPolicy};
pub use stream::AudioPhase;
pub(crate) use stream::StreamEvent;
use stream::{LossOutcome, StreamSupervisor};

/// Fatos que o controlador repassa (avisos, observadores, configurações).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ServiceEvent {
    TrainerFinished,
    TimerExpired,
    Stream(StreamEvent),
    /// A reprodução parou sem pedido do usuário (falha do áudio ou o motor parou sozinho).
    PlaybackAborted,
    Devices(Vec<OutputDevice>),
}

/// Resultado de uma edição do preset que pode mexer no BPM (±, TAP, rascunho das telas,
/// numerador).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BpmEdit {
    Changed,
    Unchanged,
    /// O treinador controla o BPM enquanto toca: a mudança do BPM (ou a troca de pulso,
    /// que converte o BPM) foi recusada; o que não mexe no BPM vale.
    Locked,
}

/// Configuração para criar o serviço.
pub(crate) struct MetronomeSetup {
    pub preset: Preset,
    pub count_in_bars: u8,
    pub device: Option<String>,
    pub margin: BufferMargin,
    /// A contagem falada ainda está sendo sintetizada (`VoiceInstaller::is_pending`): a 1ª
    /// abertura espera por ela (§4.4 passo 6, A13-1).
    pub voice_pending: bool,
    /// Origem das sementes do silêncio aleatório, uma nova a cada Start (vem de fora: os
    /// testes a fixam).
    pub seed: u64,
}

/// Preset corrente com número de versão (as telas ressincronizam o rascunho por ele).
struct CurrentPreset {
    preset: Preset,
    version: u64,
    count_in_bars: u8,
}

impl CurrentPreset {
    fn get(&self) -> &Preset {
        &self.preset
    }

    fn set(&mut self, next: Preset) {
        self.preset = next;
        self.version += 1;
    }

    fn set_mode(&mut self, mode: PlaybackMode) {
        if self.preset.mode != mode {
            self.preset.mode = mode;
            self.version += 1;
        }
    }

    fn config(&self) -> EngineConfig {
        EngineConfig::from_preset(&self.preset, self.count_in_bars)
    }
}

/// O que o usuário pediu: tocando ou não, a geração corrente e as sementes dos Starts.
struct Playback {
    /// Fica falso no instante do Stop, mesmo com o Stop ainda pendente (§4.4).
    requested: bool,
    generation: u32,
    seeds: XorShift64,
}

impl Playback {
    /// Nova geração (Play, troca de item ou de modo).
    fn begin(&mut self) -> u32 {
        self.generation = self.generation.wrapping_add(1);
        self.requested = true;
        self.generation
    }
}

/// Eventos drenados da porta e ainda não entregues ao controlador (buffers reutilizados).
#[derive(Default)]
struct Observed {
    drained: Vec<TimedTick>,
    fresh: Vec<TimedTick>,
    stale: Vec<TimedTick>,
    controls: Vec<ControlEvent>,
}

impl Observed {
    /// Arquiva os ticks drenados: `fresh` com o stream pronto, senão `stale` (do antigo).
    fn file(&mut self, fresh: bool) {
        let to = if fresh {
            &mut self.fresh
        } else {
            &mut self.stale
        };
        to.append(&mut self.drained);
    }

    fn take_into(
        &mut self,
        fresh: &mut Vec<TimedTick>,
        stale: &mut Vec<TimedTick>,
        controls: &mut Vec<ControlEvent>,
    ) {
        stale.append(&mut self.stale);
        fresh.append(&mut self.fresh);
        controls.append(&mut self.controls);
    }
}

pub(crate) struct MetronomeService {
    port: Box<dyn AudioPort>,
    preset: CurrentPreset,
    playback: Playback,
    queue: CommandQueue,
    mirror: EngineMirror,
    stream: StreamSupervisor,
    timer: TimerPolicy,
    idle: IdlePolicy,
    tap: TapClock,
    observed: Observed,
    events: Vec<ServiceEvent>,
}

impl MetronomeService {
    const PLAYING_TICK: Duration = Duration::from_millis(50);

    pub fn new(mut port: Box<dyn AudioPort>, setup: MetronomeSetup, now: Instant) -> Self {
        let stream = if setup.voice_pending {
            StreamSupervisor::awaiting_voice(setup.device, setup.margin, now)
        } else {
            StreamSupervisor::new(port.as_mut(), setup.device, setup.margin)
        };
        Self {
            port,
            preset: CurrentPreset {
                preset: setup.preset,
                version: 1,
                count_in_bars: setup.count_in_bars,
            },
            playback: Playback {
                requested: false,
                generation: 0,
                seeds: XorShift64::new(setup.seed),
            },
            queue: CommandQueue::default(),
            mirror: EngineMirror::default(),
            stream,
            timer: TimerPolicy::default(),
            idle: IdlePolicy::new(now),
            tap: TapClock::new(now),
            observed: Observed::default(),
            events: Vec::new(),
        }
    }

    // ---- leitura ---------------------------------------------------------------------

    pub fn preset(&self) -> &Preset {
        self.preset.get()
    }

    /// Muda a cada mudança do preset (para ressincronizar rascunhos e gravar o estado).
    pub fn version(&self) -> u64 {
        self.preset.version
    }

    pub fn is_playing(&self) -> bool {
        self.playback.requested
    }

    pub fn generation(&self) -> u32 {
        self.playback.generation
    }

    pub fn phase(&self) -> &AudioPhase {
        self.stream.phase()
    }

    pub fn stream(&self) -> Option<&StreamInfo> {
        self.stream.stream()
    }

    pub fn latency(&self) -> LatencyInfo {
        self.port.latency()
    }

    pub fn voice_available(&self) -> bool {
        self.stream().is_some_and(|s| s.voice_installed)
    }

    /// A voz está pronta mas ainda não entrou no stream (espera o motor parar).
    pub fn voice_pending(&self) -> bool {
        self.stream.voice_pending()
    }

    /// Com o treinador tocando, o BPM não aceita edição manual, nem a troca de pulso que o
    /// converte (as telas desabilitam a linha “Pulso” por esta leitura).
    pub fn trainer_locked(&self) -> bool {
        self.playback.requested && self.preset.get().trainer.enabled
    }

    pub fn tap_count(&self) -> usize {
        self.tap.count()
    }

    pub fn timer_remaining(&self, now: Instant) -> Option<Duration> {
        self.timer
            .remaining(now, &self.preset.get().timer, self.playback.requested)
    }

    // ---- edição ----------------------------------------------------------------------

    /// Edita o preset pela mesma política do rascunho ([`Self::replace_preset`]).
    pub fn edit(&mut self, f: impl FnOnce(&mut Preset)) -> BpmEdit {
        let mut next = self.preset.get().clone();
        f(&mut next);
        self.replace_preset(next)
    }

    /// Substitui o preset (rascunho das telas). O modo só muda por `play`.
    ///
    /// Tocando com o treinador (§4.6.3), o BPM não muda (o treinador manda) e a troca de
    /// pulso é uma edição de BPM: uma edição que converte o BPM de unidade (linha “Pulso”,
    /// ou um numerador que entra ou sai do pontuado na mesma figura) é recusada inteira —
    /// pulso, BPM e alvo ficam como estavam — e devolve `Locked`; a tela recarrega o
    /// rascunho da versão corrente.
    pub fn replace_preset(&mut self, mut next: Preset) -> BpmEdit {
        let current = self.preset.get();
        next.mode = current.mode;
        let mut outcome = BpmEdit::Changed;
        if self.trainer_locked() {
            if current.converts_tempo_to(&next) {
                return BpmEdit::Locked;
            }
            if next.bpm != current.bpm {
                // Tocando com treinador: o BPM inicial não muda (o treinador manda).
                next.bpm = current.bpm;
                outcome = BpmEdit::Locked;
            }
        }
        if next == *current {
            return match outcome {
                BpmEdit::Locked => BpmEdit::Locked,
                _ => BpmEdit::Unchanged,
            };
        }
        if self.playback.requested {
            // Desligar o treinador tocando mantém o andamento que soa, que vira o BPM do
            // preset na unidade do preset: com uma troca de pulso pendente o motor ainda
            // conta a de antes (♪ = 180 com o preset em ♩.), e a regra do domain converte.
            if current.trainer.enabled
                && !next.trainer.enabled
                && let Some(tempo) = self.mirror.last_tempo()
            {
                next.bpm = tempo.in_meter(next.measure().meter());
            }
            // Timer ligado tocando: conta a partir do próximo tempo.
            if next.timer.enabled && !current.timer.enabled {
                self.timer.reset();
            }
        }
        self.preset.set(next);
        outcome
    }

    /// Carrega outro preset; tocando, reinicia (nova geração, com a contagem do novo item).
    /// Devolve se começou uma geração nova.
    pub fn load(&mut self, preset: Preset) -> bool {
        self.preset.set(preset);
        if self.playback.requested {
            self.start_generation();
            return true;
        }
        false
    }

    pub fn set_count_in_bars(&mut self, bars: u8) {
        self.preset.count_in_bars = bars;
    }

    /// ±BPM manual.
    pub fn nudge_bpm(&mut self, delta: i32) -> BpmEdit {
        if self.trainer_locked() {
            return BpmEdit::Locked;
        }
        let bpm = self.preset.get().bpm.offset(delta);
        self.edit(|p| p.bpm = bpm)
    }

    /// Tap tempo (o 1º toque só começa a contagem).
    pub fn tap(&mut self, now: Instant) -> BpmEdit {
        if self.trainer_locked() {
            return BpmEdit::Locked;
        }
        match self.tap.tap(now) {
            Some(bpm) => self.edit(|p| p.bpm = bpm),
            None => BpmEdit::Unchanged,
        }
    }

    /// Numerador do compasso (teclas 1–9) pela regra de escolha do domain
    /// (`Preset::choose_signature`: entrar num composto passa ao pulso pontuado, com o BPM
    /// convertido na mesma figura). Com o treinador tocando, um numerador que converteria o
    /// BPM é recusado como a troca de pulso (`Locked`).
    pub fn set_numerator(&mut self, numerator: u8) -> BpmEdit {
        self.edit(|p| {
            let ts = p.measure().signature().with_num(numerator);
            p.choose_signature(ts);
        })
    }

    // ---- transporte ------------------------------------------------------------------

    /// Toca no modo indicado (Play de outro modo tocando = reinicia no novo modo).
    /// Devolve se começou uma geração nova.
    pub fn play(&mut self, mode: PlaybackMode) -> bool {
        if self.playback.requested && self.preset.get().mode == mode {
            return false;
        }
        self.preset.set_mode(mode);
        self.start_generation();
        true
    }

    fn start_generation(&mut self) {
        let generation = self.playback.begin();
        self.queue.start(generation);
        self.timer.reset();
        self.mirror.begin_generation();
        self.wake_audio();
    }

    /// Para; devolve se estava tocando.
    pub fn stop(&mut self) -> bool {
        if !self.playback.requested {
            return false;
        }
        self.halt();
        // Um Stop pendente cancela um Start pendente. Entregue a um motor parado, ele não
        // faz nada e não espera confirmação (o espelho decide).
        self.queue.stop();
        true
    }

    /// O pedido passa a “parado” (o motor já parou ou vai parar).
    fn halt(&mut self) {
        self.playback.requested = false;
        self.timer.reset();
    }

    pub fn preview(&mut self, sound: SoundKind, pitch: Pitch, now: Instant) {
        let gain = domain::sound::volume_gain(self.preset.get().mix.master).max(0.2);
        self.queue.preview(sound, pitch, gain, now);
        self.wake_audio();
    }

    fn notify(&mut self) {
        self.queue.notify();
        self.wake_audio();
    }

    /// Ativa o stream para um comando: a 1ª abertura, se ainda espera a voz, sai agora;
    /// depois de uma falha, reabre. A pausa ociosa recomeça sozinha: o comando na fila deixa
    /// o motor ocupado.
    fn wake_audio(&mut self) {
        self.stream.wake(self.port.as_mut());
        if !self.port.is_active() {
            self.port.set_active(true);
        }
    }

    // ---- áudio -----------------------------------------------------------------------

    pub fn select_output(&mut self, device: Option<String>, margin: BufferMargin) {
        self.stream
            .select_output(self.port.as_mut(), device, margin);
    }

    pub fn request_devices(&mut self) {
        self.port.request_devices();
    }

    /// “Tentar novamente” depois de uma falha (sem efeito em outra fase).
    pub fn retry(&mut self) {
        self.stream.retry(self.port.as_mut());
    }

    pub fn install_voice(&mut self, voice: VoiceSamples, now: Instant) {
        let idle = self.engine_idle(now);
        self.stream
            .install_voice(self.port.as_mut(), Arc::new(voice), idle);
    }

    /// A síntese da voz falhou: a 1ª abertura, se ainda espera por ela, sai agora.
    pub fn voice_unavailable(&mut self) {
        self.stream.voice_unavailable(self.port.as_mut());
    }

    /// O motor está parado de verdade: nada pedido, nada na fila, nenhum Stop por
    /// confirmar e nenhum som curto soando. Fonte única da pausa ociosa e da voz.
    fn engine_idle(&self, now: Instant) -> bool {
        !self.playback.requested && self.queue.is_empty() && self.mirror.is_idle(now)
    }

    fn on_loss(&mut self, outcome: LossOutcome) {
        self.mirror.engine_replaced();
        if outcome == LossOutcome::GaveUp {
            self.queue.clear();
            // O stream perdido pode seguir tocando: fecha e libera o dispositivo.
            self.port.request_close();
            if self.playback.requested {
                self.halt();
                self.events.push(ServiceEvent::PlaybackAborted);
            }
        }
    }

    /// Retomada depois de (re)abrir o stream (§4.4 passo 4).
    fn resume_after_open(&mut self) {
        self.mirror.engine_replaced();
        if !self.playback.requested {
            // O motor novo está parado: um Stop pendente não tem o que parar.
            self.queue.discard_stops();
            return;
        }
        if self.queue.has_transport() {
            return;
        }
        let generation = self.playback.generation;
        self.queue
            .resume(generation, self.mirror.resume_point(generation));
    }

    // ---- ciclo -----------------------------------------------------------------------

    /// Traz eventos da porta. Ticks drenados sem stream pronto são do stream antigo.
    fn pump(&mut self) {
        let first_control = self.observed.controls.len();
        self.port
            .drain(&mut self.observed.drained, &mut self.observed.controls);
        for i in 0..self.observed.drained.len() {
            let tick = self.observed.drained[i];
            self.observe_tick(&tick);
        }
        for i in first_control..self.observed.controls.len() {
            let control = self.observed.controls[i];
            self.observe_control(control);
        }
        self.observed.file(self.stream.is_ready());
    }

    fn observe_tick(&mut self, timed: &TimedTick) {
        let generation = self.playback.generation;
        self.mirror.observe_tick(timed, generation);
        let t = &timed.tick;
        if self.playback.requested && t.generation == generation && !t.count_in {
            self.timer.on_real_tick(timed.at, &self.preset.get().timer);
        }
    }

    fn observe_control(&mut self, event: ControlEvent) {
        let fact = self.mirror.observe_control(event, self.playback.generation);
        if !self.playback.requested {
            return;
        }
        match fact {
            Some(EngineFact::Finished) => {
                self.halt();
                self.events.push(ServiceEvent::TrainerFinished);
            }
            // Com um Start pendente, ele recomeça a geração (o Stopped é do stream velho).
            Some(EngineFact::StoppedUnexpectedly) if !self.queue.has_start() => {
                self.halt();
                self.events.push(ServiceEvent::PlaybackAborted);
            }
            _ => {}
        }
    }

    /// Move os eventos observados para o controlador. `stale` = ticks do stream antigo
    /// (valem para sessões, não para o visual).
    pub fn take_observed(
        &mut self,
        fresh: &mut Vec<TimedTick>,
        stale: &mut Vec<TimedTick>,
        controls: &mut Vec<ControlEvent>,
    ) {
        self.observed.take_into(fresh, stale, controls);
    }

    pub fn take_events(&mut self) -> Vec<ServiceEvent> {
        let mut events = std::mem::take(&mut self.events);
        events.extend(
            self.stream
                .take_events()
                .into_iter()
                .map(ServiceEvent::Stream),
        );
        events
    }

    /// Avança as máquinas de estado; acrescenta os próximos prazos em `deadlines`.
    pub fn update(&mut self, now: Instant, deadlines: &mut Deadlines) {
        // A perda vem antes do dreno: o que for drenado a partir dela é do stream antigo.
        if let Some(outcome) = self.stream.check(self.port.as_mut(), now, deadlines) {
            self.on_loss(outcome);
        }
        self.pump();
        self.poll_port(now);
        self.mirror.expire(now);
        self.timer_policy(now, deadlines);
        self.flush(now);
        self.idle_policy(now, deadlines);
        let idle = self.engine_idle(now);
        self.stream.reopen_for_voice(self.port.as_mut(), idle);
        self.tap.expire(now, deadlines);
        if self.playback.requested {
            deadlines.add(Some(now + Self::PLAYING_TICK));
        }
        deadlines.add(self.queue.next_deadline(now));
        deadlines.add(self.mirror.next_deadline(now));
        deadlines.add(self.port.next_deadline());
    }

    fn poll_port(&mut self, now: Instant) {
        while let Some(status) = self.port.poll_status() {
            match status {
                PortStatus::Opened(info) => {
                    // Sobras das filas antigas entram antes (como `stale`) e só então o
                    // stream novo vale.
                    self.pump();
                    self.stream.opened(info, now);
                    self.resume_after_open();
                }
                PortStatus::OpenFailed(reason) => {
                    let outcome = self.stream.lost(self.port.as_mut(), reason, now, true);
                    self.on_loss(outcome);
                }
                PortStatus::Devices(list) => self.events.push(ServiceEvent::Devices(list)),
            }
        }
    }

    /// Entrega a fila local e o `Update` (só com o stream pronto).
    fn flush(&mut self, now: Instant) {
        if !self.stream.is_ready() {
            self.queue.hold(now);
            return;
        }
        let config = self.preset.config();
        let seeds = &mut self.playback.seeds;
        let flushed = self
            .queue
            .flush(self.port.as_mut(), now, || config, || seeds.next_u64());
        self.mirror.flushed(flushed, config, now);
        self.send_update(config);
    }

    /// Envia um `Update` quando a configuração do motor mudou (no máximo um por chamada).
    fn send_update(&mut self, config: EngineConfig) {
        if !self.playback.requested
            || self.queue.has_start()
            || !self.port.is_active()
            || !self.mirror.needs_update(&config)
        {
            return;
        }
        if self.port.try_send(EngineCommand::Update(config)).is_ok() {
            self.mirror.config_sent(config);
        }
    }

    fn idle_policy(&mut self, now: Instant, deadlines: &mut Deadlines) {
        let busy = !self.engine_idle(now);
        match self.idle.check(now, busy, self.port.is_active()) {
            IdleCheck::Busy | IdleCheck::Paused => {}
            IdleCheck::Waiting { until } => deadlines.add(Some(until)),
            IdleCheck::Pause => self.port.set_active(false),
        }
    }

    fn timer_policy(&mut self, now: Instant, deadlines: &mut Deadlines) {
        match self
            .timer
            .check(now, &self.preset.get().timer, self.playback.requested)
        {
            TimerCheck::Idle => {}
            TimerCheck::Running { ends } => deadlines.add(Some(ends)),
            TimerCheck::Expired => {
                self.stop();
                self.notify();
                self.events.push(ServiceEvent::TimerExpired);
            }
        }
    }
}

#[cfg(test)]
mod tests;
