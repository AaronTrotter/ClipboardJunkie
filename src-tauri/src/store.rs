//! The history on disk: one SQLite file, one row per distinct copy. Copying the same thing again moves it back to the top.

use base64::Engine;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::clip::{self, ClipData};

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn open(path: &std::path::Path) -> rusqlite::Result<Connection> {
    let db = Connection::open(path)?;
    db.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         CREATE TABLE IF NOT EXISTS items (
           id INTEGER PRIMARY KEY,
           hash TEXT NOT NULL UNIQUE,
           kind TEXT NOT NULL,
           text TEXT,
           html BLOB,
           rtf BLOB,
           png BLOB,
           thumb BLOB,
           files TEXT,
           source TEXT,
           created INTEGER NOT NULL,
           used INTEGER NOT NULL,
           uses INTEGER NOT NULL DEFAULT 0,
           pinned INTEGER NOT NULL DEFAULT 0,
           secret TEXT,
           bytes INTEGER NOT NULL DEFAULT 0
         );
         CREATE INDEX IF NOT EXISTS items_used ON items(used DESC);",
    )?;
    Ok(db)
}

pub fn kind_of(d: &ClipData) -> &'static str {
    if d.files.is_some() {
        "files"
    } else if d.png.is_some() && d.text.as_deref().is_none_or(str::is_empty) {
        "image"
    } else {
        "text"
    }
}

/// Same content, same hash: text, files and picture, not the formatting around them.
pub fn hash(d: &ClipData) -> String {
    let mut h = Sha256::new();
    h.update(kind_of(d));
    h.update(d.text.as_deref().unwrap_or(""));
    if let Some(f) = &d.files {
        h.update(f.join("\n"));
    }
    if kind_of(d) == "image" {
        if let Some(p) = &d.png {
            h.update(p);
        }
    }
    format!("{:x}", h.finalize())
}

/// Adds a copy, or moves the same content back to the top. Returns its id.
pub fn insert(
    db: &Connection,
    d: &ClipData,
    source: Option<&str>,
    secret: Option<&str>,
) -> rusqlite::Result<i64> {
    let h = hash(d);
    let t = now();
    if let Some(id) = db
        .query_row("SELECT id FROM items WHERE hash = ?1", [&h], |r| {
            r.get::<_, i64>(0)
        })
        .optional()?
    {
        // same text again: keep the newest formatting, so a copy with links replaces an earlier plain one
        db.execute(
            "UPDATE items SET used = ?2, source = COALESCE(?3, source), html = COALESCE(?4, html), rtf = COALESCE(?5, rtf) WHERE id = ?1",
            params![id, t, source, d.html, d.rtf],
        )?;
        return Ok(id);
    }
    let thumb = d.png.as_deref().and_then(|p| clip::thumbnail(p, 160));
    let files = d
        .files
        .as_ref()
        .map(|f| serde_json::to_string(f).unwrap_or_default());
    db.execute(
        "INSERT INTO items (hash, kind, text, html, rtf, png, thumb, files, source, created, used, secret, bytes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10, ?11, ?12)",
        params![h, kind_of(d), d.text, d.html, d.rtf, d.png, thumb, files, source, t, secret, d.size() as i64],
    )?;
    Ok(db.last_insert_rowid())
}

/// One row as the chooser shows it.
#[derive(Serialize, Clone)]
pub struct ItemView {
    pub id: i64,
    pub kind: String,
    pub preview: String,
    pub chars: usize,
    pub thumb: Option<String>,
    pub files: Vec<String>,
    pub source: Option<String>,
    pub created: i64,
    pub used: i64,
    pub pinned: bool,
    /// why it was treated as sensitive
    pub secret: Option<String>,
    /// for temporary items: when they are forgotten (ms since 1970)
    pub expires: Option<i64>,
}

pub fn data_url(png: &[u8]) -> String {
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    )
}

/// Shows the first and last two characters of a secret and dots between.
pub fn mask(text: &str) -> String {
    let c: Vec<char> = text.trim().chars().collect();
    if c.len() <= 6 {
        return "•".repeat(c.len().max(4));
    }
    format!(
        "{}{}{}",
        c[..2].iter().collect::<String>(),
        "•".repeat((c.len() - 4).min(16)),
        c[c.len() - 2..].iter().collect::<String>()
    )
}

pub fn preview(text: &str, secret: bool) -> String {
    if secret {
        return mask(text);
    }
    let t: String = text.chars().take(400).collect();
    t
}

