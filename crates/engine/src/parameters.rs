//! Classes de parâmetro (§4.5): quando cada campo de uma configuração nova passa a valer.
//!
//! - Imediata (próxima voz): mixagem, timbre, camadas, ação final do treinador.
//! - Por segmento / por ciclo: subdivisão, máscara, swing, níveis (se a fórmula não mudou),
//!   pulsos A/B, referência e duração do ciclo — o `SegmentPlan` congela o que o segmento
//!   corrente usa.
//! - Numerador: vale já (estende ou fecha o compasso corrente pelos tempos efetivos que ele
//!   dá, §4.5); os níveis da fórmula nova esperam o próximo compasso.
//! - BPM manual (treinador desligado): já, com preservação de fase.
//! - Por compasso: fórmula (denominador, numerador e pulso, com os níveis que trazem), gap,
//!   % aleatório e programa do treinador (ligar, desligar, reiniciar).
//! - Pulso (figura ↔ pontuado): por compasso, junto com o que ele muda na forma do tempo
//!   (tempos efetivos, subdivisão, máscara, swing e o BPM convertido): o compasso corrente
//!   termina como começou e o seguinte já toca no pulso novo. Na contagem, a forma do
//!   pulso vale no compasso de contagem seguinte (o treinador, o gap e os acentos esperam
//!   o 1º compasso real).

use domain::Meter;

use crate::command::{EngineConfig, same_trainer_program};

/// Efeitos de um `Update` que o agendador precisa executar.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct UpdateEffects {
    /// BPM manual novo: reajustar o segmento corrente.
    pub retime_bpm: Option<f64>,
    /// O plano do treinador foi trocado (só a ação final mudou).
    pub trainer_replaced: bool,
}

/// Efeitos da aplicação das pendências no início de um compasso.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct BarEffects {
    /// O programa do treinador recomeça no compasso 0.
    pub restart_trainer: bool,
}

/// Guarda as mudanças que esperam o próximo compasso e aplica a política das classes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ParameterPolicy {
    pending_bar: Option<EngineConfig>,
    /// Fórmula do compasso corrente, fixada no início dele (o numerador vale ao vivo em
    /// `cfg.meter`, mas os níveis e as pendências se comparam com a fórmula da virada).
    bar_meter: Meter,
}

impl ParameterPolicy {
    pub fn new(cfg: &EngineConfig) -> Self {
        Self {
            pending_bar: None,
            bar_meter: cfg.meter,
        }
    }

    /// Recomeça (Start) com a configuração dada, sem pendências.
    pub fn reset(&mut self, cfg: &EngineConfig) {
        *self = Self::new(cfg);
    }

    /// Tempos efetivos em vigor no início do compasso corrente (a rampa do treinador usa
    /// estes, não os ao vivo, para não voltar se o numerador mudar no meio).
    pub fn bar_beats(&self) -> u8 {
        self.bar_meter.beats()
    }

