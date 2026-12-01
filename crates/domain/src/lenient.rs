//! Desserialização tolerante: um campo inválido volta ao padrão e um item ruim de lista é
//! descartado, em vez de derrubar o arquivo inteiro. Cada problema é contado para que o
//! repositório possa avisar o usuário.

use std::cell::Cell;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

thread_local! {
    static ISSUES: Cell<usize> = const { Cell::new(0) };
}

/// Registra um problema de leitura (campo corrigido ou item descartado).
pub(crate) fn note_issue() {
    ISSUES.with(|c| c.set(c.get() + 1));
}

/// Executa `f` (uma desserialização) e devolve quantos problemas ele registrou.
///
/// O contador fica escondido aqui: quem lê arquivos só vê esta função, que zera antes e
/// restaura depois (chamadas aninhadas somam no escopo de fora).
pub fn count_issues<R>(f: impl FnOnce() -> R) -> (R, usize) {
    let outer = ISSUES.with(|c| c.replace(0));
    let result = f();
    let inner = ISSUES.with(|c| c.replace(outer));
    ISSUES.with(|c| c.set(c.get() + inner));
    (result, inner)
}

/// `deserialize_with` para qualquer campo: valor inválido vira `T::default()`.
pub fn lenient<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    let value = Value::deserialize(deserializer)?;
    Ok(from_value_or_default(value))
}

/// Converte um `Value` no tipo pedido; em caso de erro registra o problema e usa o padrão.
pub fn from_value_or_default<T: DeserializeOwned + Default>(value: Value) -> T {
    match serde_json::from_value(value) {
        Ok(v) => v,
        Err(_) => {
            note_issue();
            T::default()
        }
    }
}

/// `deserialize_with` para listas: cada item é convertido separadamente; itens ruins são
/// descartados (e contados). Um valor que não é lista vira lista vazia.
pub fn lenient_vec<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let value = Value::deserialize(deserializer)?;
    let Value::Array(items) = value else {
        note_issue();
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        match serde_json::from_value(item) {
            Ok(v) => out.push(v),
            Err(_) => note_issue(),
        }
    }
    Ok(out)
}

/// `deserialize_with` para `Option<T>`: valor inválido vira `None`.
pub fn lenient_option<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let value = Value::deserialize(deserializer)?;
    if value.is_null() {
        return Ok(None);
    }
    match serde_json::from_value(value) {
        Ok(v) => Ok(Some(v)),
        Err(_) => {
            note_issue();
            Ok(None)
        }
    }
}

/// Lê um número de qualquer forma (inteiro, fracionário ou texto numérico).
pub fn number_of(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().replace(',', ".").parse().ok(),
        _ => None,
    }
    .filter(|v: &f64| v.is_finite())
}

/// Inteiro com faixa fixa e valor padrão: objeto de valor para quantidades limitadas
/// (minutos, compassos, porcentagens...). Aceita qualquer número na leitura e o limita.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Ranged<const MIN: i32, const MAX: i32, const DEF: i32>(i32);

impl<const MIN: i32, const MAX: i32, const DEF: i32> Ranged<MIN, MAX, DEF> {
    pub const MIN: i32 = MIN;
    pub const MAX: i32 = MAX;

    pub fn new(value: i32) -> Self {
        Self(value.clamp(MIN, MAX))
    }

    pub fn get(self) -> i32 {
        self.0
    }

    /// Soma `delta` respeitando a faixa.
    pub fn stepped(self, delta: i32) -> Self {
        Self::new(self.0.saturating_add(delta))
    }

    pub fn as_u8(self) -> u8 {
        u8::try_from(self.0.clamp(0, 255)).unwrap_or(0)
    }

    pub fn as_u16(self) -> u16 {
        u16::try_from(self.0.clamp(0, i32::from(u16::MAX))).unwrap_or(0)
    }

    pub fn as_u32(self) -> u32 {
        u32::try_from(self.0.max(0)).unwrap_or(0)
    }
}

impl<const MIN: i32, const MAX: i32, const DEF: i32> Default for Ranged<MIN, MAX, DEF> {
    fn default() -> Self {
        Self::new(DEF)
    }
}

impl<const MIN: i32, const MAX: i32, const DEF: i32> Serialize for Ranged<MIN, MAX, DEF> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i32(self.0)
    }
}

impl<'de, const MIN: i32, const MAX: i32, const DEF: i32> Deserialize<'de>
    for Ranged<MIN, MAX, DEF>
{
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        match number_of(&value) {
            Some(v) => {
                let rounded = v.round().clamp(f64::from(i32::MIN), f64::from(i32::MAX));
                // Conversão segura: o valor já foi limitado à faixa de i32.
                #[allow(clippy::cast_possible_truncation)]
                let int = rounded as i32;
                if !(MIN..=MAX).contains(&int) || (rounded - v).abs() > f64::EPSILON {
                    note_issue();
                }
                Ok(Self::new(int))
            }
            None => {
                note_issue();
                Ok(Self::default())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    type Pct = Ranged<0, 100, 80>;

    #[derive(Debug, Deserialize, Default, PartialEq)]
    #[serde(default)]
    struct Sample {
        #[serde(deserialize_with = "lenient")]
        volume: Pct,
        #[serde(deserialize_with = "lenient")]
        flag: bool,
        #[serde(deserialize_with = "lenient_vec")]
        items: Vec<u8>,
    }

    fn read(json: &str) -> (Sample, usize) {
        let (s, n) = count_issues(|| serde_json::from_str::<Sample>(json));
        (s.unwrap(), n)
    }

    #[test]
    fn ranged_clamps_and_rounds() {
        let (s, n) = read(r#"{"volume": 120.4}"#);
        assert_eq!((s.volume.get(), n), (100, 1));
        let (s, n) = read(r#"{"volume": "55"}"#);
        assert_eq!((s.volume.get(), n), (55, 0));
    }

    #[test]
    fn wrong_types_fall_back_to_default() {
        let (s, n) = read(r#"{"volume": [1], "flag": "sim"}"#);
        assert_eq!(s.volume.get(), 80);
        assert!(!s.flag);
        assert_eq!(n, 2);
    }

    #[test]
    fn bad_list_items_are_dropped() {
        let (s, n) = read(r#"{"items": [1, "x", 300, 2]}"#);
        assert_eq!((s.items, n), (vec![1, 2], 2));
    }

    #[test]
    fn nested_counts_add_to_the_outer_scope() {
        let ((_, inner), outer) = count_issues(|| {
            note_issue();
            count_issues(note_issue)
        });
        assert_eq!((inner, outer), (1, 2));
    }

    #[test]
    fn missing_fields_use_struct_default() {
        let s: Sample = serde_json::from_str("{}").unwrap();
        assert_eq!(s, Sample::default());
    }
}
