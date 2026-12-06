//! Ion conversation storage (docs/API.md "Secrets & encryption").
//!
//! With a master key, conversations live in the DB with the title and every message's
//! `content` / `display` encrypted ([`crate::encrypted_fields`]). Without one, nothing is
//! persisted: conversations are kept in memory (the last [`MEM_MAX_CONVERSATIONS`]) and are
//! gone after a restart.

use std::sync::Mutex;

use chrono::Utc;
use serde_json::Value;


use super::store::{self, Conversation, StoredMessage};
use crate::{
    encrypted_fields::{AI_CONTENT, AI_DISPLAY, AI_TITLE},
    state::AppState,
    time::Ts,
    vault::FieldCipher,
};

/// Conversations kept in memory without a master key.
pub const MEM_MAX_CONVERSATIONS: usize = 20;
/// Shown instead of a value that cannot be decrypted (another master key).
const UNREADABLE: &str = "(encrypted with a different master key)";

#[derive(Default)]
pub struct MemHistory {
    /// Least recently updated first.
    convs: Mutex<Vec<(Conversation, Vec<StoredMessage>)>>,
}

impl std::fmt::Debug for MemHistory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemHistory").field("conversations", &self.convs.lock().map(|c| c.len()).unwrap_or(0)).finish()
    }
}

impl MemHistory {
    fn with<T>(&self, f: impl FnOnce(&mut Vec<(Conversation, Vec<StoredMessage>)>) -> T) -> T {
        let mut g = self.convs.lock().unwrap_or_else(|p| p.into_inner());
        f(&mut g)
    }
}

fn enc_err(e: crate::vault::VaultError) -> sqlx::Error {
    sqlx::Error::Encode(Box::new(e))
}

/// Where conversations go: the DB (encrypted) or memory.
pub enum History<'a> {
    Db(&'a crate::appdb::AppDb, &'a FieldCipher),
    Memory(&'a MemHistory),
}

impl<'a> History<'a> {
    pub fn of(st: &'a AppState, pool: &'a crate::appdb::AppDb) -> Self {
        match &st.cfg.master_key {
            Some(k) => History::Db(pool, k.fields()),
            None => History::Memory(&st.ai.memory),
        }
    }

    /// True when conversations survive a restart.
    pub fn persistent(&self) -> bool {
        matches!(self, History::Db(..))
    }

    fn open_title(f: &FieldCipher, mut c: Conversation) -> Conversation {
        c.title = f.open_str(AI_TITLE.aad, &c.title).unwrap_or_else(|_| UNREADABLE.into());
        c
    }

    pub async fn create(&self, id: &str, title: &str, car_id: Option<i64>, model: &str) -> Result<(), sqlx::Error> {
        match self {
            History::Db(pool, f) => {
                let t = f.seal_str(AI_TITLE.aad, title).map_err(enc_err)?;
                store::create_conversation(pool, id, &t, car_id, model).await
            }
            History::Memory(m) => {
                let now = Ts(Utc::now());
                let c = Conversation { id: id.into(), title: title.into(), car_id, model: model.into(), spent_usd: 0.0, created_at: now, updated_at: now };
                m.with(|v| {
                    v.push((c, Vec::new()));
                    let extra = v.len().saturating_sub(MEM_MAX_CONVERSATIONS);
                    v.drain(..extra);
                });
                Ok(())
            }
        }
    }

    pub async fn get(&self, id: &str) -> Result<Option<Conversation>, sqlx::Error> {
        match self {
            History::Db(pool, f) => Ok(store::get_conversation(pool, id).await?.map(|c| Self::open_title(f, c))),
            History::Memory(m) => Ok(m.with(|v| v.iter().find(|(c, _)| c.id == id).map(|(c, _)| c.clone()))),
        }
    }

    pub async fn list(&self, limit: i64) -> Result<Vec<Conversation>, sqlx::Error> {
        match self {
            History::Db(pool, f) => Ok(store::list_conversations(pool, limit).await?.into_iter().map(|c| Self::open_title(f, c)).collect()),
            History::Memory(m) => Ok(m.with(|v| v.iter().rev().take(limit.max(0) as usize).map(|(c, _)| c.clone()).collect())),
        }
    }

