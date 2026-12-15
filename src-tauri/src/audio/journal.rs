//! Registro de volumes alterados pelo JARVIS, para restaurar exatamente depois
//! sem sobrescrever o que o usuário mudou à mão nesse meio-tempo.

use serde::{Deserialize, Serialize};

/// Tolerância de comparação (escala 0..1): o Windows arredonda o volume.
const EPS: f32 = 0.015;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum VolumeTarget {
    Endpoint { id: String },
    App { process: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalEntry {
    pub target: VolumeTarget,
    pub original: f32,
    pub applied: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VolumeJournal {
    pub entries: Vec<JournalEntry>,
}

#[derive(Debug, Default, PartialEq)]
pub struct RestorePlan {
    /// Alvos a devolver ao valor original.
    pub set: Vec<(VolumeTarget, f32)>,
    /// Alvos que o usuário mudou depois: ficam como estão.
    pub manual: Vec<VolumeTarget>,
    /// Alvos que não existem mais (app fechado, dispositivo removido).
    pub gone: Vec<VolumeTarget>,
}

impl VolumeJournal {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Registra uma alteração. Se o alvo já estava registrado, mantém o original mais antigo.
    pub fn record(&mut self, target: VolumeTarget, original: f32, applied: f32) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.target == target) {
            e.applied = applied;
        } else {
            self.entries.push(JournalEntry { target, original, applied });
        }
    }

    /// Esquece um alvo (o usuário ajustou manualmente pelo JARVIS: vale o novo valor).
    pub fn forget(&mut self, target: &VolumeTarget) {
        self.entries.retain(|e| &e.target != target);
    }

    /// Monta o plano de restauração lendo o valor atual de cada alvo, e esvazia o registro.
    pub fn take_restore_plan(&mut self, mut current: impl FnMut(&VolumeTarget) -> Option<f32>) -> RestorePlan {
        let mut plan = RestorePlan::default();
        for e in self.entries.drain(..) {
            match current(&e.target) {
                None => plan.gone.push(e.target),
                Some(v) if (v - e.applied).abs() <= EPS => plan.set.push((e.target, e.original)),
                Some(_) => plan.manual.push(e.target),
            }
        }
        plan
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ep(id: &str) -> VolumeTarget {
        VolumeTarget::Endpoint { id: id.into() }
    }

    #[test]
    fn restaura_so_o_que_nao_mudou() {
        let mut j = VolumeJournal::default();
        j.record(ep("a"), 0.6, 0.3);
        j.record(VolumeTarget::App { process: "spotify".into() }, 0.9, 0.45);
        j.record(ep("sumiu"), 0.5, 0.25);
        let plan = j.take_restore_plan(|t| match t {
            VolumeTarget::Endpoint { id } if id == "a" => Some(0.30001),
            VolumeTarget::App { .. } => Some(0.7), // usuário mexeu
            _ => None,
        });
        assert_eq!(plan.set, vec![(ep("a"), 0.6)]);
        assert_eq!(plan.manual, vec![VolumeTarget::App { process: "spotify".into() }]);
        assert_eq!(plan.gone, vec![ep("sumiu")]);
        assert!(j.is_empty());
    }

    #[test]
    fn segunda_reducao_preserva_o_original() {
        let mut j = VolumeJournal::default();
        j.record(ep("a"), 0.8, 0.4);
        j.record(ep("a"), 0.4, 0.2);
        assert_eq!(j.entries.len(), 1);
        assert_eq!(j.entries[0].original, 0.8);
        assert_eq!(j.entries[0].applied, 0.2);
    }
}
