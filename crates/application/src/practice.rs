//! Sessões de prática: o rastreador abre/fecha sessões e o serviço grava no histórico.

use std::time::{Duration, Instant};

use domain::{Bpm, HistoryEntry, Meter, PracticeLog, Preset, SessionMode};
use engine::{ControlEvent, TickEvent, TickKind};

use crate::ports::{Clock, TimedTick, TransportObserver};

/// Modo da sessão com a fórmula em que os BPMs dele contam (a do preset: o início e o alvo
/// do speed trainer estão na unidade dela).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PlannedMode {
    pub mode: SessionMode,
    pub meter: Meter,
}

impl PlannedMode {
    /// O modo do preset (`SessionMode::of`), contado na fórmula do preset.
    pub fn of(preset: &Preset) -> Self {
        Self {
            mode: SessionMode::of(preset),
            meter: preset.measure().meter(),
        }
    }

    /// O modo na unidade de `meter` (a fórmula que soa num pedaço). Converte sempre a partir
    /// do plano, nunca de um pedaço para o seguinte: ida e volta (♩. → ♪ → ♩.) não acumula o
    /// arredondamento das 2 casas.
    fn in_meter(self, meter: Meter) -> SessionMode {
        self.mode.for_meter_change(self.meter, meter)
    }
}

/// O que a próxima sessão registra.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SessionPlan {
    pub item_id: Option<u64>,
    pub exercise: String,
    pub mode: PlannedMode,
}

#[derive(Clone, Debug, PartialEq)]
struct OpenSession {
    started: Instant,
    plan: SessionPlan,
    /// Fórmula em que os BPMs contam ([`session_meter`] do último tick).
    meter: Meter,
    /// O modo do plano na unidade de `meter` (fica do início ao fim do pedaço).
    mode: SessionMode,
    bpm_start: Bpm,
    bpm_end: Bpm,
    bpm_max: Bpm,
}

impl OpenSession {
    fn new(started: Instant, plan: SessionPlan, meter: Meter, bpm: Bpm) -> Self {
        let mode = plan.mode.in_meter(meter);
        Self {
            started,
            plan,
            meter,
            mode,
            bpm_start: bpm,
            bpm_end: bpm,
            bpm_max: bpm,
        }
    }

    fn played(&mut self, meter: Meter, bpm: Bpm) {
        self.meter = meter;
        self.bpm_end = bpm;
        if bpm > self.bpm_max {
            self.bpm_max = bpm;
        }
    }

    fn closed(self, now: Instant) -> ClosedSession {
        ClosedSession {
            started: self.started,
            ended: now.max(self.started),
            plan: self.plan,
            mode: self.mode,
            meter: self.meter,
            bpm_start: self.bpm_start,
            bpm_end: self.bpm_end,
            bpm_max: self.bpm_max,
        }
    }
}

/// Um pedaço de sessão encerrado, ainda com instantes monotônicos.
#[derive(Clone, Debug, PartialEq)]
struct ClosedSession {
    pub started: Instant,
    pub ended: Instant,
    pub plan: SessionPlan,
    /// Modo gravado: o do plano na unidade de `meter`.
    pub mode: SessionMode,
    /// Fórmula da sessão: os BPMs contam a unidade dela (pulso e denominador).
    pub meter: Meter,
    pub bpm_start: Bpm,
    pub bpm_end: Bpm,
    pub bpm_max: Bpm,
}

impl ClosedSession {
    pub fn duration(&self) -> Duration {
        self.ended.saturating_duration_since(self.started)
    }

    /// O pedaço limitado a `now` (A9-1): um tick de troca de unidade chega adiantado pela
    /// latência, e o pedaço fechado nele terminaria depois do fechamento da execução (o
    /// Stop); o que passaria de `now` não soou.
    fn until(mut self, now: Instant) -> Self {
        self.started = self.started.min(now);
        self.ended = self.ended.min(now);
        self
    }

    /// `next` continua este pedaço: a mesma unidade dos BPMs e o mesmo modo gravado (dois
    /// vizinhos assim só sobram depois de descartado um pedaço curto entre eles).
    fn continued_by(&self, next: &Self) -> bool {
        self.meter.unit() == next.meter.unit() && self.mode == next.mode
    }

    /// Funde o pedaço seguinte, que continua este (A9-2): vai até o fim dele, com o BPM
    /// final e a fórmula dele e o maior BPM dos dois.
    fn absorb(&mut self, next: Self) {
        self.ended = next.ended;
        self.meter = next.meter;
        self.bpm_end = next.bpm_end;
        if next.bpm_max > self.bpm_max {
            self.bpm_max = next.bpm_max;
        }
    }

    /// A entrada do histórico com `secs` segundos, com o início no relógio local
    /// (`local_now` é o agora de `now`).
    fn entry(
        &self,
        local_now: chrono::DateTime<chrono::FixedOffset>,
        now: Instant,
        secs: u32,
    ) -> HistoryEntry {
        let ago = chrono::Duration::from_std(now.saturating_duration_since(self.started))
            .unwrap_or_default();
        HistoryEntry {
            start: local_now - ago,
            secs,
            item_id: self.plan.item_id,
            exercise: self.plan.exercise.clone(),
            mode: self.mode,
            bpm_start: self.bpm_start,
            bpm_end: self.bpm_end,
            bpm_max: self.bpm_max,
            pulse: self.meter.pulse(),
            den: self.meter.signature().den(),
            // A marca da execução é dada pelo histórico (`PracticeLog::add_run`).
            run: None,
        }
    }
}

/// Uma execução contínua encerrada: os pedaços em que a troca de pulso, de figura, de modo
/// ou da proporção da poli a dividiu, em ordem e contíguos (cada um começa onde o anterior
/// termina, também depois de descartado um pedaço curto: `PracticeTracker::absorb_short`),
/// sem dois vizinhos com a mesma unidade e o mesmo modo (`PracticeTracker::merge_alike`) e
/// sem passar do fechamento. O mínimo de 30 s vale para a execução inteira (RF-20).
#[derive(Clone, Debug, PartialEq)]
struct ClosedRun {
    pieces: Vec<ClosedSession>,
}

impl ClosedRun {
    /// Os pedaços como entradas do histórico. Os segundos de cada pedaço contam desde o
    /// início da execução (`⌊fim − início₀⌋ − ⌊início − início₀⌋`): somados, dão a duração
    /// truncada da execução inteira, e os 30 s valem para ela (15,8 s + 14,7 s = 15 + 15,
    /// não 15 + 14).
    fn entries(
        &self,
        local_now: chrono::DateTime<chrono::FixedOffset>,
        now: Instant,
    ) -> Vec<HistoryEntry> {
        let Some(origin) = self.pieces.first().map(|piece| piece.started) else {
            return Vec::new();
        };
        let whole_secs = |at: Instant| at.saturating_duration_since(origin).as_secs();
        self.pieces
            .iter()
            .map(|piece| {
                let secs = whole_secs(piece.ended).saturating_sub(whole_secs(piece.started));
                piece.entry(local_now, now, u32::try_from(secs).unwrap_or(u32::MAX))
            })
            .collect()
    }
}

