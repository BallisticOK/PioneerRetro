use crate::library::Track;
use rusqlite::{params, Connection};
use serde::{de::DeserializeOwned, Serialize};
use std::path::Path;
pub struct Database(Connection);
impl Database {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let conn = Connection::open(path)?;
        conn.execute_batch("CREATE TABLE IF NOT EXISTS tracks(path TEXT PRIMARY KEY, metadata TEXT NOT NULL, artwork BLOB NOT NULL); CREATE TABLE IF NOT EXISTS preferences(key TEXT PRIMARY KEY, value TEXT NOT NULL);")?;
        Ok(Self(conn))
    }
    pub fn tracks(&self) -> rusqlite::Result<Vec<Track>> {
        let mut s = self.0.prepare("SELECT metadata,artwork FROM tracks")?;
        let rows = s.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
        })?;
        let mut result = Vec::new();
        for r in rows {
            let (json, art) = r?;
            if let Ok(mut t) = serde_json::from_str::<Track>(&json) {
                t.art = art;
                result.push(t)
            }
        }
        Ok(result)
    }
    pub fn upsert(&self, t: &Track) -> rusqlite::Result<()> {
        let mut m = t.clone();
        m.art.clear();
        let json = serde_json::to_string(&m)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        self.0.execute("INSERT INTO tracks VALUES (?1,?2,?3) ON CONFLICT(path) DO UPDATE SET metadata=excluded.metadata,artwork=excluded.artwork",params![t.path,json,t.art])?;
        Ok(())
    }
    pub fn save<T: Serialize>(&self, key: &str, value: &T) -> rusqlite::Result<()> {
        let json = serde_json::to_string(value)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        self.0.execute("INSERT INTO preferences VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",params![key,json])?;
        Ok(())
    }
    pub fn load<T: DeserializeOwned + Default>(&self, key: &str) -> T {
        self.0
            .query_row("SELECT value FROM preferences WHERE key=?1", [key], |r| {
                r.get::<_, String>(0)
            })
            .ok()
            .and_then(|j| serde_json::from_str(&j).ok())
            .unwrap_or_default()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn persistent_data() {
        let path =
            std::env::temp_dir().join(format!("pioneer-retro-test-{}.sqlite", std::process::id()));
        let db = Database::open(&path).unwrap();
        let t = Track {
            path: "test.wav".into(),
            title: "Test".into(),
            ..Default::default()
        };
        db.upsert(&t).unwrap();
        db.upsert(&t).unwrap();
        assert_eq!(db.tracks().unwrap().len(), 1);
        db.save("queue", &vec!["test.wav"]).unwrap();
        let playlists = vec![crate::library::Playlist {
            name: "QA Mix".into(),
            tracks: vec!["test.wav".into()],
            folder: None,
        }];
        db.save("playlists", &playlists).unwrap();
        drop(db);
        let db = Database::open(&path).unwrap();
        assert_eq!(db.load::<Vec<String>>("queue"), vec!["test.wav"]);
        let restored: Vec<crate::library::Playlist> = db.load("playlists");
        assert_eq!(restored[0].name, "QA Mix");
        assert_eq!(restored[0].tracks, vec!["test.wav"]);
        assert_eq!(db.tracks().unwrap().len(), 1);
        drop(db);
        std::fs::remove_file(path).unwrap();
    }
}