    /// Recebe uma configuração nova enquanto toca e atualiza `cfg` com o que vale já.
    pub fn update(&mut self, cfg: &mut EngineConfig, new: &EngineConfig) -> UpdateEffects {
        let old = *cfg;
        // A configuração como estava no início do compasso, quanto aos campos por compasso
        // (o numerador vale ao vivo em `cfg`, mas a fórmula do compasso é a da virada).
        let bar = EngineConfig {
            meter: self.bar_meter,
            ..old
        };
        // Desestruturação exaustiva: um campo novo no `EngineConfig` obriga a decidir a classe.
        let EngineConfig {
            mode: _,          // Stop + Start (nunca por Update)
            count_in_bars: _, // só vale no Start
            bpm: _,           // classe BPM (abaixo)
            trainer: _,       // por compasso (pendência) ou ação final (abaixo)
            gap: _,           // por compasso
            random_mute: _,   // por compasso
            meter,            // numerador ao vivo; denominador e pulso por compasso (abaixo)
            levels,
            sub_count,
            mask,
            swing,
            sound,
            mix,
            poly_a,
            poly_b,
            poly_reference,
            poly_span,
        } = *new;
        cfg.mix = mix;
        cfg.sound = sound;
        cfg.poly_a = poly_a;
        cfg.poly_b = poly_b;
        cfg.poly_reference = poly_reference;
        cfg.poly_span = poly_span;
        // Outro pulso muda a forma do tempo inteira (tempos, notas por tempo e unidade do
        // BPM): tudo espera o próximo compasso, para o corrente terminar como começou.
        let same_pulse = old.same_pulse(new);
        if same_pulse {
            // Só o numerador vale já; o denominador espera a virada. Com o mesmo pulso a
            // fórmula ao vivo continua válida (o pontuado só existe em composto dos dois
            // lados).
            let live = old.meter.signature().with_num(meter.signature().num());
            cfg.meter = Meter::new(live, old.meter.pulse());
            cfg.sub_count = sub_count;
            cfg.mask = mask;
            cfg.swing = swing;
        }
        // Os níveis vão com o próximo segmento só se a fórmula do compasso é a mesma: com
        // outro numerador, denominador ou pulso, o agrupamento novo (e seus acentos) espera
        // o próximo compasso, e os tempos acrescentados continuam o padrão atual.
        if bar.same_signature(new) {
            cfg.levels = levels;
        }
        let mut effects = UpdateEffects::default();
        if let (Some(current), Some(next)) = (old.trainer, new.trainer)
            && current.same_program(&next)
            && current.finish_action() != next.finish_action()
        {
            cfg.trainer = Some(current.with_finish_action(next.finish_action()));
            effects.trainer_replaced = true;
        }
        // Outro pulso que o compasso em vigor (`cfg`, que na contagem já pode ter a forma
        // de um pulso trocado antes) sempre fica pendente: voltar ao pulso da fórmula da
        // virada no meio de um compasso de contagem ainda precisa desfazer a forma aplicada.
        self.pending_bar = (!same_pulse || !bar.same_bar_fields(new)).then_some(*new);
        if same_pulse
            && old.trainer.is_none()
            && new.trainer.is_none()
            && (new.bpm - old.bpm).abs() > 1e-9
        {
            cfg.bpm = new.bpm;
            effects.retime_bpm = Some(new.bpm);
        }
        effects
    }

    /// Início de um compasso de contagem: um pulso trocado na contagem passa a valer já
    /// aqui, com a forma que traz (fórmula com o numerador ao vivo, subdivisão, máscara,
    /// swing e BPM convertido), e a fórmula do compasso passa a ser essa (as pendências
    /// seguintes se comparam com ela); o resto da pendência (treinador, gap, acentos)
    /// continua para o 1º compasso real. Devolve se a forma mudou.
    pub fn apply_at_count_in_bar(&mut self, cfg: &mut EngineConfig) -> bool {
        match self.pending_bar {
            Some(pending) if !cfg.same_pulse(&pending) => {
                Self::apply_pulse_shape(cfg, &pending);
                self.bar_meter = cfg.meter;
                true
            }
            _ => false,
        }
    }

    /// Início de um compasso real: aplica as pendências (`None` = nada pendente) e fixa a
    /// fórmula do compasso.
    ///
    /// O BPM vem sempre da configuração recebida: a aplicação é a dona do preset e já
    /// grava nele o BPM corrente ao desligar o treinador (§4.5).
    pub fn apply_at_bar(&mut self, cfg: &mut EngineConfig) -> Option<BarEffects> {
        let effects = self
            .pending_bar
            .take()
            .map(|pending| Self::apply_pending(cfg, &pending));
        self.bar_meter = cfg.meter;
        effects
    }

    /// A forma do tempo que um pulso novo traz, junta (nada dela vale sem o pulso).
    fn apply_pulse_shape(cfg: &mut EngineConfig, p: &EngineConfig) {
        cfg.meter = p.meter;
        cfg.sub_count = p.sub_count;
        cfg.mask = p.mask;
        cfg.swing = p.swing;
        cfg.bpm = p.bpm;
    }