#[allow(clippy::too_many_arguments)]
pub fn view(
    id: i64,
    d: &ClipData,
    thumb: Option<&[u8]>,
    source: Option<String>,
    created: i64,
    used: i64,
    pinned: bool,
    secret: Option<String>,
    expires: Option<i64>,
) -> ItemView {
    let text = d.text.as_deref().unwrap_or("");
    ItemView {
        id,
        kind: kind_of(d).into(),
        preview: preview(text, secret.is_some()),
        chars: text.chars().count(),
        thumb: thumb.map(data_url),
        files: d.files.clone().unwrap_or_default(),
        source,
        created,
        used,
        pinned,
        secret,
        expires,
    }
}

/// The history, newest use first. `query` matches text, file names and the app it came from
/// (a secret's text is never searched). `kind` is all, text, image, files or pinned.
pub fn list(
    db: &Connection,
    query: &str,
    kind: &str,
    offset: i64,
    limit: i64,
) -> rusqlite::Result<Vec<ItemView>> {
    let like = format!(
        "%{}%",
        query
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    );
    let mut st = db.prepare(
        "SELECT id, kind, substr(text, 1, 2000), thumb, files, source, created, used, pinned, secret FROM items
         WHERE (?1 = '%%' OR (secret IS NULL AND text LIKE ?1 ESCAPE '\\') OR files LIKE ?1 ESCAPE '\\' OR source LIKE ?1 ESCAPE '\\')
           AND (?2 = 'all' OR (?2 = 'pinned' AND pinned = 1) OR kind = ?2)
         ORDER BY used DESC LIMIT ?3 OFFSET ?4",
    )?;
    let rows = st.query_map(params![like, kind, limit, offset], |r| {
        let files: Option<String> = r.get(4)?;
        let d = ClipData {
            text: r.get(2)?,
            files: files.and_then(|f| serde_json::from_str(&f).ok()),
            png: if r.get::<_, String>(1)? == "image" {
                Some(Vec::new())
            } else {
                None
            },
            ..Default::default()
        };
        let thumb: Option<Vec<u8>> = r.get(3)?;
        let mut v = view(
            r.get(0)?,
            &d,
            thumb.as_deref(),
            r.get(5)?,
            r.get(6)?,
            r.get(7)?,
            r.get::<_, i64>(8)? != 0,
            r.get(9)?,
            None,
        );
        v.kind = r.get(1)?;
        Ok(v)
    })?;
    let mut out: Vec<ItemView> = rows.collect::<Result<_, _>>()?;
    // the preview was cut to 2000 characters by the query: report the real length
    for v in out.iter_mut().filter(|v| v.chars >= 2000) {
        v.chars = db
            .query_row(
                "SELECT length(text) FROM items WHERE id = ?1",
                [v.id],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0) as usize;
    }
    Ok(out)
}

pub fn get(db: &Connection, id: i64) -> rusqlite::Result<Option<(ClipData, Option<String>)>> {
    db.query_row(
        "SELECT text, html, rtf, png, files, secret FROM items WHERE id = ?1",
        [id],
        |r| {
            let files: Option<String> = r.get(4)?;
            Ok((
                ClipData {
                    text: r.get(0)?,
                    html: r.get(1)?,
                    rtf: r.get(2)?,
                    png: r.get(3)?,
                    files: files.and_then(|f| serde_json::from_str(&f).ok()),
                },
                r.get(5)?,
            ))
        },
    )
    .optional()
}

pub fn touch(db: &Connection, id: i64) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE items SET used = ?2, uses = uses + 1 WHERE id = ?1",
        params![id, now()],
    )
    .map(|_| ())
}

pub fn delete(db: &Connection, id: i64) -> rusqlite::Result<()> {
    db.execute("DELETE FROM items WHERE id = ?1", [id])
        .map(|_| ())
}

pub fn set_pinned(db: &Connection, id: i64, pinned: bool) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE items SET pinned = ?2 WHERE id = ?1",
        params![id, pinned as i64],
    )
    .map(|_| ())
}

/// Removes everything but pinned items. Returns how many went.
pub fn clear(db: &Connection) -> rusqlite::Result<usize> {
    let n = db.execute("DELETE FROM items WHERE pinned = 0", [])?;
    let _ = db.execute_batch("VACUUM;");
    Ok(n)
}

