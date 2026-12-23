use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DictionaryEntry {
    pub word: String,
    pub part_of_speech: String,
    pub definition: String,
    pub synonyms: Vec<String>,
}

/// Offline SQLite dictionary & thesaurus (Windows replacement for macOS `DictionaryServices`).
/// Pre-seeded with a compact core glossary and expandable via JSON dictionary packs.
pub struct DictionaryStore {
    conn: Connection,
}

impl DictionaryStore {
    pub fn open(db_path: &Path) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(db_path).map_err(|e| e.to_string())?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS dictionary (
               word TEXT NOT NULL,
               pos TEXT NOT NULL,
               definition TEXT NOT NULL,
               synonyms TEXT NOT NULL DEFAULT ''
             );
             CREATE INDEX IF NOT EXISTS idx_dict_word ON dictionary(word COLLATE NOCASE);",
        )
        .map_err(|e| e.to_string())?;

        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM dictionary", [], |r| r.get(0))
            .unwrap_or(0);
        if count == 0 {
            seed_builtin(&conn)?;
        }
        Ok(Self { conn })
    }

    pub fn lookup(&self, term: &str) -> Result<Vec<DictionaryEntry>, String> {
        let q = term.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let mut stmt = self
            .conn
            .prepare(
                "SELECT word, pos, definition, synonyms FROM dictionary
                 WHERE word = ?1 COLLATE NOCASE
                 LIMIT 12",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![q], |row| {
                let syn_raw: String = row.get(3)?;
                Ok(DictionaryEntry {
                    word: row.get(0)?,
                    part_of_speech: row.get(1)?,
                    definition: row.get(2)?,
                    synonyms: syn_raw
                        .split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect(),
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn import_entries(&mut self, entries: &[DictionaryEntry]) -> Result<usize, String> {
        let tx = self.conn.transaction().map_err(|e| e.to_string())?;
        for e in entries {
            tx.execute(
                "INSERT INTO dictionary (word, pos, definition, synonyms) VALUES (?1, ?2, ?3, ?4)",
                params![e.word, e.part_of_speech, e.definition, e.synonyms.join(",")],
            )
            .map_err(|err| err.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(entries.len())
    }
}

fn seed_builtin(conn: &Connection) -> Result<(), String> {
    let seed: &[(&str, &str, &str, &str)] = &[
        ("ephemeral", "adjective", "Lasting for a very short time.", "transient,fleeting,brief,short-lived"),
        ("ubiquitous", "adjective", "Present, appearing, or found everywhere.", "omnipresent,pervasive,universal"),
        ("pragmatic", "adjective", "Dealing with things sensibly and realistically in a way that is based on practical considerations.", "practical,realistic,sensible"),
        ("concise", "adjective", "Giving a lot of information clearly and in a few words.", "succinct,brief,terse,compact"),
        ("resilient", "adjective", "Able to withstand or recover quickly from difficult conditions.", "durable,tough,flexible,robust"),
        ("latency", "noun", "The delay before a transfer of data begins following an instruction.", "delay,lag,wait"),
        ("heuristic", "noun", "A practical approach to problem solving that is not guaranteed to be optimal but is sufficient.", "rule of thumb,shortcut,approximation"),
        ("idempotent", "adjective", "Denoting an operation that produces the same result even if applied multiple times.", "repeatable,invariant"),
        ("serendipity", "noun", "The occurrence of events by chance in a happy or beneficial way.", "luck,fortune,chance"),
        ("eloquent", "adjective", "Fluent or persuasive in speaking or writing.", "articulate,expressive,fluent"),
    ];
    for &(w, pos, def, syn) in seed {
        conn.execute(
            "INSERT INTO dictionary (word, pos, definition, synonyms) VALUES (?1, ?2, ?3, ?4)",
            params![w, pos, def, syn],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_dictionary_looks_up_and_imports_entries() {
        let dir = std::env::temp_dir().join(format!("tinycast_dict_{}", uuid::Uuid::new_v4()));
        let mut store = DictionaryStore::open(&dir.join("dict.sqlite3")).unwrap();
        let hits = store.lookup("ephemeral").unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].synonyms.contains(&"transient".to_string()));
        store
            .import_entries(&[DictionaryEntry {
                word: "tinycast".into(),
                part_of_speech: "noun".into(),
                definition: "Fast native command palette launcher.".into(),
                synonyms: vec!["launcher".into()],
            }])
            .unwrap();
        assert_eq!(store.lookup("tinycast").unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
