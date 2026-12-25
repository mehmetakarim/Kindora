//! Bir politika isteğinin değerlendirilmesi.
//!
//! Sıra: tekrar koruması → sürüm karşılaştırması → P1.F doğrulaması → atomik
//! kayıt. Her başarısızlıkta **önceki politika aynen sürer**.

use crate::request::PolicyRequest;
use crate::store::{Managed, PolicyStore, StoreError};
use ipc_protocol::{
    ManagedPolicyMeta, PolicyChange, PolicyChangeOutcome, POLICY_DOCUMENT_SCHEMA_VERSION,
};
use screen_time::policy::{bounds, Policy};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// İstek daha önce işlendi (aynı ya da daha eski `request_id`).
    AlreadyHandled,
    /// Yeni politika kaydedildi; yürürlüğe alınmalı.
    Applied(Box<Managed>, PolicyChange),
    /// İstek reddedildi ya da kaydedilemedi; önceki politika sürer.
    Rejected(PolicyChange),
}

#[derive(Debug)]
pub struct Manager {
    store: PolicyStore,
    authority: &'static str,
}

impl Manager {
    pub fn new(store: PolicyStore, authority: &'static str) -> Self {
        Manager { store, authority }
    }

    pub fn store(&self) -> &PolicyStore {
        &self.store
    }

    pub fn current(&self) -> Result<Option<Managed>, StoreError> {
        self.store.current()
    }

    fn change(
        &self,
        wall_ms: u64,
        request_id: u64,
        outcome: PolicyChangeOutcome,
        code: Option<String>,
        from: u32,
        to: u32,
    ) -> PolicyChange {
        PolicyChange {
            at_ms: wall_ms,
            request_id,
            outcome,
            code,
            from_revision: from,
            to_revision: to,
            authority: self.authority.to_owned(),
        }
    }

    /// Reddi kaydetmeyi dener; kayıt yazılamasa da ret geçerlidir.
    fn reject(&mut self, change: PolicyChange) -> Decision {
        let _ = self.store.record(&change);
        Decision::Rejected(change)
    }

    /// Güven denetiminden geçmeyen ya da ayrıştırılamayan dosyayı kaydeder
    /// (istek kimliği bilinmez: 0). Çağıran aynı hatayı yinelemez.
    pub fn record_unusable(
        &mut self,
        outcome: PolicyChangeOutcome,
        code: &str,
        wall_ms: u64,
    ) -> PolicyChange {
        let rev = self
            .store
            .current()
            .ok()
            .flatten()
            .map_or(0, |m| m.meta.revision);
        let change = self.change(wall_ms, 0, outcome, Some(code.to_owned()), rev, rev);
        let _ = self.store.record(&change);
        change
    }

    /// Güvenilir kaynaktan gelmiş, ayrıştırılmış bir isteği işler.
    /// `new_policy_id`: ilk kayıtta politika kimliği üretir (`None`: üretilemedi).
    pub fn handle(
        &mut self,
        req: &PolicyRequest,
        wall_ms: u64,
        new_policy_id: &mut dyn FnMut() -> Option<String>,
    ) -> Decision {
        if req.request_id <= self.store.last_request_id() {
            return Decision::AlreadyHandled;
        }
        let current = match self.store.current() {
            Ok(c) => c,
            Err(e) => {
                // Kayıt okunamıyorken üstüne yazılmaz: neyin değiştiği bilinemez.
                let change = self.change(
                    wall_ms,
                    req.request_id,
                    PolicyChangeOutcome::FailedStore,
                    Some(e.code().to_owned()),
                    0,
                    0,
                );
                return Decision::Rejected(change);
            }
        };
        let from = current.as_ref().map_or(0, |m| m.meta.revision);
        if req.base_revision != from {
            return self.reject(self.change(
                wall_ms,
                req.request_id,
                PolicyChangeOutcome::RejectedConflict,
                Some("base_revision_mismatch".into()),
                from,
                from,
            ));
        }
        let invalid = |m: &Self, code: String| {
            m.change(
                wall_ms,
                req.request_id,
                PolicyChangeOutcome::RejectedInvalid,
                Some(code),
                from,
                from,
            )
        };
        let to = from + 1;
        if !bounds::VERSION.contains(&to) {
            return self.reject(invalid(self, "revision_exhausted".into()));
        }
        let policy = match Policy::from_rules(to, &req.rules) {
            Ok(p) => p,
            Err(e) => return self.reject(invalid(self, e.code())),
        };
        // Saklanan kurallar normalleştirilmiş biçimdir.
        let rules = policy.to_rules();
        let policy_id = match current.as_ref() {
            Some(m) => Some(m.meta.policy_id.clone()),
            None => new_policy_id(),
        };
        let failed = |m: &Self, code: &str| {
            m.change(
                wall_ms,
                req.request_id,
                PolicyChangeOutcome::FailedStore,
                Some(code.to_owned()),
                from,
                from,
            )
        };
        let Some(policy_id) = policy_id else {
            return Decision::Rejected(failed(self, "policy_id_unavailable"));
        };
        let meta = ManagedPolicyMeta {
            schema_version: POLICY_DOCUMENT_SCHEMA_VERSION,
            policy_id,
            revision: to,
            device_id: current.as_ref().and_then(|m| m.meta.device_id.clone()),
            child_id: current.as_ref().and_then(|m| m.meta.child_id.clone()),
            updated_at_ms: wall_ms,
            updated_by: self.authority.to_owned(),
        };
        let change = self.change(
            wall_ms,
            req.request_id,
            PolicyChangeOutcome::Applied,
            None,
            from,
            to,
        );
        match self.store.apply(&meta, &rules, &change) {
            Ok(()) => Decision::Applied(
                Box::new(Managed {
                    meta,
                    rules,
                    policy,
                }),
                change,
            ),
            // İşlem geri alındı: politika ve son istek kimliği değişmedi;
            // aynı istek sonraki denetimde yeniden denenir.
            Err(e) => Decision::Rejected(failed(self, e.code())),
        }
    }
}