/// Keeps the history inside the limits from settings. Pinned items are never removed.
/// `max_items` 0 means no limit; images are dropped oldest first once they pass `image_budget` bytes.
pub fn prune(
    db: &Connection,
    max_items: i64,
    image_budget: i64,
    max_age_days: i64,
) -> rusqlite::Result<usize> {
    let mut gone = 0;
    if max_age_days > 0 {
        let cutoff = now() - max_age_days * 86_400_000;
        gone += db.execute("DELETE FROM items WHERE pinned = 0 AND used < ?1", [cutoff])?;
    }
    if max_items > 0 {
        gone += db.execute(
            "DELETE FROM items WHERE pinned = 0 AND id NOT IN (SELECT id FROM items WHERE pinned = 0 ORDER BY used DESC LIMIT ?1)",
            [max_items],
        )?;
    }
    if image_budget > 0 {
        let total: i64 = db.query_row(
            "SELECT COALESCE(SUM(bytes), 0) FROM items WHERE pinned = 0 AND kind = 'image'",
            [],
            |r| r.get(0),
        )?;
        if total > image_budget {
            let mut st = db.prepare(
                "SELECT id, bytes FROM items WHERE pinned = 0 AND kind = 'image' ORDER BY used ASC",
            )?;
            let rows: Vec<(i64, i64)> = st
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<_, _>>()?;
            let mut over = total - image_budget;
            for (id, bytes) in rows {
                if over <= 0 {
                    break;
                }
                db.execute("DELETE FROM items WHERE id = ?1", [id])?;
                over -= bytes;
                gone += 1;
            }
        }
    }
    Ok(gone)
}

#[derive(Serialize)]
pub struct Stats {
    pub items: i64,
    pub images: i64,
    pub pinned: i64,
    pub image_bytes: i64,
    pub file_bytes: u64,
    pub oldest: Option<i64>,
}

pub fn stats(db: &Connection, path: &std::path::Path) -> rusqlite::Result<Stats> {
    let file_bytes = ["", "-wal"]
        .iter()
        .filter_map(|s| std::fs::metadata(format!("{}{s}", path.display())).ok())
        .map(|m| m.len())
        .sum();
    db.query_row(
        "SELECT COUNT(*), COALESCE(SUM(kind = 'image'), 0), COALESCE(SUM(pinned), 0), COALESCE(SUM(CASE WHEN kind = 'image' THEN bytes END), 0), MIN(created) FROM items",
        [],
        |r| Ok(Stats { items: r.get(0)?, images: r.get(1)?, pinned: r.get(2)?, image_bytes: r.get(3)?, file_bytes, oldest: r.get(4)? }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        open(std::path::Path::new(":memory:")).unwrap()
    }

    fn text(s: &str) -> ClipData {
        ClipData {
            text: Some(s.into()),
            ..Default::default()
        }
    }

    #[test]
    fn same_copy_moves_to_top() {
        let db = db();
        let a = insert(&db, &text("one"), Some("a.exe"), None).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        insert(&db, &text("two"), None, None).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert_eq!(insert(&db, &text("one"), None, None).unwrap(), a);
        let l = list(&db, "", "all", 0, 10).unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].preview, "one");
        assert_eq!(l[0].source.as_deref(), Some("a.exe"));
    }

    #[test]
    fn search_skips_secret_text() {
        let db = db();
        insert(
            &db,
            &text("hunter2-password"),
            Some("keepass.exe"),
            Some("marked private"),
        )
        .unwrap();
        insert(&db, &text("say hunter"), None, None).unwrap();
        let l = list(&db, "hunter", "all", 0, 10).unwrap();
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].preview, "say hunter");
        assert_eq!(
            list(&db, "keepass", "all", 0, 10).unwrap()[0].preview,
            mask("hunter2-password")
        );
        assert_eq!(
            list(&db, "50%", "all", 0, 10).unwrap().len(),
            0,
            "% is matched literally"
        );
    }

    #[test]
    fn prune_keeps_pinned_and_newest() {
        let db = db();
        let first = insert(&db, &text("pin me"), None, None).unwrap();
        set_pinned(&db, first, true).unwrap();
        for i in 0..5 {
            insert(&db, &text(&format!("item {i}")), None, None).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(prune(&db, 2, 0, 0).unwrap(), 3);
        let l: Vec<String> = list(&db, "", "all", 0, 10)
            .unwrap()
            .into_iter()
            .map(|v| v.preview)
            .collect();
        assert_eq!(l, vec!["item 4", "item 3", "pin me"]);
    }

    #[test]
    fn image_budget_drops_oldest_images() {
        let db = db();
        for i in 0..3u8 {
            let d = ClipData {
                png: Some(vec![i; 100]),
                ..Default::default()
            };
            insert(&db, &d, None, None).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        prune(&db, 0, 250, 0).unwrap();
        assert_eq!(list(&db, "", "image", 0, 10).unwrap().len(), 2);
    }
}
