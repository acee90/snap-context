use anyhow::{ensure, Context, Result};
use image::{DynamicImage, ImageFormat, RgbaImage};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::{
    fs,
    io::{self, Cursor, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use tempfile::NamedTempFile;

const DAY: i64 = 86_400;
const RECENT_LIMIT: usize = 5;

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capture {
    pub id: i64,
    pub name: String,
    pub app: String,
    pub created_at: i64,
    pub archived_at: Option<i64>,
    pub delete_at: Option<i64>,
    pub width: u32,
    pub height: u32,
}

struct Entry {
    item: Capture,
    pending: String,
    digest: String,
}

pub struct Library {
    db: Connection,
    pub root: PathBuf,
}

#[derive(Default)]
pub struct Cleanup {
    pub changed: bool,
    pub errors: Vec<String>,
}

fn safe_subject(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let short: String = cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(56)
        .collect();
    let short = short.trim_matches(['.', ' ']);
    // Windows treats a reserved device name before the first dot as a device, even with a suffix.
    let first = short
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let numbered = first
        .strip_prefix("COM")
        .or_else(|| first.strip_prefix("LPT"));
    if matches!(first.as_str(), "CON" | "NUL" | "AUX" | "PRN")
        || numbered.is_some_and(|n| {
            matches!(
                n,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    {
        return format!("_{short}");
    }
    if short.is_empty() {
        "화면 캡처".into()
    } else {
        short.into()
    }
}

fn encode(img: &DynamicImage, format: ImageFormat) -> Result<Vec<u8>> {
    let mut buffer = Cursor::new(Vec::new());
    img.write_to(&mut buffer, format)?;
    Ok(buffer.into_inner())
}

fn verify(path: &Path, digest: &str) -> Result<()> {
    ensure!(
        fs::symlink_metadata(path)?.is_file(),
        "일반 파일만 정리할 수 있습니다."
    );
    let mut hasher = blake3::Hasher::new();
    hasher.update_reader(fs::File::open(path)?)?;
    ensure!(
        hasher.finalize().to_hex().as_str() == digest,
        "외부에서 변경된 파일을 유지했습니다."
    );
    Ok(())
}

impl Library {
    pub fn open(root: PathBuf, data: &Path) -> Result<Self> {
        fs::create_dir_all(root.join("Archive"))?;
        fs::create_dir_all(data)?;
        let db = Connection::open(data.join("library.sqlite3"))?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS counters(subject TEXT PRIMARY KEY, last_number INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS captures(
               id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE COLLATE NOCASE,
               app TEXT NOT NULL, created_at INTEGER NOT NULL, archived_at INTEGER, delete_at INTEGER,
               width INTEGER NOT NULL, height INTEGER NOT NULL, thumb BLOB NOT NULL,
               digest TEXT NOT NULL, pending TEXT NOT NULL DEFAULT ''
             );"
        )?;
        Ok(Self { db, root })
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row("SELECT value FROM settings WHERE key=?1", [key], |row| {
                row.get(0)
            })
            .optional()?)
    }

    pub fn settings(&mut self, pairs: &[(&str, &str)]) -> Result<()> {
        let tx = self.db.transaction()?;
        for &(key, value) in pairs {
            tx.execute(
                "INSERT OR REPLACE INTO settings(key,value) VALUES(?1,?2)",
                [key, value],
            )?;
        }
        Ok(tx.commit()?)
    }

    pub fn save(
        &mut self,
        pixels: &RgbaImage,
        title: &str,
        app: &str,
        timestamp: i64,
    ) -> Result<i64> {
        let subject = safe_subject(if title.trim().is_empty() { app } else { title });
        let image = DynamicImage::ImageRgba8(pixels.clone());
        let preview = encode(&image.thumbnail(240, 160), ImageFormat::Png)?;
        let mut temp = NamedTempFile::new_in(&self.root)?;
        image.write_to(temp.as_file_mut(), ImageFormat::Png)?;
        temp.as_file_mut().flush()?;
        temp.as_file().sync_all()?;
        let digest = blake3::Hasher::new()
            .update_reader(fs::File::open(temp.path())?)?
            .finalize()
            .to_hex()
            .to_string();
        loop {
            let tx = self.db.transaction()?;
            let mut n: i64 = tx
                .query_row(
                    "SELECT last_number FROM counters WHERE subject=?1",
                    [&subject],
                    |r| r.get(0),
                )
                .optional()?
                .unwrap_or(0);
            let name = loop {
                n += 1;
                let candidate = format!("{subject} {n:02}.png");
                let tracked: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM captures WHERE name=?1)",
                    [&candidate],
                    |r| r.get(0),
                )?;
                if !tracked
                    && !self.root.join(&candidate).try_exists()?
                    && !self.root.join("Archive").join(&candidate).try_exists()?
                {
                    break candidate;
                }
            };
            tx.execute(
                "INSERT OR REPLACE INTO counters VALUES(?1,?2)",
                params![subject, n],
            )?;
            tx.execute(
                "INSERT INTO captures(name,app,created_at,width,height,thumb,digest,pending)
                        VALUES(?1,?2,?3,?4,?5,?6,?7,'save')",
                params![
                    name,
                    app,
                    timestamp,
                    pixels.width(),
                    pixels.height(),
                    preview,
                    digest
                ],
            )?;
            let id = tx.last_insert_rowid();
            tx.commit()?;
            match temp.persist_noclobber(self.root.join(&name)) {
                Ok(_) => {
                    self.db
                        .execute("UPDATE captures SET pending='' WHERE id=?1", [id])?;
                    return Ok(id);
                }
                Err(e) => {
                    self.db.execute("DELETE FROM captures WHERE id=?1", [id])?;
                    if e.error.kind() != io::ErrorKind::AlreadyExists {
                        return Err(e.error.into());
                    }
                    temp = e.file;
                }
            }
        }
    }

    fn entries(&self) -> Result<Vec<Entry>> {
        let mut query = self.db.prepare(
            "SELECT id,name,app,created_at,archived_at,delete_at,width,height,pending,digest
                                         FROM captures ORDER BY created_at DESC,id DESC",
        )?;
        let entries = query
            .query_map([], |r| {
                Ok(Entry {
                    item: Capture {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        app: r.get(2)?,
                        created_at: r.get(3)?,
                        archived_at: r.get(4)?,
                        delete_at: r.get(5)?,
                        width: r.get(6)?,
                        height: r.get(7)?,
                    },
                    pending: r.get(8)?,
                    digest: r.get(9)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(entries)
    }

    pub fn list(&self) -> Result<Vec<Capture>> {
        Ok(self
            .entries()?
            .into_iter()
            .filter(|e| e.pending != "save")
            .map(|e| e.item)
            .collect())
    }

    pub fn thumbnail(&self, id: i64) -> Result<Vec<u8>> {
        Ok(self
            .db
            .query_row("SELECT thumb FROM captures WHERE id=?1", [id], |r| r.get(0))?)
    }

    pub fn path(&self, id: i64) -> Result<PathBuf> {
        let (name, archived): (String, bool) = self.db.query_row(
            "SELECT name,archived_at IS NOT NULL FROM captures WHERE id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let path = if archived {
            self.root.join("Archive")
        } else {
            self.root.clone()
        }
        .join(name);
        ensure!(path.is_file(), "파일이 원래 위치에 없습니다.");
        Ok(path)
    }

    pub fn schedule(&mut self, ids: &[i64], at: Option<i64>, timestamp: i64) -> Result<()> {
        ensure!(!ids.is_empty(), "먼저 캡처를 선택하세요.");
        ensure!(
            at.is_none_or(|v| v > timestamp),
            "현재보다 뒤의 시각을 선택하세요."
        );
        let tx = self.db.transaction()?;
        for id in ids {
            let updated = tx.execute("UPDATE captures SET delete_at=?2, pending=CASE WHEN pending='trash' THEN '' ELSE pending END WHERE id=?1", params![id,at])?;
            ensure!(updated == 1, "선택한 캡처를 찾을 수 없습니다.");
        }
        Ok(tx.commit()?)
    }

    pub fn clean(&mut self, timestamp: i64) -> Result<Cleanup> {
        let context = trash::TrashContext::new();
        #[cfg(target_os = "macos")]
        let context = {
            use trash::macos::{DeleteMethod, TrashContextExtMacos};
            let mut context = context;
            context.set_delete_method(DeleteMethod::NsFileManager);
            context
        };
        self.clean_with(timestamp, |p| Ok(context.delete(p)?))
    }

    fn clean_with(
        &mut self,
        timestamp: i64,
        mut trash_file: impl FnMut(&Path) -> Result<()>,
    ) -> Result<Cleanup> {
        let mut report = Cleanup::default();
        let mut recent_count = 0;
        for entry in self.entries()? {
            if entry.item.archived_at.is_none() {
                recent_count += 1;
            }
            match self.clean_entry(&entry, recent_count, timestamp, &mut trash_file) {
                Ok(changed) => report.changed |= changed,
                Err(e) => report.errors.push(format!("{} · {e}", entry.item.name)),
            }
        }
        Ok(report)
    }

    fn clean_entry(
        &self,
        e: &Entry,
        rank: usize,
        time: i64,
        trash_file: &mut impl FnMut(&Path) -> Result<()>,
    ) -> Result<bool> {
        let c = &e.item;
        let recent = self.root.join(&c.name);
        let archive = self.root.join("Archive").join(&c.name);
        let path = if c.archived_at.is_some() {
            &archive
        } else {
            &recent
        };
        if e.pending == "save" {
            if path.try_exists()? {
                verify(path, &e.digest)?;
                self.db
                    .execute("UPDATE captures SET pending='' WHERE id=?1", [c.id])?;
            } else {
                self.db
                    .execute("DELETE FROM captures WHERE id=?1", [c.id])?;
            }
            return Ok(true);
        }
        // Finish an interrupted move before applying another deadline to this file.
        if e.pending == "move" {
            return self.archive(e, &recent, &archive, time);
        }
        let due = c.delete_at.is_some_and(|t| t <= time)
            || c.archived_at
                .is_some_and(|t| time.saturating_sub(t) >= 7 * DAY);
        if due || e.pending == "trash" {
            if path.try_exists()? {
                verify(path, &e.digest)?;
                self.db
                    .execute("UPDATE captures SET pending='trash' WHERE id=?1", [c.id])?;
                trash_file(path)?;
            }
            self.db
                .execute("DELETE FROM captures WHERE id=?1", [c.id])?;
            return Ok(true);
        }
        if c.archived_at.is_none()
            && (rank > RECENT_LIMIT || time.saturating_sub(c.created_at) >= DAY)
        {
            ensure!(
                !archive.try_exists()?,
                "Archive에 같은 이름의 파일이 있습니다."
            );
            verify(&recent, &e.digest)?;
            self.db
                .execute("UPDATE captures SET pending='move' WHERE id=?1", [c.id])?;
            return self.archive(e, &recent, &archive, time);
        }
        Ok(false)
    }

    fn archive(&self, e: &Entry, recent: &Path, archive: &Path, time: i64) -> Result<bool> {
        if !archive.try_exists()? {
            verify(recent, &e.digest)?;
            // Stage a copy in the destination directory. Publication must never overwrite a user's file.
            if fs::hard_link(recent, archive).is_err() && !archive.try_exists()? {
                let mut tmp =
                    NamedTempFile::new_in(archive.parent().context("Archive 경로 오류")?)?;
                io::copy(&mut fs::File::open(recent)?, tmp.as_file_mut())?;
                tmp.as_file().sync_all()?;
                tmp.persist_noclobber(archive)?;
            }
        }
        verify(archive, &e.digest)?;
        if recent.try_exists()? {
            verify(recent, &e.digest)?;
            fs::remove_file(recent)?;
        }
        self.db.execute(
            "UPDATE captures SET archived_at=?2,pending='' WHERE id=?1",
            params![e.item.id, time],
        )?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    use tempfile::{tempdir, TempDir};

    fn library(dir: &TempDir) -> Library {
        Library::open(dir.path().join("Pictures"), &dir.path().join("state")).unwrap()
    }
    fn save(lib: &mut Library, timestamp: i64) -> i64 {
        let image = RgbaImage::from_pixel(3, 2, Rgba([1, 2, 3, 255]));
        lib.save(&image, "설계: 일정", "Editor", timestamp).unwrap()
    }
    fn sweep(lib: &mut Library, time: i64) -> Cleanup {
        lib.clean_with(time, |p| Ok(fs::remove_file(p)?)).unwrap()
    }

    #[test]
    fn sequence_and_history_survive_rotation_restart_and_expiry() {
        let dir = tempdir().unwrap();
        let mut lib = library(&dir);
        fs::write(lib.root.join("설계 일정 01.png"), b"external").unwrap();
        let ids: Vec<_> = (0..6).map(|_| save(&mut lib, 100)).collect();
        assert!(sweep(&mut lib, 100).errors.is_empty());
        assert_eq!(
            lib.path(ids[0]).unwrap(),
            lib.root.join("Archive/설계 일정 02.png")
        );
        assert_eq!(lib.list().unwrap()[0].id, ids[5]);
        assert!(lib.thumbnail(ids[0]).unwrap().starts_with(b"\x89PNG"));
        drop(lib);
        let mut lib = library(&dir);
        assert!(!sweep(&mut lib, 100 + DAY - 1).changed);
        assert!(sweep(&mut lib, 100 + DAY).changed);
        assert!(!sweep(&mut lib, 100 + 7 * DAY - 1).changed);
        assert!(sweep(&mut lib, 100 + 7 * DAY).changed);
        assert_eq!(lib.list().unwrap().len(), 5);
        assert!(sweep(&mut lib, 100 + 8 * DAY).changed);
        assert!(lib.list().unwrap().is_empty());
        assert_eq!(
            fs::read(lib.root.join("설계 일정 01.png")).unwrap(),
            b"external"
        );
        let id = save(&mut lib, 100 + 9 * DAY);
        assert!(lib.path(id).unwrap().ends_with("설계 일정 08.png"));
    }

    #[test]
    fn batch_deadline_is_atomic_cancelable_and_survives_archive() {
        let dir = tempdir().unwrap();
        let mut lib = library(&dir);
        let a = save(&mut lib, 0);
        let b = save(&mut lib, 0);
        assert!(lib.schedule(&[a, -1], Some(3 * DAY), 1).is_err());
        assert!(lib.list().unwrap().iter().all(|e| e.delete_at.is_none()));
        assert!(lib.schedule(&[a], Some(0), 1).is_err());
        lib.schedule(&[a, b], Some(3 * DAY), 1).unwrap();
        sweep(&mut lib, DAY);
        drop(lib);
        let mut lib = library(&dir);
        lib.schedule(&[a], None, DAY).unwrap();
        assert!(!sweep(&mut lib, 3 * DAY - 1).changed);
        assert!(sweep(&mut lib, 3 * DAY).changed);
        assert!(lib.path(a).is_ok());
        assert!(lib.path(b).is_err());
        assert!(sweep(&mut lib, 8 * DAY).changed);
        assert!(lib.list().unwrap().is_empty());
    }

    #[test]
    fn conflicts_and_trash_failures_preserve_files_for_retry() {
        let dir = tempdir().unwrap();
        let mut lib = library(&dir);
        let id = save(&mut lib, 10);
        let recent = lib.path(id).unwrap();
        let archive = lib.root.join("Archive").join(recent.file_name().unwrap());
        fs::write(&archive, b"user-file").unwrap();
        assert_eq!(sweep(&mut lib, 10 + DAY).errors.len(), 1);
        assert_eq!(fs::read(&archive).unwrap(), b"user-file");
        assert_eq!(lib.path(id).unwrap(), recent);
        fs::remove_file(&archive).unwrap();
        assert!(sweep(&mut lib, 11 + DAY).changed);
        lib.schedule(&[id], Some(3 * DAY), 2 * DAY).unwrap();
        let result = lib
            .clean_with(3 * DAY, |_| anyhow::bail!("locked"))
            .unwrap();
        assert!(!result.errors.is_empty());
        assert!(lib.path(id).is_ok());
        lib.schedule(&[id], None, 3 * DAY).unwrap();
        assert!(!sweep(&mut lib, 3 * DAY + 1).changed);
        fs::write(&archive, b"replacement").unwrap();
        assert!(!sweep(&mut lib, 10 * DAY).errors.is_empty());
        assert_eq!(fs::read(&archive).unwrap(), b"replacement");
    }

    #[test]
    fn finish_interrupted_save_move_and_trash() {
        let dir = tempdir().unwrap();
        let mut lib = library(&dir);
        let id = save(&mut lib, 0);
        lib.db
            .execute("UPDATE captures SET pending='save' WHERE id=?1", [id])
            .unwrap();
        assert!(sweep(&mut lib, 1).changed);
        let recent = lib.path(id).unwrap();
        let archive = lib.root.join("Archive").join(recent.file_name().unwrap());
        lib.db
            .execute("UPDATE captures SET pending='move' WHERE id=?1", [id])
            .unwrap();
        fs::hard_link(&recent, &archive).unwrap();
        drop(lib);
        let mut lib = library(&dir);
        assert!(sweep(&mut lib, 15).changed);
        assert_eq!(lib.path(id).unwrap(), archive);
        assert!(!recent.exists());
        lib.db
            .execute("UPDATE captures SET pending='trash' WHERE id=?1", [id])
            .unwrap();
        fs::remove_file(&archive).unwrap();
        assert!(sweep(&mut lib, 16).changed);
        assert!(lib.list().unwrap().is_empty());
    }

    #[test]
    fn subjects_are_valid_filename_components() {
        assert_eq!(safe_subject("../NUL.report"), "_NUL.report");
        assert_eq!(safe_subject(" ..??.. "), "화면 캡처");
        assert!(safe_subject(&"화".repeat(200)).chars().count() <= 56);
    }
}
