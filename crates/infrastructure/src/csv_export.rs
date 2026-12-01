//! Exportação do histórico em CSV para o Excel em pt-BR (`;`, UTF-8 com BOM, RFC 4180).
//!
//! Os BPMs saem como foram tocados, com as 2 casas do histórico (“33,33”), na unidade do
//! pulso da sessão (coluna “Pulso”: “Figura” ou “Pontuado”, em que o BPM conta a figura
//! pontuada; coluna “Unidade”: a figura por extenso, “semínima pontuada”, ou “pulso da
//! referência” na polirritmia). Cada linha é uma sessão como o histórico a guarda: a troca
//! de pulso, de figura ou de modo tocando divide uma execução em pedaços, e a coluna
//! “Sessão” (`PracticeLog::sessions`) dá o mesmo número aos pedaços de uma execução, para a
//! planilha contar as sessões como o app.

use application::ports::HistoryExporter;
use domain::{Bpm, PracticeLog};

pub struct CsvExporter;

/// Campo CSV: neutraliza fórmulas (`= + - @` no início viram texto) e cita quando preciso.
fn field(value: &str) -> String {
    let value = if value.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{value}")
    } else {
        value.to_owned()
    };
    if value.contains([';', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value
    }
}

/// BPM com vírgula decimal e sem zeros à direita: “120”, “33,33”, “60,5”.
fn bpm(value: Bpm) -> String {
    let text = format!("{:.2}", value.value());
    text.trim_end_matches('0')
        .trim_end_matches('.')
        .replace('.', ",")
}

impl HistoryExporter for CsvExporter {
    fn export(&self, log: &PracticeLog) -> Vec<u8> {
        let mut out = String::from(
            "\u{FEFF}Data;Exercício;Duração (min);BPM início;BPM fim;BPM máximo;Pulso;Unidade;Modo;Sessão\r\n",
        );
        for (session, e) in log.sessions() {
            let minutes = format!("{:.1}", f64::from(e.secs) / 60.0).replace('.', ",");
            let row = [
                e.start.format("%d/%m/%Y %H:%M").to_string(),
                e.exercise.clone(),
                minutes,
                bpm(e.bpm_start),
                bpm(e.bpm_end),
                bpm(e.bpm_max),
                e.pulse.label().to_owned(),
                e.unit_label().to_owned(),
                e.mode.label(),
                session.to_string(),
            ];
            out.push_str(&row.iter().map(|v| field(v)).collect::<Vec<_>>().join(";"));
            out.push_str("\r\n");
        }
        out.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{FixedOffset, TimeZone};
    use domain::{HistoryEntry, Pulse, SessionMode};

    #[test]
    fn formulas_are_neutralized_and_line_breaks_quoted() {
        assert_eq!(field("=HYPERLINK(\"x\")"), "\"'=HYPERLINK(\"\"x\"\")\"");
        assert_eq!(field("-5 BPM"), "'-5 BPM");
        assert_eq!(field("@mão"), "'@mão");
        assert_eq!(field("linha 1\nlinha 2"), "\"linha 1\nlinha 2\"");
        assert_eq!(field("a\rb"), "\"a\rb\"");
        assert_eq!(field("Escala"), "Escala");
    }

    #[test]
    fn quotes_and_bom() {
        let mut log = PracticeLog::default();
        log.add(HistoryEntry {
            start: FixedOffset::west_opt(3 * 3600)
                .unwrap()
                .with_ymd_and_hms(2026, 11, 21, 19, 40, 0)
                .single()
                .unwrap(),
            secs: 720,
            item_id: None,
            exercise: "Riff \"pesado\"; 7/8".into(),
            mode: SessionMode::Gap { play: 2, mute: 2 },
            bpm_start: Bpm::new(100.0),
            bpm_end: Bpm::new(124.0),
            bpm_max: Bpm::new(124.0),
            pulse: Pulse::Figure,
            den: 4,
            run: None,
        });
        let text = String::from_utf8(CsvExporter.export(&log)).unwrap();
        assert!(text.starts_with('\u{FEFF}'));
        assert!(text.contains(
            "21/11/2026 19:40;\"Riff \"\"pesado\"\"; 7/8\";12,0;100;124;124;Figura;semínima;Gap click 2/2;1"
        ));
    }

    /// As colunas “Pulso” e “Unidade” dizem a unidade dos BPMs da sessão, que saem com as 2
    /// casas (♩. = 33,33); a neutralização de fórmula continua valendo no exercício (X5-2,
    /// E6-6, A6-3).
    #[test]
    fn pulse_column_names_the_unit_of_the_bpms() {
        let mut log = PracticeLog::default();
        log.add(HistoryEntry {
            start: FixedOffset::west_opt(3 * 3600)
                .unwrap()
                .with_ymd_and_hms(2026, 11, 22, 9, 0, 0)
                .single()
                .unwrap(),
            secs: 600,
            item_id: None,
            exercise: "=6/8".into(),
            mode: SessionMode::Free,
            bpm_start: Bpm::new(33.33),
            bpm_end: Bpm::new(60.5),
            bpm_max: Bpm::new(66.0),
            pulse: Pulse::Dotted,
            den: 8,
            run: None,
        });
        let text = String::from_utf8(CsvExporter.export(&log)).unwrap();
        let mut lines = text.lines();
        assert!(
            lines
                .next()
                .unwrap()
                .ends_with(";BPM máximo;Pulso;Unidade;Modo;Sessão")
        );
        assert_eq!(
            lines.next().unwrap(),
            "22/11/2026 09:00;'=6/8;10,0;33,33;60,5;66;Pontuado;semínima pontuada;Livre;1"
        );
    }

    /// Os pedaços de uma execução dividida levam o mesmo número na coluna “Sessão”; a
    /// sessão seguinte, o próximo (A7-4).
    #[test]
    fn pieces_of_a_split_run_share_the_session_number() {
        let at = |m: u32| {
            FixedOffset::west_opt(3 * 3600)
                .unwrap()
                .with_ymd_and_hms(2026, 11, 22, 9, m, 0)
                .single()
                .unwrap()
        };
        let piece = |m: u32, pulse: Pulse| HistoryEntry {
            start: at(m),
            secs: 60,
            item_id: None,
            exercise: "6/8".into(),
            mode: SessionMode::Free,
            bpm_start: Bpm::new(60.0),
            bpm_end: Bpm::new(60.0),
            bpm_max: Bpm::new(60.0),
            pulse,
            den: 8,
            run: None,
        };
        let mut log = PracticeLog::default();
        log.add_run(vec![piece(0, Pulse::Dotted), piece(1, Pulse::Figure)]);
        log.add(piece(10, Pulse::Dotted));
        let text = String::from_utf8(CsvExporter.export(&log)).unwrap();
        let sessions: Vec<&str> = text
            .lines()
            .skip(1)
            .map(|line| line.rsplit(';').next().unwrap())
            .collect();
        assert_eq!(sessions, vec!["1", "1", "2"]);
    }
}