    fn apply_pending(cfg: &mut EngineConfig, p: &EngineConfig) -> BarEffects {
        if !cfg.same_pulse(p) {
            Self::apply_pulse_shape(cfg, p);
        }
        cfg.meter = p.meter;
        cfg.levels = p.levels;
        cfg.gap = p.gap;
        cfg.random_mute = p.random_mute;
        // Recomeça ao ligar ou ao trocar de programa; desligar não recomeça.
        let restart_trainer =
            p.trainer.is_some() && !same_trainer_program(cfg.trainer.as_ref(), p.trainer.as_ref());
        let switched = cfg.trainer.is_some() != p.trainer.is_some();
        if restart_trainer || switched {
            cfg.bpm = p.bpm;
        }
        cfg.trainer = p.trainer;
        BarEffects { restart_trainer }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::{AccentLevel, Preset, Subdivision, TimeSignature};

    fn config(trainer: bool, bpm: f64) -> EngineConfig {
        let mut p = Preset::default();
        p.trainer.enabled = trainer;
        let mut cfg = EngineConfig::from_preset(&p, 0);
        cfg.bpm = bpm;
        cfg
    }

    /// Compasso com o pulso na figura (`Preset::named`).
    fn meter(num: u8, den: u8) -> EngineConfig {
        let p = Preset::named("", 120.0, num, den, Subdivision::Eighth);
        EngineConfig::from_preset(&p, 0)
    }

    #[test]
    fn manual_bpm_retimes_now() {
        let mut cfg = config(false, 100.0);
        let mut policy = ParameterPolicy::new(&cfg);
        let fx = policy.update(&mut cfg, &config(false, 110.0));
        assert_eq!(fx.retime_bpm, Some(110.0));
        assert!(policy.apply_at_bar(&mut cfg).is_none());
    }

    #[test]
    fn switching_trainer_off_uses_latest_preset_bpm() {
        let mut cfg = config(true, 100.0);
        let mut policy = ParameterPolicy::new(&cfg);
        policy.update(&mut cfg, &config(false, 117.0));
        // ↑ no mesmo compasso: o preset vai a 118 antes da virada.
        let fx = policy.update(&mut cfg, &config(false, 118.0));
        assert_eq!(fx.retime_bpm, None, "ainda com treinador até a virada");
        let bar = policy.apply_at_bar(&mut cfg).unwrap();
        assert!(!bar.restart_trainer);
        assert!(cfg.trainer.is_none());
        assert!((cfg.bpm - 118.0).abs() < 1e-9);
    }

    #[test]
    fn switching_trainer_on_restarts_from_preset_bpm() {
        let mut cfg = config(false, 90.0);
        let mut policy = ParameterPolicy::new(&cfg);
        policy.update(&mut cfg, &config(true, 95.0));
        assert!((cfg.bpm - 90.0).abs() < 1e-9, "liga só na virada");
        assert!(policy.apply_at_bar(&mut cfg).unwrap().restart_trainer);
        assert!(cfg.trainer.is_some());
        assert!((cfg.bpm - 95.0).abs() < 1e-9);
    }

    #[test]
    fn denominator_and_its_accents_wait_for_the_bar() {
        let mut cfg = config(false, 100.0);
        let mut policy = ParameterPolicy::new(&cfg);
        let mut next = cfg;
        next.meter = domain::Meter::new(TimeSignature::new(4, 8), domain::Pulse::Figure);
        next.levels[1] = AccentLevel::Soft;
        let old_levels = cfg.levels;
        policy.update(&mut cfg, &next);
        assert_eq!(
            (cfg.meter.signature().den(), cfg.levels),
            (4, old_levels),
            "compasso corrente intacto"
        );
        policy.apply_at_bar(&mut cfg).unwrap();
        assert_eq!(
            (cfg.meter.signature().den(), cfg.levels[1]),
            (8, AccentLevel::Soft)
        );
    }

    /// 6/8 → 7/8: o numerador vale já, os acentos do 2 + 2 + 3 só no compasso seguinte,
    /// mesmo que outro `Update` (ex.: BPM) chegue antes da virada.
    #[test]
    fn numerator_change_keeps_the_bar_accents_until_the_next_bar() {
        let mut cfg = meter(6, 8);
        let mut policy = ParameterPolicy::new(&cfg);
        let six_levels = cfg.levels;
        let seven = meter(7, 8);
        policy.update(&mut cfg, &seven);
        assert_eq!((cfg.beats(), cfg.levels), (7, six_levels));
        let mut faster = seven;
        faster.bpm += 10.0;
        policy.update(&mut cfg, &faster);
        assert_eq!(cfg.levels, six_levels, "a pendência da fórmula continua");
        assert_eq!(policy.bar_beats(), 6);
        policy.apply_at_bar(&mut cfg).unwrap();
        assert_eq!((cfg.levels, policy.bar_beats()), (seven.levels, 7));
        // Depois da virada, um nível editado volta a valer no próximo segmento.
        let mut edited = faster;
        edited.levels[3] = AccentLevel::Mute;
        policy.update(&mut cfg, &edited);
        assert_eq!(cfg.levels[3], AccentLevel::Mute);
        assert!(policy.apply_at_bar(&mut cfg).is_none());
    }

    #[test]
    fn numerator_reverted_within_the_bar_leaves_nothing_pending() {
        let mut cfg = meter(6, 8);
        let mut policy = ParameterPolicy::new(&cfg);
        policy.update(&mut cfg, &meter(7, 8));
        policy.update(&mut cfg, &meter(6, 8));
        assert_eq!(cfg.beats(), 6);
        assert!(policy.apply_at_bar(&mut cfg).is_none());
    }

    fn six_eight(pulse: domain::Pulse, bpm: f64) -> EngineConfig {
        let mut p = Preset::named("", bpm, 6, 8, Subdivision::Eighth);
        p.set_pulse(pulse);
        EngineConfig::from_preset(&p, 0)
    }

    /// O config do pontuado sai do domain: 2 tempos, 3 notas por tempo, BPM do ♩. (R1-4).
    #[test]
    fn dotted_config_uses_the_effective_beats() {
        let dotted = six_eight(domain::Pulse::Dotted, 180.0);
        assert_eq!((dotted.beats(), dotted.sub_count, dotted.bpm), (2, 3, 60.0));
        assert_eq!(
            &dotted.levels[..2],
            &[AccentLevel::Accent, AccentLevel::Normal]
        );
        let figure = six_eight(domain::Pulse::Figure, 180.0);
        assert_eq!((figure.beats(), figure.bpm), (6, 180.0));
        assert!(!figure.same_signature(&dotted));
        // 2/8 e 6/8 pontuado têm 2 tempos de /8, mas não são a mesma fórmula.
        let two = meter(2, 8);
        let den = |c: &EngineConfig| c.meter.signature().den();
        assert_eq!((two.beats(), den(&two)), (dotted.beats(), den(&dotted)));
        assert!(!two.same_signature(&dotted));
    }

    /// Trocar o pulso tocando: tempos, subdivisão e BPM ficam como estavam até a virada
    /// (sem reajuste de fase) e valem juntos no compasso seguinte.
    #[test]
    fn pulse_change_waits_for_the_next_bar() {
        let mut cfg = six_eight(domain::Pulse::Figure, 180.0);
        let mut policy = ParameterPolicy::new(&cfg);
        let before = cfg;
        let dotted = six_eight(domain::Pulse::Dotted, 180.0);
        let fx = policy.update(&mut cfg, &dotted);
        assert_eq!(
            fx.retime_bpm, None,
            "o BPM convertido não reajusta o compasso"
        );
        assert_eq!(cfg, before, "o compasso corrente termina como começou");
        policy.apply_at_bar(&mut cfg).unwrap();
        assert_eq!(cfg, dotted);
        assert_eq!(policy.bar_beats(), 2);
        // Ida e volta no mesmo compasso: nada pendente.
        let mut cfg = before;
        let mut policy = ParameterPolicy::new(&cfg);
        policy.update(&mut cfg, &dotted);
        policy.update(&mut cfg, &before);
        assert_eq!(cfg, before);
        assert!(policy.apply_at_bar(&mut cfg).is_none());
    }

    /// Pulso trocado na contagem: a forma vale no compasso de contagem seguinte; o resto
    /// da pendência (acentos, treinador) espera o 1º compasso real (E5-3).
    #[test]
    fn pulse_change_in_the_count_in_applies_at_the_next_count_in_bar() {
        let mut cfg = six_eight(domain::Pulse::Figure, 180.0);
        let mut policy = ParameterPolicy::new(&cfg);
        let mut dotted = six_eight(domain::Pulse::Dotted, 180.0);
        dotted.levels[1] = AccentLevel::Soft;
        policy.update(&mut cfg, &dotted);
        assert_eq!(
            cfg.beats(),
            6,
            "o compasso de contagem corrente termina igual"
        );
        assert!(policy.apply_at_count_in_bar(&mut cfg));
        assert_eq!(
            (cfg.meter, cfg.beats(), cfg.sub_count, cfg.bpm),
            (dotted.meter, 2, 3, 60.0)
        );
        assert_ne!(cfg.levels, dotted.levels, "acentos no 1º compasso real");
        assert!(!policy.apply_at_count_in_bar(&mut cfg), "aplicada uma vez");
        policy.apply_at_bar(&mut cfg).unwrap();
        assert_eq!(cfg, dotted);
        // Sem troca de pulso, a contagem não aplica nada.
        let mut cfg = meter(4, 4);
        let mut policy = ParameterPolicy::new(&cfg);
        policy.update(&mut cfg, &meter(4, 8));
        assert!(!policy.apply_at_count_in_bar(&mut cfg));
        assert_eq!(cfg.meter.signature().den(), 4);
    }

    /// Pulso trocado num compasso de contagem e desfeito no seguinte: a volta fica pendente
    /// e o 1º compasso real toca o pulso de agora, não a forma aplicada na contagem (E6-1).
    #[test]
    fn pulse_reverted_during_the_count_in_is_still_applied_at_the_bar() {
        let figure = six_eight(domain::Pulse::Figure, 180.0);
        let dotted = six_eight(domain::Pulse::Dotted, 180.0);
        let mut cfg = figure;
        let mut policy = ParameterPolicy::new(&cfg);
        policy.update(&mut cfg, &dotted);
        assert!(policy.apply_at_count_in_bar(&mut cfg));
        assert_eq!((cfg.meter, policy.bar_beats()), (dotted.meter, 2));
        // No 2º compasso de contagem, de volta à figura.
        policy.update(&mut cfg, &figure);
        assert_eq!(
            cfg.meter, dotted.meter,
            "o compasso de contagem termina igual"
        );
        policy
            .apply_at_bar(&mut cfg)
            .expect("a volta ficou pendente");
        assert_eq!(cfg, figure);
        assert_eq!(policy.bar_beats(), 6);
    }

    #[test]
    fn finish_action_is_immediate_without_restart() {
        let mut cfg = config(true, 100.0);
        let mut policy = ParameterPolicy::new(&cfg);
        let mut next = config(true, 100.0);
        let plan = next
            .trainer
            .unwrap()
            .with_finish_action(domain::FinishAction::Restart);
        next.trainer = Some(plan);
        let fx = policy.update(&mut cfg, &next);
        assert!(fx.trainer_replaced);
        assert_eq!(cfg.trainer, Some(plan));
        assert!(policy.apply_at_bar(&mut cfg).is_none());
    }
}
