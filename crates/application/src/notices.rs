//! Avisos para o usuário (flutuantes e fixos).

use std::time::{Duration, Instant};

use crate::persistence::FileKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    Info,
    Warning,
    Error,
}

/// Ação oferecida junto com o aviso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeAction {
    RetryAudio,
}

/// Assunto de avisos que se substituem (só o mais recente fica visível).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NoticeTopic {
    /// Estado da saída de áudio (tentando, falhou, reabrindo, reconectado).
    Audio,
    /// Gravação de um arquivo (a falha some quando ele volta a ser gravado).
    Save(FileKind),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub id: u64,
    pub kind: NoticeKind,
    pub text: String,
    /// `None` = fixo até ser dispensado.
    pub expires: Option<Instant>,
    pub action: Option<NoticeAction>,
    pub(crate) topic: Option<NoticeTopic>,
}

impl Notice {
    /// Aviso avulso (sem assunto), como as telas o recebem.
    #[cfg(any(test, feature = "testing"))]
    pub fn standalone(
        id: u64,
        kind: NoticeKind,
        text: impl Into<String>,
        action: Option<NoticeAction>,
    ) -> Self {
        Self {
            id,
            kind,
            text: text.into(),
            expires: None,
            action,
            topic: None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Notices {
    list: Vec<Notice>,
    next_id: u64,
}

impl Notices {
    const TTL: Duration = Duration::from_secs(5);
    const MAX: usize = 6;

    pub fn push(&mut self, kind: NoticeKind, text: impl Into<String>, now: Instant) -> u64 {
        self.add(kind, text.into(), Some(now + Self::TTL), None, None)
    }

    pub fn push_sticky(&mut self, kind: NoticeKind, text: impl Into<String>) -> u64 {
        self.add(kind, text.into(), None, None, None)
    }

    /// Aviso de um assunto: substitui o anterior do mesmo assunto. `now = None` = fixo.
    pub fn push_topic(
        &mut self,
        topic: NoticeTopic,
        kind: NoticeKind,
        text: impl Into<String>,
        now: Option<Instant>,
        action: Option<NoticeAction>,
    ) -> u64 {
        self.dismiss_topic(topic);
        self.add(
            kind,
            text.into(),
            now.map(|n| n + Self::TTL),
            action,
            Some(topic),
        )
    }

    pub fn dismiss_topic(&mut self, topic: NoticeTopic) {
        self.list.retain(|n| n.topic != Some(topic));
    }

    fn add(
        &mut self,
        kind: NoticeKind,
        text: String,
        expires: Option<Instant>,
        action: Option<NoticeAction>,
        topic: Option<NoticeTopic>,
    ) -> u64 {
        // Não repete o mesmo texto já visível.
        if let Some(existing) = self.list.iter_mut().find(|n| n.text == text) {
            existing.expires = expires;
            return existing.id;
        }
        self.next_id += 1;
        self.list.push(Notice {
            id: self.next_id,
            kind,
            text,
            expires,
            action,
            topic,
        });
        if self.list.len() > Self::MAX {
            // O descarte escolhe entre os anteriores: o recém-criado sempre fica.
            let older = &self.list[..self.list.len() - 1];
            let pos = older.iter().position(|n| n.expires.is_some()).unwrap_or(0);
            self.list.remove(pos);
        }
        self.next_id
    }

    pub fn dismiss(&mut self, id: u64) {
        self.list.retain(|n| n.id != id);
    }

    pub fn expire(&mut self, now: Instant) {
        self.list.retain(|n| n.expires.is_none_or(|e| e > now));
    }

    pub fn next_expiry(&self) -> Option<Instant> {
        self.list.iter().filter_map(|n| n.expires).min()
    }

    pub fn list(&self) -> &[Notice] {
        &self.list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expire_and_dedupe() {
        let now = Instant::now();
        let mut n = Notices::default();
        let a = n.push(NoticeKind::Info, "x", now);
        let b = n.push(NoticeKind::Info, "x", now);
        assert_eq!(a, b);
        n.push_sticky(NoticeKind::Warning, "fixo");
        n.expire(now + Duration::from_secs(10));
        assert_eq!(n.list().len(), 1);
    }

    #[test]
    fn topic_notices_replace_each_other() {
        let now = Instant::now();
        let mut n = Notices::default();
        n.push_topic(
            NoticeTopic::Audio,
            NoticeKind::Warning,
            "tentando",
            Some(now),
            None,
        );
        n.push_topic(
            NoticeTopic::Audio,
            NoticeKind::Info,
            "reconectado",
            Some(now),
            None,
        );
        assert_eq!(n.list().len(), 1);
        assert_eq!(n.list()[0].text, "reconectado");
        n.dismiss_topic(NoticeTopic::Audio);
        assert!(n.list().is_empty());
    }

    #[test]
    fn overflow_never_drops_the_new_notice() {
        let now = Instant::now();
        let mut n = Notices::default();
        for i in 0..Notices::MAX {
            n.push_sticky(NoticeKind::Warning, format!("fixo {i}"));
        }
        // O único com prazo é o novo: ainda assim ele fica, e sai o fixo mais antigo.
        let id = n.push(NoticeKind::Info, "novo", now);
        assert_eq!(n.list().len(), Notices::MAX);
        assert_eq!(n.list().last().map(|x| x.id), Some(id));
        assert_eq!(n.list()[0].text, "fixo 1");
        // Com um flutuante entre os anteriores, ele é o descartado.
        let floating = n.list()[Notices::MAX - 1].id;
        n.push_sticky(NoticeKind::Error, "outro fixo");
        assert!(n.list().iter().all(|x| x.id != floating));
        assert_eq!(n.list().last().map(|x| x.text.as_str()), Some("outro fixo"));
    }

    #[test]
    fn save_topics_are_per_file() {
        let mut n = Notices::default();
        let history = NoticeTopic::Save(FileKind::History);
        n.push_topic(history, NoticeKind::Error, "falhou 1", None, None);
        n.push_topic(history, NoticeKind::Error, "falhou 2", None, None);
        n.push_topic(
            NoticeTopic::Save(FileKind::State),
            NoticeKind::Error,
            "estado",
            None,
            None,
        );
        assert_eq!(n.list().len(), 2, "um aviso por arquivo");
        n.dismiss_topic(history);
        assert_eq!(n.list()[0].text, "estado");
    }
}