/// Fórmula em que o BPM do tick conta: a do tick no Compasso; na polirritmia o BPM conta os
/// pulsos da referência, então a sessão grava o pulso na figura (e o compasso padrão), sem
/// dividir quando a fórmula do preset muda (E6-2).
fn session_meter(t: &TickEvent) -> Meter {
    match t.kind {
        TickKind::Pulse => Meter::default(),
        TickKind::Beat | TickKind::Sub => t.meter,
    }
}

/// Rastreador de sessões (Observador da reprodução). Um pedaço de sessão tem uma unidade de
/// BPM e um modo só: quando a unidade dos ticks muda (outro pulso ou outra figura; a troca
/// vale na virada do compasso) ou o modo do preset muda tocando ([`Self::mode_changed`]:
/// ligar ou desligar o treinador ou o gap, outro alvo, outro gap, outra proporção da poli),
/// o pedaço fecha ali e outro abre com o mesmo exercício, o modo na unidade nova
/// ([`PlannedMode::in_meter`]). Outro item carregado tocando fecha a execução
/// ([`Self::begin_generation`] na mesma geração, A10-2); o mesmo item renomeado só troca o
/// nome dela ([`Self::rename_exercise`], A11-1). Os pedaços de uma execução contínua ficam
/// retidos até ela fechar (geração nova, Stop, `Stopped`, `Finished`) e vão juntos ao
/// histórico; o início da execução (`open_since`, o contador “Sessão”) não muda na divisão.
#[derive(Clone, Debug, Default)]
struct PracticeTracker {
    generation: u32,
    plan: Option<SessionPlan>,
    /// Pedaços já fechados da execução em curso.
    run: Vec<ClosedSession>,
    open: Option<OpenSession>,
    closed: Vec<ClosedRun>,
}

impl PracticeTracker {
    /// Pedaços mais curtos que isto são descartados ao fechar a execução, sem tirar o tempo
    /// deles da execução ([`Self::absorb_short`]): um pedaço aberto num tick que ainda não
    /// soou (o instante dele está à frente pela latência) fecharia com 0 s e passaria a
    /// ditar a unidade do exercício.
    const MIN_PIECE: Duration = Duration::from_secs(1);

    /// Nova geração (Play, troca de item ou do modo de reprodução, Compasso ↔
    /// Polirritmia), ou outro item carregado tocando na mesma geração (salvar como novo,
    /// salvar sobre outro item, sair do setlist, apagar o carregado, apagar o setlist do
    /// carregado; A10-2): fecha a execução anterior, se aberta, e prepara a próxima, que
    /// abre no próximo tick real desta geração (numa geração nova, o 1º compasso real).
    pub fn begin_generation(&mut self, generation: u32, plan: Option<SessionPlan>, now: Instant) {
        self.close(now);
        self.generation = generation;
        self.plan = plan;
    }

    /// Stop pedido pelo usuário, fim do timer ou parada sem pedido (`PlaybackAborted`:
    /// falha do áudio ou o motor parou sozinho): fecha já, com este horário como fim.
    pub fn stop_requested(&mut self, now: Instant) {
        self.close(now);
        self.plan = None;
    }

    /// O modo do preset mudou tocando, na mesma geração (ligar ou desligar o treinador ou o
    /// gap, outro alvo, outro gap, outra proporção da poli): o pedaço em curso fecha agora e
    /// outro abre com o modo novo, na mesma execução e com a mesma fórmula. Antes do 1º compasso real só o plano muda; sem
    /// mudança do modo gravado (só a fórmula do preset mudou) o pedaço continua.
    pub fn mode_changed(&mut self, mode: PlannedMode, now: Instant) {
        let Some(plan) = self.plan.as_mut() else {
            return;
        };
        plan.mode = mode;
        let plan = plan.clone();
        let Some(mut open) = self.open.take() else {
            return;
        };
        if open.mode == mode.in_meter(open.meter) {
            open.plan = plan;
            self.open = Some(open);
            return;
        }
        let (meter, bpm) = (open.meter, open.bpm_end);
        let started = self.split(open, now);
        self.open = Some(OpenSession::new(started, plan, meter, bpm));
    }

    /// O item `item_id` foi renomeado tocando (A11-1): a execução em curso é do mesmo
    /// exercício e vai inteira com o nome novo (os pedaços retidos, o aberto e o plano dos
    /// seguintes), sem fechar. As execuções já fechadas ficam com o nome que tinham.
    pub fn rename_exercise(&mut self, item_id: u64, name: &str) {
        let plans = self
            .plan
            .iter_mut()
            .chain(self.open.iter_mut().map(|open| &mut open.plan))
            .chain(self.run.iter_mut().map(|piece| &mut piece.plan));
        for plan in plans.filter(|plan| plan.item_id == Some(item_id)) {
            plan.exercise = name.to_owned();
        }
    }

    /// Fecha o pedaço em curso em `at` e o guarda na execução; devolve onde o próximo abre
    /// (o fim dele).
    fn split(&mut self, open: OpenSession, at: Instant) -> Instant {
        let piece = open.closed(at);
        let ended = piece.ended;
        self.run.push(piece);
        ended
    }

    /// Fecha a execução em `now` (o fim dela, também quando um tick de troca já agendado
    /// abriu um pedaço adiante: os pedaços são limitados a `now`, A9-1), descarta os
    /// pedaços curtos e funde os vizinhos que sobram iguais.
    fn close(&mut self, now: Instant) {
        if let Some(s) = self.open.take() {
            self.run.push(s.closed(now));
        }
        let pieces = std::mem::take(&mut self.run)
            .into_iter()
            .map(|piece| piece.until(now))
            .collect();
        let pieces = Self::merge_alike(Self::absorb_short(pieces));
        if !pieces.is_empty() {
            self.closed.push(ClosedRun { pieces });
        }
    }

