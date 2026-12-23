//! `store.sqlite` (survives anything short of a dead disk) and `store.memory` (survives nothing).

use harewire_core::assembly::Given;
use harewire_core::contract::*;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::Value;
use std::{collections::HashMap, path::Path, time::Duration};

pub struct Sqlite(Connection);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    path: String,
}

fn text(e: rusqlite::Error) -> String {
    e.to_string()
}

/// Open a database that has everything on disk when a commit returns, making it first if needed.
/// `patience`: how long to wait while another harewire writes to it.
pub fn connect(path: &Path, version: i64, schema: &str, patience: Duration) -> Result<Connection, String> {
    let open = || {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let mut db = Connection::open(path).map_err(text)?;
        db.busy_timeout(patience).map_err(text)?;
        db.pragma_update(None, "journal_mode", "WAL").map_err(text)?;
        db.pragma_update(None, "synchronous", "FULL").map_err(text)?;
        let sync: i64 = db.pragma_query_value(None, "synchronous", |r| r.get(0)).map_err(text)?;
        if sync != 2 {
            return Err(format!("could not set synchronous=FULL (it is {sync})"));
        }
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(text)?;
        match tx.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0)).map_err(text)? {
            0 => {
                tx.execute_batch(schema).map_err(text)?;
                tx.pragma_update(None, "user_version", version).map_err(text)?;
            }
            v if v == version => {}
            other => return Err(format!("made by another version (schema {other}, this is {version})")),
        }
        tx.commit().map_err(text)?;
        Ok(db)
    };
    open().map_err(|e| format!("{}: {e}", path.display()))
}

impl Sqlite {
    pub fn open(config: &Value, given: &Given) -> Result<Self, String> {
        let path = given.dir.join(super::parse::<Config>(config)?.path);
        let schema = "CREATE TABLE events (run TEXT NOT NULL, seq INTEGER NOT NULL, ts INTEGER NOT NULL,
            kind TEXT NOT NULL, data TEXT NOT NULL, PRIMARY KEY (run, seq)) STRICT, WITHOUT ROWID;";
        connect(&path, 1, schema, Duration::from_secs(10)).map(Sqlite)
    }
}

impl StorePlugin for Sqlite {
    fn append(&mut self, run: &str, ts: u64, kind: &str, data: &Value) -> Result<u64, String> {
        // One statement, one transaction. With synchronous=FULL it is on disk when this returns.
        self.0
            .query_row(
                "INSERT INTO events (run, seq, ts, kind, data)
                 VALUES (?1, (SELECT COALESCE(MAX(seq), 0) + 1 FROM events WHERE run = ?1), ?2, ?3, ?4) RETURNING seq",
                params![run, ts as i64, kind, data.to_string()],
                |r| r.get::<_, i64>(0),
            )
            .map(|seq| seq as u64)
            .map_err(text)
    }

    fn events(&mut self, run: &str) -> Result<Vec<Event>, String> {
        let mut query =
            self.0.prepare("SELECT seq, ts, kind, data FROM events WHERE run = ?1 ORDER BY seq").map_err(text)?;
        let rows = query
            .query_map([run], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?))
            })
            .map_err(text)?;
        rows.map(|row| {
            let (seq, ts, kind, data) = row.map_err(text)?;
            let data = serde_json::from_str(&data).map_err(|e| format!("event {seq} of {run} is damaged: {e}"))?;
            Ok(Event { seq: seq as u64, ts: ts as u64, kind, data })
        })
        .collect()
    }

    fn runs(&mut self) -> Result<Vec<String>, String> {
        // Hops from run to run along the key instead of reading every event.
        let mut query = self
            .0
            .prepare(
                "WITH RECURSIVE r(run) AS (SELECT MIN(run) FROM events
                    UNION ALL SELECT (SELECT MIN(run) FROM events WHERE run > r.run) FROM r WHERE r.run IS NOT NULL)
                 SELECT run FROM r WHERE run IS NOT NULL
                 ORDER BY (SELECT ts FROM events e WHERE e.run = r.run ORDER BY seq DESC LIMIT 1) DESC, run DESC",
            )
            .map_err(text)?;
        let rows = query.query_map([], |r| r.get(0)).map_err(text)?;
        rows.collect::<Result<_, _>>().map_err(text)
    }

    fn heads(&mut self, kinds: &[&str]) -> Result<Vec<Head>, String> {
        let runs = self.runs()?;
        // The kind stands before the data in every row, so passing over an event does not read what is in it.
        let mut newest = self
            .0
            .prepare("SELECT seq, ts, data FROM events WHERE run = ?1 AND kind = ?2 ORDER BY seq DESC LIMIT 1")
            .map_err(text)?;
        let mut last =
            self.0.prepare("SELECT ts FROM events WHERE run = ?1 ORDER BY seq DESC LIMIT 1").map_err(text)?;
        let head = |run: String| {
            let mut events = vec![];
            for kind in kinds {
                let row = newest.query_row([&run, *kind], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?))
                });
                if let Some((seq, ts, data)) = row.optional().map_err(text)? {
                    let data =
                        serde_json::from_str(&data).map_err(|e| format!("event {seq} of {run} is damaged: {e}"))?;
                    events.push(Event { seq: seq as u64, ts: ts as u64, kind: kind.to_string(), data });
                }
            }
            events.sort_by_key(|e| e.seq);
            let ts = last.query_row([&run], |r| r.get::<_, i64>(0)).map_err(text)? as u64;
            Ok(Head { run, ts, events })
        };
        runs.into_iter().map(head).collect()
    }
}

