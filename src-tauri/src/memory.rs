//! Encrypted vector memory: OCR text, category, timestamp, and a text
//! embedding, persisted in SQLite with AES-256-GCM ciphertext for the fields
//! that carry user content.
//!
//! The key comes from the OS credential store via [`crate::crypto`]; only the
//! ciphertext, a random nonce, and a non-reversible similarity vector are
//! written to the database.

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::classify::Category;
use crate::crypto::{self, KEY_LEN};

/// Dimensionality of the local text embedding.
pub const EMBEDDING_DIM: usize = 128;

/// Local, dependency-free bag-of-words embedding: each token is hashed into one
/// of `EMBEDDING_DIM` buckets and the vector is L2-normalized. Deterministic and
/// works offline; good enough for similarity grouping of screen text.
pub fn embed(text: &str) -> Vec<f32> {
    let mut vector = vec![0f32; EMBEDDING_DIM];
    for token in tokenize(text) {
        let bucket = (fnv1a(&token) as usize) % EMBEDDING_DIM;
        vector[bucket] += 1.0;
    }
    let norm = vector.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm > 0.0 {
        for value in &mut vector {
            *value /= norm;
        }
    }
    vector
}

fn tokenize(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|token| token.len() > 2)
        .map(|token| token.to_lowercase())
}