    /// Descarta os pedaços com menos de [`Self::MIN_PIECE`] sem tirar o tempo deles da
    /// execução (A8-1): o pedaço anterior se estende até o fim do descartado (ou, sem
    /// anterior, o seguinte recua até o início dele), e os pedaços continuam contíguos. Os
    /// BPMs do descartado não entram no anterior (podem contar outra unidade); o pedaço
    /// seguinte aberto por [`Self::mode_changed`] (mesma unidade) começa do último BPM dele
    /// (A10-3).
    fn absorb_short(pieces: Vec<ClosedSession>) -> Vec<ClosedSession> {
        let mut kept: Vec<ClosedSession> = Vec::with_capacity(pieces.len());
        let mut leading: Option<Instant> = None;
        for mut piece in pieces {
            if piece.duration() >= Self::MIN_PIECE {
                if let Some(started) = leading.take() {
                    piece.started = started;
                }
                kept.push(piece);
            } else if let Some(previous) = kept.last_mut() {
                previous.ended = previous.ended.max(piece.ended);
            } else {
                leading.get_or_insert(piece.started);
            }
        }
        kept
    }

    /// Funde os pedaços vizinhos com a mesma unidade e o mesmo modo (A9-2): descartado um
    /// pedaço curto entre dois iguais (Livre, 0,6 s de gap, Livre), a execução fica com um
    /// pedaço só, não duas linhas iguais da mesma sessão.
    fn merge_alike(pieces: Vec<ClosedSession>) -> Vec<ClosedSession> {
        let mut merged: Vec<ClosedSession> = Vec::with_capacity(pieces.len());
        for piece in pieces {
            match merged.last_mut() {
                Some(previous) if previous.continued_by(&piece) => previous.absorb(piece),
                _ => merged.push(piece),
            }
        }
        merged
    }

    /// “Registrar sessões” desligado (A8-2): a execução em curso sai sem ir ao histórico
    /// (os pedaços retidos, o aberto e o plano; o contador “Sessão” zera), e nada mais abre
    /// até a próxima geração. As execuções já fechadas, encerradas com a opção ligada,
    /// continuam para o histórico.
    fn discard(&mut self) {
        self.run.clear();
        self.open = None;
        self.plan = None;
    }

    fn take_closed(&mut self) -> Vec<ClosedRun> {
        std::mem::take(&mut self.closed)
    }

    /// Início da execução contínua em curso (o 1º pedaço; a divisão pela troca de pulso não
    /// o muda).
    fn open_since(&self) -> Option<Instant> {
        self.run
            .first()
            .map(|piece| piece.started)
            .or_else(|| self.open.as_ref().map(|s| s.started))
    }
}

impl TransportObserver for PracticeTracker {
    fn on_tick(&mut self, tick: &TimedTick) {
        let t = &tick.tick;
        if t.generation != self.generation
            || t.count_in
            || !matches!(t.kind, TickKind::Beat | TickKind::Pulse)
        {
            return;
        }
        let bpm = Bpm::with_file_precision(f64::from(t.bpm));
        let meter = session_meter(t);
        match self.open.take() {
            // Outra unidade: o pedaço fecha neste tick e o próximo abre nele.
            Some(open) if open.meter.unit() != meter.unit() => {
                let plan = self.plan.clone().unwrap_or_else(|| open.plan.clone());
                let started = self.split(open, tick.at);
                self.open = Some(OpenSession::new(started, plan, meter, bpm));
            }
            Some(mut open) => {
                open.played(meter, bpm);
                self.open = Some(open);
            }
            None => {
                self.open = self
                    .plan
                    .clone()
                    .map(|plan| OpenSession::new(tick.at, plan, meter, bpm));
            }
        }
    }

    fn on_control(&mut self, event: &ControlEvent, now: Instant) {
        match *event {
            ControlEvent::Stopped { generation } | ControlEvent::Finished { generation }
                if generation == self.generation =>
            {
                self.close(now);
                self.plan = None;
            }
            _ => {}
        }
    }
}

/// Dono do histórico e do rastreador de sessões (só memória).
pub(crate) struct PracticeService {
    log: PracticeLog,
    tracker: PracticeTracker,
    enabled: bool,
}

impl PracticeService {
    pub fn new(log: PracticeLog, enabled: bool) -> Self {
        Self {
            log,
            tracker: PracticeTracker::default(),
            enabled,
        }
    }

    pub fn log(&self) -> &PracticeLog {
        &self.log
    }

    /// Início da execução em curso (o contador “Sessão”).
    pub fn session_since(&self) -> Option<Instant> {
        self.tracker.open_since()
    }

    /// Nova geração, ou outro item carregado tocando na mesma geração
    /// (`PracticeTracker::begin_generation`, A10-2): fecha a execução anterior e prepara a
    /// próxima (`None` = não registrar; com “Registrar sessões” desligado também não).
    pub fn begin_generation(&mut self, generation: u32, plan: Option<SessionPlan>, now: Instant) {
        let plan = plan.filter(|_| self.enabled);
        self.tracker.begin_generation(generation, plan, now);
    }

    /// Stop do usuário, fim do timer ou parada sem pedido (`PlaybackAborted`): a sessão
    /// fecha com este horário.
    pub fn stop_requested(&mut self, now: Instant) {
        self.tracker.stop_requested(now);
    }

    /// O item carregado foi renomeado tocando (`PracticeTracker::rename_exercise`).
    pub fn rename_exercise(&mut self, item_id: u64, name: &str) {
        self.tracker.rename_exercise(item_id, name);
    }

    /// O modo do preset mudou tocando (`PracticeTracker::mode_changed`).
    pub fn mode_changed(&mut self, mode: PlannedMode, now: Instant) {
        self.tracker.mode_changed(mode, now);
    }

    /// Liga ou desliga “Registrar sessões” (A8-2). Desligar descarta a execução em curso
    /// (`PracticeTracker::discard`: nada dela é gravado e o contador “Sessão” zera); ligar
    /// vale a partir da próxima geração (Play, troca de item ou do modo de reprodução), quando
    /// o plano da sessão é feito.
    pub fn set_enabled(&mut self, enabled: bool) {
        if self.enabled && !enabled {
            self.tracker.discard();
        }
        self.enabled = enabled;
    }

    /// Converte as execuções fechadas em entradas do histórico (cada execução inteira, com
    /// os 30 s aplicados à soma dos pedaços e a marca de execução dada pelo histórico).
    /// Só há execuções fechadas com a opção ligada (desligada, o rastreador fica sem plano).
    /// Devolve se gravou algo.
    pub fn collect(&mut self, clock: &dyn Clock, now: Instant) -> bool {
        let closed = self.tracker.take_closed();
        let local_now = clock.local_now().fixed_offset();
        let mut changed = false;
        for run in closed {
            changed |= self.log.add_run(run.entries(local_now, now));
        }
        changed
    }
}

impl TransportObserver for PracticeService {
    fn on_tick(&mut self, tick: &TimedTick) {
        self.tracker.on_tick(tick);
    }