/// Gone when the process ends: no `trace` or `resume` afterwards.
#[derive(Default)]
pub struct Memory(HashMap<String, Vec<Event>>);

impl StorePlugin for Memory {
    fn append(&mut self, run: &str, ts: u64, kind: &str, data: &Value) -> Result<u64, String> {
        let events = self.0.entry(run.into()).or_default();
        let seq = events.len() as u64 + 1;
        events.push(Event { seq, ts, kind: kind.into(), data: data.clone() });
        Ok(seq)
    }
    fn events(&mut self, run: &str) -> Result<Vec<Event>, String> {
        Ok(self.0.get(run).cloned().unwrap_or_default())
    }
    fn runs(&mut self) -> Result<Vec<String>, String> {
        let mut runs: Vec<_> = self.0.iter().map(|(run, e)| (e.last().map_or(0, |e| e.ts), run.clone())).collect();
        runs.sort_by(|a, b| b.cmp(a));
        Ok(runs.into_iter().map(|(_, run)| run).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn empty() -> Sqlite {
        let schema = "CREATE TABLE events (run TEXT NOT NULL, seq INTEGER NOT NULL, ts INTEGER NOT NULL,
            kind TEXT NOT NULL, data TEXT NOT NULL, PRIMARY KEY (run, seq)) STRICT, WITHOUT ROWID;";
        Sqlite(connect(Path::new(":memory:"), 1, schema, Duration::ZERO).unwrap())
    }

    #[test]
    fn runs_are_listed_newest_first() {
        let stores: [Box<dyn StorePlugin>; 2] = [Box::new(empty()), Box::new(Memory::default())];
        for mut s in stores {
            assert_eq!(s.runs().unwrap(), Vec::<String>::new());
            for (run, ts) in [("a", 1), ("b", 2), ("c", 3), ("a", 4)] {
                s.append(run, ts, "x", &json!({})).unwrap();
            }
            assert_eq!(s.runs().unwrap(), ["a", "c", "b"]);
        }
    }

    #[test]
    fn heads_are_the_newest_of_each_kind_whether_read_quickly_or_slowly() {
        let given = |kind: &str| (kind.to_string(), json!({"kind": kind}));
        let mut quick = empty();
        for (i, (run, (kind, data))) in
            [("a", given("x")), ("a", given("y")), ("b", given("y")), ("a", given("x")), ("a", given("z"))]
                .into_iter()
                .enumerate()
        {
            quick.append(run, i as u64, &kind, &data).unwrap();
        }
        let heads = quick.heads(&["x", "y", "never"]).unwrap();
        assert_eq!(heads, read_heads(&mut quick, &["x", "y", "never"]).unwrap());
        let seen: Vec<_> = heads.iter().map(|h| (&*h.run, h.ts, h.events.iter().map(|e| e.seq).collect())).collect();
        assert_eq!(seen, [("a", 4, vec![2, 3]), ("b", 2, vec![1])]);
    }
}