fn fnv1a(value: &str) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in value.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// Cosine similarity of two embeddings in `[-1, 1]`.
pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn vector_to_bytes(vector: &[f32]) -> Vec<u8> {
    vector.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn bytes_to_vector(bytes: &[u8]) -> Vec<f32> {
    bytes
        .chunks_exact(4)
        .map(|chunk| f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
        .collect()
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryRecord {
    pub id: i64,
    pub text: String,
    pub category: String,
    pub captured_at: String,
    pub similarity: f32,
}

pub struct VectorMemory {
    conn: std::sync::Mutex<Connection>,
    key: [u8; KEY_LEN],
}

impl VectorMemory {
    /// Opens (or creates) the encrypted memory database at `path`.
    pub fn open(path: &std::path::Path, key: [u8; KEY_LEN]) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("create db dir: {e}"))?;
        }
        let conn = Connection::open(path).map_err(|e| format!("open db: {e}"))?;
        Self::init(conn, key)
    }

    /// In-memory store, used by tests and for ephemeral sessions.
    #[cfg(test)]
    pub fn open_in_memory(key: [u8; KEY_LEN]) -> Result<Self, String> {
        let conn = Connection::open_in_memory().map_err(|e| format!("open memory db: {e}"))?;
        Self::init(conn, key)
    }

    fn init(conn: Connection, key: [u8; KEY_LEN]) -> Result<Self, String> {
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS memories (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 ciphertext BLOB NOT NULL,
                 nonce_included INTEGER NOT NULL DEFAULT 1,
                 category TEXT NOT NULL,
                 captured_at TEXT NOT NULL,
                 embedding BLOB NOT NULL
             );",
        )
        .map_err(|e| format!("schema: {e}"))?;
        Ok(Self {
            conn: std::sync::Mutex::new(conn),
            key,
        })
    }

    /// Encrypts the OCR text and stores it with its category, timestamp, and
    /// embedding. Returns the new row id.
    pub fn store(
        &self,
        text: &str,
        category: Category,
        captured_at: &str,
    ) -> Result<i64, String> {
        let ciphertext = crypto::encrypt(&self.key, text.as_bytes())?;
        let embedding = vector_to_bytes(&embed(&format!("{} {}", text, category.as_str())));
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.execute(
            "INSERT INTO memories (ciphertext, category, captured_at, embedding)
                 VALUES (?1, ?2, ?3, ?4)",
            params![ciphertext, category.as_str(), captured_at, embedding],
        )
        .map_err(|e| format!("insert: {e}"))?;
        Ok(conn.last_insert_rowid())
    }

    /// Decrypts a single record's text by id.
    pub fn text_of(&self, id: i64) -> Result<Option<String>, String> {
        let blob: Option<Vec<u8>> = {
            let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
            conn.query_row(
                "SELECT ciphertext FROM memories WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("query: {e}"))?
        };

        match blob {
            Some(ciphertext) => {
                let plain = crypto::decrypt(&self.key, &ciphertext)?;
                String::from_utf8(plain)
                    .map(Some)
                    .map_err(|e| format!("decode text: {e}"))
            }
            None => Ok(None),
        }
    }

    /// Returns the stored ciphertext bytes for a record, for tests that assert
    /// the database never holds plaintext.
    #[cfg(test)]
    pub fn ciphertext_of(&self, id: i64) -> Result<Vec<u8>, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.query_row(
            "SELECT ciphertext FROM memories WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .map_err(|e| format!("query: {e}"))
    }

    pub fn count(&self) -> Result<i64, String> {
        let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
        conn.query_row("SELECT COUNT(*) FROM memories", [], |row| row.get(0))
            .map_err(|e| format!("count: {e}"))
    }

    /// Nearest stored memories to `query_text`, by cosine similarity.
    pub fn similar(&self, query_text: &str, limit: usize) -> Result<Vec<MemoryRecord>, String> {
        let query = embed(query_text);
        let scored: Vec<(f32, i64, Vec<u8>, String, String)> = {
            let conn = self.conn.lock().map_err(|_| "db lock poisoned".to_string())?;
            let mut stmt = conn
                .prepare("SELECT id, ciphertext, category, captured_at, embedding FROM memories")
                .map_err(|e| format!("prepare: {e}"))?;

            let rows = stmt
                .query_map([], |row| {
                    let id: i64 = row.get(0)?;
                    let ciphertext: Vec<u8> = row.get(1)?;
                    let category: String = row.get(2)?;
                    let captured_at: String = row.get(3)?;
                    let embedding: Vec<u8> = row.get(4)?;
                    Ok((id, ciphertext, category, captured_at, embedding))
                })
                .map_err(|e| format!("query: {e}"))?;

            let mut collected = Vec::new();
            for row in rows {
                let (id, ciphertext, category, captured_at, embedding) =
                    row.map_err(|e| format!("row: {e}"))?;
                let similarity = cosine(&query, &bytes_to_vector(&embedding));
                collected.push((similarity, id, ciphertext, category, captured_at));
            }
            collected
        };

        let mut scored = scored;
        scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

        let mut out = Vec::new();
        for (similarity, id, ciphertext, category, captured_at) in scored.into_iter().take(limit) {
            let plain = crypto::decrypt(&self.key, &ciphertext)?;
            if let Ok(text) = String::from_utf8(plain) {
                out.push(MemoryRecord {
                    id,
                    text,
                    category,
                    captured_at,
                    similarity,
                });
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> VectorMemory {
        VectorMemory::open_in_memory(crypto::generate_key()).unwrap()
    }

    #[test]
    fn embedding_is_normalized_and_deterministic() {
        let a = embed("Productivity report 2026");
        let b = embed("Productivity report 2026");
        assert_eq!(a, b);
        assert_eq!(a.len(), EMBEDDING_DIM);
        let norm: f32 = a.iter().map(|v| v * v).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 1e-5);
    }

    #[test]
    fn embedding_empty_text_is_zero_vector() {
        let v = embed("");
        assert!(v.iter().all(|x| *x == 0.0));
    }

    #[test]
    fn stores_and_decrypts_text() {
        let mem = store();
        let id = mem
            .store("Weekly focus summary", Category::Office, "2026-12-06T10:00:00Z")
            .unwrap();
        assert_eq!(mem.text_of(id).unwrap().as_deref(), Some("Weekly focus summary"));
        assert_eq!(mem.count().unwrap(), 1);
    }

    #[test]
    fn database_never_contains_plaintext() {
        let mem = store();
        let text = "highly secret productivity note";
        let id = mem.store(text, Category::Other, "2026-12-06T10:00:00Z").unwrap();
        let ciphertext = mem.ciphertext_of(id).unwrap();
        assert!(!ciphertext
            .windows(text.len())
            .any(|window| window == text.as_bytes()));
        assert_ne!(ciphertext, text.as_bytes());
    }

    #[test]
    fn similar_ranks_relevant_records_first() {
        let mem = store();
        mem.store("Rust compiler error in borrow checker", Category::Ide, "t1").unwrap();
        mem.store("Team standup notes and action items", Category::Chat, "t2").unwrap();
        mem.store("Borrow checker lifetime error rust", Category::Ide, "t3").unwrap();

        let results = mem.similar("borrow checker rust", 2).unwrap();
        assert_eq!(results.len(), 2);
        assert!(results[0].text.contains("borrow checker"));
    }

    #[test]
    fn encrypted_records_survive_reopen_with_same_key() {
        let key = crypto::generate_key();
        let dir = std::env::temp_dir().join(format!("dp-mem-{}", std::process::id()));
        let path = dir.join("memories.sqlite");
        let _ = std::fs::remove_file(&path);

        let id = {
            let mem = VectorMemory::open(&path, key).unwrap();
            mem.store("persisted encrypted text", Category::Other, "t").unwrap()
        };

        let reopened = VectorMemory::open(&path, key).unwrap();
        assert_eq!(reopened.text_of(id).unwrap().as_deref(), Some("persisted encrypted text"));

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn wrong_key_cannot_read_records() {
        let dir = std::env::temp_dir().join(format!("dp-mem-bad-{}", std::process::id()));
        let path = dir.join("memories.sqlite");
        let _ = std::fs::remove_file(&path);

        let id = {
            let mem = VectorMemory::open(&path, crypto::generate_key()).unwrap();
            mem.store("secret", Category::Other, "t").unwrap()
        };
        let other = VectorMemory::open(&path, crypto::generate_key()).unwrap();
        assert!(other.text_of(id).is_err());
        let _ = std::fs::remove_file(&path);
    }
}