    pub async fn messages(&self, id: &str) -> Result<Vec<StoredMessage>, sqlx::Error> {
        match self {
            History::Db(pool, f) => Ok(store::messages(pool, id)
                .await?
                .into_iter()
                .map(|mut m| {
                    m.content = f.open_json(AI_CONTENT.aad, &m.content).unwrap_or_else(|_| Value::Array(vec![]));
                    m.display = m.display.map(|d| f.open_json(AI_DISPLAY.aad, &d).unwrap_or_else(|_| serde_json::json!({"text": UNREADABLE})));
                    m
                })
                .collect()),
            History::Memory(m) => Ok(m.with(|v| v.iter().find(|(c, _)| c.id == id).map(|(_, ms)| ms.clone()).unwrap_or_default())),
        }
    }

    pub async fn append(&self, conversation_id: &str, turn_id: &str, role: &str, content: &Value, display: Option<&Value>) -> Result<(), sqlx::Error> {
        match self {
            History::Db(pool, f) => {
                let c = f.seal_json(AI_CONTENT.aad, content).map_err(enc_err)?;
                let d = display.map(|d| f.seal_json(AI_DISPLAY.aad, d)).transpose().map_err(enc_err)?;
                store::append_message(pool, conversation_id, turn_id, role, &c, d.as_ref()).await
            }
            History::Memory(m) => {
                let msg = StoredMessage {
                    turn_id: turn_id.into(),
                    role: role.into(),
                    content: content.clone(),
                    display: display.cloned(),
                    created_at: Utc::now(),
                };
                m.with(|v| match v.iter_mut().find(|(c, _)| c.id == conversation_id) {
                    Some((_, ms)) => {
                        ms.push(msg);
                        Ok(())
                    }
                    None => Err(sqlx::Error::RowNotFound),
                })
            }
        }
    }

    pub async fn delete_turn(&self, conversation_id: &str, turn_id: &str) -> Result<(), sqlx::Error> {
        match self {
            History::Db(pool, _) => store::delete_turn(pool, conversation_id, turn_id).await,
            History::Memory(m) => {
                m.with(|v| {
                    if let Some((_, ms)) = v.iter_mut().find(|(c, _)| c.id == conversation_id) {
                        ms.retain(|x| x.turn_id != turn_id);
                    }
                });
                Ok(())
            }
        }
    }

    pub async fn delete(&self, id: &str) -> Result<bool, sqlx::Error> {
        match self {
            History::Db(pool, _) => store::delete_conversation(pool, id).await,
            History::Memory(m) => Ok(m.with(|v| {
                let n = v.len();
                v.retain(|(c, _)| c.id != id);
                v.len() != n
            })),
        }
    }

    pub async fn touch(&self, id: &str, model: &str, add_usd: f64) -> Result<(), sqlx::Error> {
        match self {
            History::Db(pool, _) => store::touch_conversation(pool, id, model, add_usd).await,
            History::Memory(m) => {
                m.with(|v| {
                    if let Some(i) = v.iter().position(|(c, _)| c.id == id) {
                        let mut e = v.remove(i);
                        e.0.updated_at = Ts(Utc::now());
                        e.0.model = model.into();
                        e.0.spent_usd += add_usd;
                        v.push(e);
                    }
                });
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn memory_history_roundtrip_and_cap() {
        let m = MemHistory::default();
        let h = History::Memory(&m);
        assert!(!h.persistent());
        h.create("c1", "hello", None, "m").await.unwrap();
        h.append("c1", "t1", "user", &serde_json::json!([{"type": "text", "text": "hi"}]), Some(&serde_json::json!({"text": "hi"}))).await.unwrap();
        h.append("c1", "t2", "user", &serde_json::json!([]), None).await.unwrap();
        assert_eq!(h.messages("c1").await.unwrap().len(), 2);
        h.delete_turn("c1", "t2").await.unwrap();
        assert_eq!(h.messages("c1").await.unwrap().len(), 1);
        h.touch("c1", "m2", 0.5).await.unwrap();
        assert_eq!(h.get("c1").await.unwrap().unwrap().spent_usd, 0.5);
        assert!(h.append("nope", "t", "user", &Value::Null, None).await.is_err());
        for i in 0..MEM_MAX_CONVERSATIONS + 3 {
            h.create(&format!("x{i}"), "t", None, "m").await.unwrap();
        }
        assert_eq!(h.list(100).await.unwrap().len(), MEM_MAX_CONVERSATIONS);
        assert!(h.get("c1").await.unwrap().is_none(), "oldest dropped");
        assert!(h.delete("x5").await.unwrap());
        assert!(!h.delete("x5").await.unwrap());
    }
}