    fn on_control(&mut self, event: &ControlEvent, now: Instant) {
        self.tracker.on_control(event, now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeClock;
    use domain::{AccentLevel, Pulse, TimeSignature};
    use engine::Layer;

    fn tick(generation: u32, at: Instant, count_in: bool, bpm: f32) -> TimedTick {
        tick_in(Meter::default(), generation, at, count_in, bpm)
    }

    fn tick_in(meter: Meter, generation: u32, at: Instant, count_in: bool, bpm: f32) -> TimedTick {
        TimedTick {
            tick: TickEvent {
                generation,
                frame: 0,
                kind: TickKind::Beat,
                layer: Layer::Main,
                index: 0,
                sub: 0,
                level: AccentLevel::Accent,
                muted: false,
                count_in,
                bpm,
                meter,
                poly: domain::PolyShape::default(),
                beats_in_bar: meter.beats(),
                bar: 0,
                trainer_bar: 0,
                trainer_beats: meter.beats(),
                bars_to_next: 0,
                snapshot: None,
            },
            at,
        }
    }

    fn plan() -> Option<SessionPlan> {
        Some(plan_with(SessionMode::Free, Meter::default()))
    }

    /// Plano do exercício de teste com o modo contado em `meter`.
    fn plan_with(mode: SessionMode, meter: Meter) -> SessionPlan {
        SessionPlan {
            item_id: Some(3),
            exercise: "Ex".into(),
            mode: PlannedMode { mode, meter },
        }
    }

    fn speed(start: f64, target: f64) -> SessionMode {
        SessionMode::SpeedTrainer {
            start: bpm(start),
            target: bpm(target),
        }
    }

    /// Todos os pedaços fechados, em ordem.
    fn pieces(tr: &mut PracticeTracker) -> Vec<ClosedSession> {
        tr.take_closed()
            .into_iter()
            .flat_map(|run| run.pieces)
            .collect()
    }

    fn bpm(value: f64) -> Bpm {
        Bpm::new(value)
    }

    #[test]
    fn opens_on_first_real_bar_and_closes_on_stop() {
        let t0 = Instant::now();
        let mut tr = PracticeTracker::default();
        tr.begin_generation(1, plan(), t0);
        tr.on_tick(&tick(1, t0, true, 100.0));
        assert!(tr.open_since().is_none());
        tr.on_tick(&tick(1, t0 + Duration::from_secs(2), false, 100.0));
        tr.on_tick(&tick(1, t0 + Duration::from_secs(3), false, 110.0));
        tr.stop_requested(t0 + Duration::from_secs(62));
        tr.on_control(
            &ControlEvent::Stopped { generation: 1 },
            t0 + Duration::from_secs(63),
        );
        let closed = pieces(&mut tr);
        assert_eq!(closed.len(), 1);
        assert_eq!(closed[0].duration(), Duration::from_secs(60));
        assert_eq!(
            (closed[0].bpm_start, closed[0].bpm_max),
            (bpm(100.0), bpm(110.0))
        );
    }

    #[test]
    fn new_generation_closes_once_and_ignores_old_stopped() {
        let t0 = Instant::now();
        let mut tr = PracticeTracker::default();
        tr.begin_generation(1, plan(), t0);
        tr.on_tick(&tick(1, t0, false, 100.0));
        tr.begin_generation(2, plan(), t0 + Duration::from_secs(40));
        tr.on_control(
            &ControlEvent::Stopped { generation: 1 },
            t0 + Duration::from_secs(41),
        );
        tr.on_tick(&tick(2, t0 + Duration::from_secs(42), false, 90.0));
        assert_eq!(tr.take_closed().len(), 1);
        assert!(tr.open_since().is_some());
    }

    /// Ticks pontuados abrem a sessão no pulso pontuado; a troca de pulso fecha o pedaço
    /// na virada e abre outro com o mesmo plano, o speed trainer na unidade nova (X5-2); os
    /// dois pedaços são uma execução só (A6-1).
    #[test]
    fn pulse_change_splits_the_session() {
        let t0 = Instant::now();
        let at = |s| t0 + Duration::from_secs(s);
        let figure = Meter::new(TimeSignature::new(6, 8), Pulse::Figure);
        let dotted = figure.with_pulse(Pulse::Dotted);
        let mut tr = PracticeTracker::default();
        let trainer = plan_with(speed(60.0, 70.0), dotted);
        tr.begin_generation(1, Some(trainer.clone()), t0);
        tr.on_tick(&tick_in(dotted, 1, at(1), false, 60.0));
        tr.on_tick(&tick_in(dotted, 1, at(40), false, 70.0));
        // O pulso muda na virada (♩. → ♪): a sessão divide.
        tr.on_tick(&tick_in(figure, 1, at(50), false, 210.0));
        tr.on_tick(&tick_in(figure, 1, at(90), false, 210.0));
        tr.stop_requested(at(100));
        let runs = tr.take_closed();
        assert_eq!(runs.len(), 1, "uma execução");
        let closed = &runs[0].pieces;
        assert_eq!(closed.len(), 2);
        assert_eq!(
            (
                closed[0].meter.pulse(),
                closed[0].bpm_start,
                closed[0].bpm_max
            ),
            (Pulse::Dotted, bpm(60.0), bpm(70.0))
        );
        assert_eq!((closed[0].started, closed[0].ended), (at(1), at(50)));
        assert_eq!(
            (&closed[0].plan, closed[0].mode),
            (&trainer, speed(60.0, 70.0))
        );
        assert_eq!(
            (
                closed[1].meter.pulse(),
                closed[1].bpm_start,
                closed[1].started
            ),
            (Pulse::Figure, bpm(210.0), at(50))
        );
        assert_eq!(closed[1].mode, speed(180.0, 210.0));
        assert_eq!(closed[1].plan.item_id, trainer.item_id);
    }

    /// Outro numerador (sem trocar o pulso nem a figura) não divide a sessão.
    #[test]
    fn numerator_change_keeps_the_session() {
        let t0 = Instant::now();
        let mut tr = PracticeTracker::default();
        tr.begin_generation(1, plan(), t0);
        let nine = Meter::new(TimeSignature::new(9, 8), Pulse::Dotted);
        let twelve = Meter::new(TimeSignature::new(12, 8), Pulse::Dotted);
        tr.on_tick(&tick_in(nine, 1, t0, false, 60.0));
        tr.on_tick(&tick_in(
            twelve,
            1,
            t0 + Duration::from_secs(40),
            false,
            60.0,
        ));
        tr.stop_requested(t0 + Duration::from_secs(60));
        let closed = pieces(&mut tr);
        assert_eq!((closed.len(), closed[0].meter.pulse()), (1, Pulse::Dotted));
    }

    /// Outra figura (4/4 → 6/8) também divide: os BPMs de cada pedaço contam uma figura só,
    /// e o histórico grava o denominador (E6-6).
    #[test]
    fn denominator_change_splits_the_session() {
        let t0 = Instant::now();
        let at = |s| t0 + Duration::from_secs(s);
        // O mesmo pulso (figura): só a figura muda.
        let six = Meter::new(TimeSignature::new(6, 8), Pulse::Figure);
        let mut tr = PracticeTracker::default();
        tr.begin_generation(1, plan(), t0);
        tr.on_tick(&tick(1, at(0), false, 120.0));
        tr.on_tick(&tick_in(six, 1, at(20), false, 120.0));
        tr.stop_requested(at(50));
        let dens: Vec<u8> = pieces(&mut tr)
            .iter()
            .map(|p| p.meter.signature().den())
            .collect();
        assert_eq!(dens, vec![4, 8]);
    }

    /// A troca de pulso não zera o contador “Sessão” (o início da execução fica) e os
    /// pedaços de 21 s + 29 s entram os dois no histórico; Stop zera (A6-1).
    #[test]
    fn split_run_keeps_its_start_and_is_recorded_whole() {
        let t0 = Instant::now();
        let at = |s| t0 + Duration::from_secs(s);
        let figure = Meter::new(TimeSignature::new(6, 8), Pulse::Figure);
        let dotted = figure.with_pulse(Pulse::Dotted);
        let mut service = PracticeService::new(PracticeLog::default(), true);
        service.begin_generation(1, plan(), t0);
        service.on_tick(&tick_in(dotted, 1, at(1), false, 60.0));
        service.on_tick(&tick_in(figure, 1, at(22), false, 180.0));
        assert_eq!(service.session_since(), Some(at(1)), "o contador não zera");
        service.stop_requested(at(51));
        assert_eq!(service.session_since(), None);
        let (clock, _) = FakeClock::at(2026, 11, 21, 20);
        assert!(service.collect(&clock, at(51)));
        let entries = service.log().entries();
        assert_eq!(
            entries
                .iter()
                .map(|e| (e.secs, e.pulse))
                .collect::<Vec<_>>(),
            vec![(21, Pulse::Dotted), (29, Pulse::Figure)]
        );
        // Uma execução curta inteira (10 s + 15 s) não entra.
        service.begin_generation(2, plan(), at(60));
        service.on_tick(&tick_in(dotted, 2, at(60), false, 60.0));
        service.on_tick(&tick_in(figure, 2, at(70), false, 180.0));
        service.on_control(&ControlEvent::Finished { generation: 2 }, at(85));
        assert!(!service.collect(&clock, at(85)));
        assert_eq!(service.log().entries().len(), 2);
    }

    /// O BPM vai ao histórico com as 2 casas (♩. = 33,33, não 33) e o speed trainer
    /// convertido sai do valor não arredondado (♪ = 99,99) (A6-3).
    #[test]
    fn fractional_bpm_is_kept_with_two_decimals() {
        let t0 = Instant::now();
        let at = |s| t0 + Duration::from_secs(s);
        let figure = Meter::new(TimeSignature::new(6, 8), Pulse::Figure);
        let dotted = figure.with_pulse(Pulse::Dotted);
        let mut tr = PracticeTracker::default();
        tr.begin_generation(1, Some(plan_with(speed(33.33, 40.0), dotted)), t0);
        tr.on_tick(&tick_in(dotted, 1, at(0), false, 33.33));
        tr.on_tick(&tick_in(figure, 1, at(40), false, 99.99));
        tr.stop_requested(at(80));
        let runs = tr.take_closed();
        let closed = &runs[0].pieces;
        assert_eq!(closed[0].bpm_max, bpm(33.33));
        assert_eq!(closed[1].mode, speed(99.99, 120.0));
        let (clock, _) = FakeClock::at(2026, 11, 21, 20);
        let entries = runs[0].entries(clock.local_now().fixed_offset(), at(80));
        assert_eq!((entries[0].max_speed(), entries[0].den), (100, 8));
    }

    /// Na polirritmia o BPM conta os pulsos da referência: a sessão grava o pulso na figura
    /// mesmo com o preset pontuado, e a fórmula do preset não divide a sessão (E6-2).
    #[test]
    fn poly_sessions_are_recorded_in_the_figure_pulse() {
        let t0 = Instant::now();
        let dotted = Meter::new(TimeSignature::new(6, 8), Pulse::Dotted);
        let poly = |meter: Meter, s: u64| {
            let mut t = tick_in(meter, 1, t0 + Duration::from_secs(s), false, 90.0);
            t.tick.kind = TickKind::Pulse;
            t.tick.layer = Layer::B;
            t
        };
        let mut tr = PracticeTracker::default();
        tr.begin_generation(
            1,
            Some(plan_with(SessionMode::Poly { a: 3, b: 2 }, dotted)),
            t0,
        );
        tr.on_tick(&poly(dotted, 0));
        tr.on_tick(&poly(dotted.with_pulse(Pulse::Figure), 20));
        tr.stop_requested(t0 + Duration::from_secs(40));
        let closed = pieces(&mut tr);
        assert_eq!(closed.len(), 1, "a fórmula do preset não divide a poli");
        assert_eq!(closed[0].meter.pulse(), Pulse::Figure);
    }

    fn ms(t0: Instant, ms: u64) -> Instant {
        t0 + Duration::from_millis(ms)
    }

    /// Um pedaço aberto num tick que ainda não soou (o instante dele está à frente pela
    /// latência) e fechado pelo Stop antes dele tem 0 s: é descartado e não passa a ditar a
    /// unidade do exercício (A7-1).
    #[test]
    fn piece_opened_at_an_unsounded_tick_is_discarded() {
        let t0 = Instant::now();
        let six = Meter::new(TimeSignature::new(6, 8), Pulse::Figure);
        let mut service = PracticeService::new(PracticeLog::default(), true);
        service.begin_generation(1, plan(), t0);
        service.on_tick(&tick(1, t0, false, 120.0));
        // A troca para 6/8 vale num tick que soa daqui a 200 ms…
        service.on_tick(&tick_in(six, 1, ms(t0, 40_200), false, 120.0));
        // …e o Stop chega antes dele.
        service.stop_requested(ms(t0, 40_000));
        let (clock, _) = FakeClock::at(2026, 11, 21, 20);
        // A execução termina no Stop, não no tick adiantado (A9-1).
        let ended: Vec<Instant> = service.tracker.closed[0]
            .pieces
            .iter()
            .map(|p| p.ended)
            .collect();
        assert_eq!(ended, vec![ms(t0, 40_000)]);
        assert!(service.collect(&clock, ms(t0, 40_000)));
        let entries = service.log().entries();
        assert_eq!(
            entries.iter().map(|e| (e.secs, e.den)).collect::<Vec<_>>(),
            vec![(40, 4)]
        );
        let key = entries[0].key();
        assert_eq!(
            service.log().speed_unit(&key),
            Some(domain::practice::SpeedUnit::Figures { den: 4 })
        );
    }

    /// Os 30 s valem para a duração da execução, não para a soma dos segundos truncados de
    /// cada pedaço: 15,8 s + 14,7 s = 30,5 s registra (15 + 15) (A7-2).
    #[test]
    fn a_run_of_thirty_seconds_split_in_fractions_is_recorded() {
        let t0 = Instant::now();
        let six = Meter::new(TimeSignature::new(6, 8), Pulse::Figure);
        let mut service = PracticeService::new(PracticeLog::default(), true);
        service.begin_generation(1, plan(), t0);
        service.on_tick(&tick(1, t0, false, 120.0));
        service.on_tick(&tick_in(six, 1, ms(t0, 15_800), false, 120.0));
        service.stop_requested(ms(t0, 30_500));
        let (clock, _) = FakeClock::at(2026, 11, 21, 20);
        assert!(service.collect(&clock, ms(t0, 30_500)));
        let secs: Vec<u32> = service.log().entries().iter().map(|e| e.secs).collect();
        assert_eq!(secs, vec![15, 15]);
    }

    /// Ligar o treinador tocando abre outro pedaço com o modo novo na mesma execução, e
    /// desligá-lo outro de novo; o pedaço fecha no instante da edição e o seguinte começa
    /// ali (A7-3). Só a fórmula do preset mudando (sem mudar o modo gravado) não divide.
    #[test]
    fn mode_change_while_playing_splits_the_run() {
        let t0 = Instant::now();
        let at = |s| t0 + Duration::from_secs(s);
        let four = Meter::default();
        let mut tr = PracticeTracker::default();
        // Antes do 1º compasso real só o plano muda.
        tr.begin_generation(1, plan(), t0);
        let gap = PlannedMode {
            mode: SessionMode::Gap { play: 2, mute: 1 },
            meter: four,
        };
        tr.mode_changed(gap, t0);
        tr.on_tick(&tick(1, at(1), false, 100.0));
        tr.mode_changed(
            PlannedMode {
                mode: speed(100.0, 120.0),
                meter: four,
            },
            at(20),
        );
        tr.on_tick(&tick(1, at(21), false, 104.0));
        tr.mode_changed(
            PlannedMode {
                mode: SessionMode::Free,
                meter: four,
            },
            at(40),
        );
        // Outra fórmula no preset com o mesmo modo gravado: o pedaço continua.
        tr.mode_changed(
            PlannedMode {
                mode: SessionMode::Free,
                meter: Meter::new(TimeSignature::new(6, 8), Pulse::Dotted),
            },
            at(45),
        );
        tr.stop_requested(at(60));
        let runs = tr.take_closed();
        assert_eq!(runs.len(), 1, "uma execução");
        let got: Vec<(SessionMode, Instant, Instant, Bpm)> = runs[0]
            .pieces
            .iter()
            .map(|p| (p.mode, p.started, p.ended, p.bpm_start))
            .collect();
        assert_eq!(
            got,
            vec![
                (gap.mode, at(1), at(20), bpm(100.0)),
                (speed(100.0, 120.0), at(20), at(40), bpm(100.0)),
                (SessionMode::Free, at(40), at(60), bpm(104.0)),
            ]
        );
    }

    /// Geração nova, `Stopped` e `Finished` fecham a execução dividida inteira, num só
    /// `ClosedRun` (A7-6).
    #[test]
    fn every_closing_event_closes_the_split_run_whole() {
        let t0 = Instant::now();
        let at = |s| t0 + Duration::from_secs(s);
        let figure = Meter::new(TimeSignature::new(6, 8), Pulse::Figure);
        let dotted = figure.with_pulse(Pulse::Dotted);
        let closing: [&dyn Fn(&mut PracticeTracker); 3] = [
            &|tr| tr.begin_generation(2, plan(), at(30)),
            &|tr| tr.on_control(&ControlEvent::Stopped { generation: 1 }, at(30)),
            &|tr| tr.on_control(&ControlEvent::Finished { generation: 1 }, at(30)),
        ];
        for close in closing {
            let mut tr = PracticeTracker::default();
            tr.begin_generation(1, plan(), t0);
            tr.on_tick(&tick_in(dotted, 1, at(0), false, 60.0));
            tr.on_tick(&tick_in(figure, 1, at(10), false, 180.0));
            tr.on_tick(&tick_in(dotted, 1, at(20), false, 60.0));
            close(&mut tr);
            let runs = tr.take_closed();
            assert_eq!(
                runs.iter().map(|r| r.pieces.len()).collect::<Vec<_>>(),
                vec![3]
            );
            assert_eq!(runs[0].pieces[2].ended, at(30));
        }
    }

    /// Ida e volta da unidade em 3 pedaços: o speed trainer de cada pedaço sai do plano,
    /// sem acumular o arredondamento das 2 casas (♩. → ♪ → ♩. e ♪ = 100 → ♩. → ♪ = 100,
    /// que convertido de pedaço em pedaço viraria 99,99) (A7-6).
    #[test]
    fn round_trip_of_the_unit_converts_the_mode_without_drift() {
        let t0 = Instant::now();
        let at = |s| t0 + Duration::from_secs(s);
        let figure = Meter::new(TimeSignature::new(6, 8), Pulse::Figure);
        let dotted = figure.with_pulse(Pulse::Dotted);
        let modes = |first: Meter, second: Meter, mode: SessionMode| {
            let mut tr = PracticeTracker::default();
            tr.begin_generation(1, Some(plan_with(mode, first)), t0);
            tr.on_tick(&tick_in(first, 1, at(0), false, 60.0));
            tr.on_tick(&tick_in(second, 1, at(10), false, 60.0));
            tr.on_tick(&tick_in(first, 1, at(20), false, 60.0));
            tr.stop_requested(at(30));
            pieces(&mut tr).iter().map(|p| p.mode).collect::<Vec<_>>()
        };
        assert_eq!(
            modes(dotted, figure, speed(33.33, 40.0)),
            vec![speed(33.33, 40.0), speed(99.99, 120.0), speed(33.33, 40.0)]
        );
        assert_eq!(
            modes(figure, dotted, speed(100.0, 121.0)),
            vec![
                speed(100.0, 121.0),
                speed(33.33, 40.33),
                speed(100.0, 121.0)
            ]
        );
    }

    /// Um pedaço curto descartado não tira o tempo dele da execução: 29,6 s + 0,8 s viram
    /// uma entrada de 30 s (o anterior vai até o fim do descartado) (A8-1).
    #[test]
    fn a_discarded_short_piece_keeps_its_time_in_the_run() {
        let t0 = Instant::now();
        let six = Meter::new(TimeSignature::new(6, 8), Pulse::Figure);
        let mut service = PracticeService::new(PracticeLog::default(), true);
        service.begin_generation(1, plan(), t0);
        service.on_tick(&tick(1, t0, false, 120.0));
        service.on_tick(&tick_in(six, 1, ms(t0, 29_600), false, 120.0));
        service.stop_requested(ms(t0, 30_400));
        let (clock, _) = FakeClock::at(2026, 11, 21, 20);
        assert!(service.collect(&clock, ms(t0, 30_400)));
        let entries = service.log().entries();
        assert_eq!(
            entries.iter().map(|e| (e.secs, e.den)).collect::<Vec<_>>(),
            vec![(30, 4)]
        );
    }

    /// Sem pedaço anterior, o seguinte recua até o início do descartado; os pedaços
    /// continuam contíguos (A8-1).
    #[test]
    fn a_leading_short_piece_moves_the_next_start_back() {
        let t0 = Instant::now();
        let six = Meter::new(TimeSignature::new(6, 8), Pulse::Figure);
        let dotted = six.with_pulse(Pulse::Dotted);
        let mut tr = PracticeTracker::default();
        tr.begin_generation(1, plan(), t0);
        tr.on_tick(&tick(1, t0, false, 120.0));
        tr.on_tick(&tick_in(six, 1, ms(t0, 500), false, 120.0));
        tr.on_tick(&tick(1, ms(t0, 20_000), false, 120.0));
        tr.on_tick(&tick_in(dotted, 1, ms(t0, 20_300), false, 40.0));
        tr.stop_requested(ms(t0, 40_000));
        let got: Vec<(Pulse, Instant, Instant)> = pieces(&mut tr)
            .iter()
            .map(|p| (p.meter.pulse(), p.started, p.ended))
            .collect();
        assert_eq!(
            got,
            vec![
                (Pulse::Figure, t0, ms(t0, 20_300)),
                (Pulse::Dotted, ms(t0, 20_300), ms(t0, 40_000))
            ]
        );
    }

    /// Desligar “Registrar sessões” tocando descarta a execução e zera o contador; religar
    /// na mesma geração não grava nada até o próximo Play (A8-2).
    #[test]
    fn disabling_the_tracking_discards_the_run_in_progress() {
        let t0 = Instant::now();
        let at = |s| t0 + Duration::from_secs(s);
        let six = Meter::new(TimeSignature::new(6, 8), Pulse::Figure);
        let mut service = PracticeService::new(PracticeLog::default(), true);
        service.begin_generation(1, plan(), t0);
        service.on_tick(&tick(1, at(0), false, 120.0));
        service.on_tick(&tick_in(six, 1, at(20), false, 120.0));
        service.set_enabled(false);
        assert_eq!(service.session_since(), None, "o contador zera");
        service.on_tick(&tick(1, at(40), false, 120.0));
        service.set_enabled(true);
        service.on_tick(&tick(1, at(60), false, 120.0));
        assert_eq!(service.session_since(), None, "só no próximo Play");
        service.stop_requested(at(100));
        let (clock, _) = FakeClock::at(2026, 11, 21, 20);
        assert!(!service.collect(&clock, at(100)));
        assert!(service.log().entries().is_empty());
        service.begin_generation(2, plan(), at(110));
        service.on_tick(&tick(2, at(110), false, 120.0));
        service.stop_requested(at(150));
        assert!(service.collect(&clock, at(150)), "ligado de novo no Play");
        assert_eq!(service.log().entries().len(), 1);
    }

    /// Os pedaços de uma execução dividida vão ao histórico com a mesma marca e contam uma
    /// sessão (A7-4).
    #[test]
    fn split_run_is_one_session_in_the_totals() {
        let t0 = Instant::now();
        let at = |s| t0 + Duration::from_secs(s);
        let figure = Meter::new(TimeSignature::new(6, 8), Pulse::Figure);
        let dotted = figure.with_pulse(Pulse::Dotted);
        let mut service = PracticeService::new(PracticeLog::default(), true);
        service.begin_generation(1, plan(), t0);
        service.on_tick(&tick_in(dotted, 1, at(0), false, 60.0));
        service.on_tick(&tick_in(figure, 1, at(20), false, 180.0));
        service.stop_requested(at(50));
        service.begin_generation(2, plan(), at(60));
        service.on_tick(&tick_in(dotted, 2, at(60), false, 60.0));
        service.stop_requested(at(100));
        let (clock, _) = FakeClock::at(2026, 11, 21, 20);
        assert!(service.collect(&clock, at(100)));
        let log = service.log();
        assert_eq!(
            log.entries().iter().map(|e| e.run).collect::<Vec<_>>(),
            vec![Some(1), Some(1), None]
        );
        let today = clock.local_now().date_naive();
        assert_eq!(log.totals(domain::Period::All, today).sessions, 2);
    }

    /// Stop em 29,9 s com a troca de unidade num tick que soa em 30,0 s: a execução fecha
    /// no Stop (29,9 s), não no tick adiantado, e não chega aos 30 s (A9-1).
    #[test]
    fn a_run_closes_at_the_stop_even_with_a_change_tick_ahead() {
        let t0 = Instant::now();
        let six = Meter::new(TimeSignature::new(6, 8), Pulse::Figure);
        let mut service = PracticeService::new(PracticeLog::default(), true);
        service.begin_generation(1, plan(), t0);
        service.on_tick(&tick(1, t0, false, 120.0));
        service.on_tick(&tick_in(six, 1, ms(t0, 30_000), false, 120.0));
        service.stop_requested(ms(t0, 29_900));
        let (clock, _) = FakeClock::at(2026, 11, 21, 20);
        assert!(!service.collect(&clock, ms(t0, 29_900)), "29,9 s não grava");
        assert!(service.log().entries().is_empty());
    }

    /// Livre 20 s, gap 0,6 s (descartado) e Livre 20 s de novo: os dois pedaços Livre que
    /// sobram vizinhos viram uma entrada só, de 40 s (A9-2). Os 110 BPM do gap descartado
    /// não entram no 1º Livre, mas o 2º, aberto pela troca de modo, começa deles: o máximo
    /// da entrada é 110 (A10-3).
    #[test]
    fn equal_neighbours_left_by_a_discarded_piece_are_merged() {
        let t0 = Instant::now();
        let four = Meter::default();
        let mut service = PracticeService::new(PracticeLog::default(), true);
        service.begin_generation(1, plan(), t0);
        service.on_tick(&tick(1, t0, false, 100.0));
        let mode = |mode| PlannedMode { mode, meter: four };
        service.mode_changed(mode(SessionMode::Gap { play: 2, mute: 1 }), ms(t0, 20_000));
        service.on_tick(&tick(1, ms(t0, 20_300), false, 110.0));
        service.mode_changed(mode(SessionMode::Free), ms(t0, 20_600));
        service.on_tick(&tick(1, ms(t0, 30_000), false, 105.0));
        service.stop_requested(ms(t0, 40_600));
        let (clock, _) = FakeClock::at(2026, 11, 21, 20);
        assert!(service.collect(&clock, ms(t0, 40_600)));
        let got: Vec<(u32, SessionMode, Bpm, Bpm, Bpm)> = service
            .log()
            .entries()
            .iter()
            .map(|e| (e.secs, e.mode, e.bpm_start, e.bpm_end, e.bpm_max))
            .collect();
        assert_eq!(
            got,
            vec![(40, SessionMode::Free, bpm(100.0), bpm(105.0), bpm(110.0))]
        );
    }

    /// Tocando 3:2 com o preset em 6/8 pontuado, trocar para 4:3 divide a execução (os dois
    /// pedaços com a mesma marca, uma sessão); mudar só a fórmula do preset na poli não
    /// divide (A9-4).
    #[test]
    fn poly_ratio_change_while_playing_splits_the_run() {
        let t0 = Instant::now();
        let at = |s| t0 + Duration::from_secs(s);
        let dotted = Meter::new(TimeSignature::new(6, 8), Pulse::Dotted);
        let pulse = |s: u64| {
            let mut t = tick_in(dotted, 1, at(s), false, 90.0);
            t.tick.kind = TickKind::Pulse;
            t.tick.layer = Layer::A;
            t
        };
        let poly = |a, b, meter| PlannedMode {
            mode: SessionMode::Poly { a, b },
            meter,
        };
        let mut service = PracticeService::new(PracticeLog::default(), true);
        service.begin_generation(
            1,
            Some(plan_with(SessionMode::Poly { a: 3, b: 2 }, dotted)),
            t0,
        );
        service.on_tick(&pulse(0));
        service.mode_changed(poly(4, 3, dotted), at(20));
        service.on_tick(&pulse(21));
        // Só a fórmula do preset muda (9/8 pontuado): o pedaço continua.
        let nine = Meter::new(TimeSignature::new(9, 8), Pulse::Dotted);
        service.mode_changed(poly(4, 3, nine), at(30));
        assert_eq!(service.tracker.run.len(), 1, "só o pedaço 3:2 fechou");
        service.on_tick(&pulse(31));
        service.stop_requested(at(45));
        let (clock, _) = FakeClock::at(2026, 11, 21, 20);
        assert!(service.collect(&clock, at(45)));
        let log = service.log();
        let got: Vec<(SessionMode, u32, Option<u64>)> = log
            .entries()
            .iter()
            .map(|e| (e.mode, e.secs, e.run))
            .collect();
        assert_eq!(
            got,
            vec![
                (SessionMode::Poly { a: 3, b: 2 }, 20, Some(1)),
                (SessionMode::Poly { a: 4, b: 3 }, 25, Some(1)),
            ]
        );
        let today = clock.local_now().date_naive();
        assert_eq!(log.totals(domain::Period::All, today).sessions, 1);
    }

    /// Os nomes do exercício dos pedaços, por execução fechada.
    fn run_names(tr: &mut PracticeTracker) -> Vec<Vec<String>> {
        tr.take_closed()
            .into_iter()
            .map(|run| run.pieces.into_iter().map(|p| p.plan.exercise).collect())
            .collect()
    }

    /// Renomear o item tocando (A11-1, A12-2): a execução em curso, dividida pela troca de
    /// unidade e de modo, vai inteira com o nome novo (os pedaços retidos, o aberto e o que
    /// abre depois); a execução já fechada e ainda não coletada fica com o nome antigo.
    #[test]
    fn renaming_renames_every_piece_of_the_run_in_progress_only() {
        let t0 = Instant::now();
        let at = |s| t0 + Duration::from_secs(s);
        let figure = Meter::new(TimeSignature::new(6, 8), Pulse::Figure);
        let dotted = figure.with_pulse(Pulse::Dotted);
        let mut tr = PracticeTracker::default();
        tr.begin_generation(1, plan(), t0);
        tr.on_tick(&tick(1, at(0), false, 100.0));
        tr.stop_requested(at(40));
        tr.begin_generation(2, Some(plan_with(SessionMode::Free, dotted)), at(50));
        tr.on_tick(&tick_in(dotted, 2, at(50), false, 60.0));
        // Troca de unidade (♩. → ♪) e de modo: dois pedaços retidos e um aberto.
        tr.on_tick(&tick_in(figure, 2, at(60), false, 180.0));
        let gap = PlannedMode {
            mode: SessionMode::Gap { play: 2, mute: 1 },
            meter: dotted,
        };
        tr.mode_changed(gap, at(70));
        assert_eq!(tr.run.len(), 2);
        tr.rename_exercise(3, "Novo");
        // O pedaço que abre depois (outra troca de unidade) sai do plano renomeado.
        tr.on_tick(&tick_in(dotted, 2, at(80), false, 60.0));
        tr.stop_requested(at(100));
        assert_eq!(
            run_names(&mut tr),
            vec![vec!["Ex".to_owned()], vec!["Novo".to_owned(); 4]]
        );
    }

    /// Renomear na contagem (sem pedaço aberto): o pedaço que abre depois sai com o nome
    /// novo. Renomear outro item não toca no plano, no aberto nem nos retidos (A12-2).
    #[test]
    fn renaming_in_the_count_in_names_the_next_piece_and_spares_other_items() {
        let t0 = Instant::now();
        let at = |s| t0 + Duration::from_secs(s);
        let six = Meter::new(TimeSignature::new(6, 8), Pulse::Figure);
        let mut tr = PracticeTracker::default();
        tr.begin_generation(1, plan(), t0);
        tr.on_tick(&tick(1, at(0), true, 100.0));
        assert!(tr.open.is_none(), "na contagem");
        tr.rename_exercise(3, "Novo");
        tr.on_tick(&tick(1, at(2), false, 100.0));
        tr.stop_requested(at(40));
        assert_eq!(run_names(&mut tr), vec![vec!["Novo".to_owned()]]);
        tr.begin_generation(2, plan(), at(50));
        tr.on_tick(&tick(2, at(50), false, 100.0));
        tr.on_tick(&tick_in(six, 2, at(60), false, 100.0));
        tr.rename_exercise(4, "Outro");
        tr.on_tick(&tick(2, at(70), false, 100.0));
        tr.stop_requested(at(90));
        assert_eq!(run_names(&mut tr), vec![vec!["Ex".to_owned(); 3]]);
    }
}
