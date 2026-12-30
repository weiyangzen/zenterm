//! Block and job persistence.
use crate::codec::{json_col, to_json, version_col, version_param};
use crate::error::Result;
use crate::store::Store;
use rusqlite::{OptionalExtension, Row, params};
use zenterm_core::{Block, BlockId, Job, TabId};

macro_rules! select_block {
    ($tail:literal) => {
        concat!(
            "SELECT id, tab_id, view, connection, cwd, meta, version FROM blocks ",
            $tail
        )
    };
}

macro_rules! select_job {
    ($tail:literal) => {
        concat!(
            "SELECT id, block_id, cmd, cwd, connection, status, created_ms, meta, version FROM jobs ",
            $tail
        )
    };
}

fn row_to_block(r: &Row<'_>) -> rusqlite::Result<Block> {
    Ok(Block {
        id: BlockId::new(r.get::<_, String>(0)?),
        tab_id: TabId::new(r.get::<_, String>(1)?),
        view: r.get(2)?,
        connection: json_col(r, 3)?,
        cwd: r.get(4)?,
        meta: json_col(r, 5)?,
        version: version_col(r, 6)?,
    })
}

fn row_to_job(r: &Row<'_>) -> rusqlite::Result<Job> {
    Ok(Job {
        id: r.get(0)?,
        block_id: r.get::<_, Option<String>>(1)?.map(BlockId::new),
        cmd: json_col(r, 2)?,
        cwd: r.get(3)?,
        connection: json_col(r, 4)?,
        status: json_col(r, 5)?,
        created_ms: r.get(6)?,
        meta: json_col(r, 7)?,
        version: version_col(r, 8)?,
    })
}

impl Store {
    /// Insert or update a block (bumps its stored version). The tab must exist.
    pub fn put_block(&self, b: &Block) -> Result<()> {
        let connection = to_json("block.connection", &b.connection)?;
        let meta = to_json("block.meta", &b.meta)?;
        self.write(|tx| {
            tx.prepare_cached(
                "INSERT INTO blocks (id, tab_id, view, connection, cwd, meta, version)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7 + 1)
                 ON CONFLICT (id) DO UPDATE SET
                     tab_id = excluded.tab_id,
                     view = excluded.view,
                     connection = excluded.connection,
                     cwd = excluded.cwd,
                     meta = excluded.meta,
                     version = max(blocks.version + 1, excluded.version)",
            )?
            .execute(params![
                b.id.as_str(),
                b.tab_id.as_str(),
                b.view,
                connection,
                b.cwd,
                meta,
                version_param(b.version),
            ])?;
            Ok(())
        })
    }

    /// Fetch a block by id.
    pub fn get_block(&self, id: &BlockId) -> Result<Option<Block>> {
        self.read(|c| {
            let mut st = c.prepare_cached(select_block!("WHERE id = ?1"))?;
            Ok(st.query_row([id.as_str()], row_to_block).optional()?)
        })
    }

    /// Blocks of a tab, in insertion order.
    pub fn list_blocks(&self, tab: &TabId) -> Result<Vec<Block>> {
        self.read(|c| {
            let mut st = c.prepare_cached(select_block!("WHERE tab_id = ?1 ORDER BY rowid"))?;
            let rows = st.query_map([tab.as_str()], row_to_block)?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    /// All blocks across every tab and workspace, in insertion order (`PLT-020`, supports
    /// cross-PAGE/hibernated-tab `Call for Grid` discovery).
    pub fn list_all_blocks(&self) -> Result<Vec<Block>> {
        self.read(|c| {
            let mut st = c.prepare_cached(select_block!("ORDER BY rowid"))?;
            let rows = st.query_map([], row_to_block)?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    /// Highest persisted positive `grid:num` across all blocks (`0` if none assigned yet, `PLT-020`).
    pub fn max_grid_num(&self) -> Result<u32> {
        self.read(|c| {
            let mut st = c.prepare_cached("SELECT meta FROM blocks")?;
            let mut rows = st.query([])?;
            let mut max_num: u32 = 0;
            while let Some(r) = rows.next()? {
                let meta: zenterm_core::MetaMap = json_col(r, 0)?;
                if let Some(n) = meta
                    .get(zenterm_core::GRID_NUM_META_KEY)
                    .and_then(serde_json::Value::as_u64)
                    .and_then(|v| u32::try_from(v).ok())
                {
                    max_num = max_num.max(n);
                }
            }
            Ok(max_num)
        })
    }

    /// Atomically reassign `id` to `target_tab` in one SQLite write transaction, preserving
    /// its `BlockId`, `meta` (`grid:num`, `grid:pinned`, `term:job`), `cwd`, `connection`,
    /// and any attached jobs (`PLT-020`). Returns `Ok(true)` if the block exists (no-op if
    /// already in `target_tab`), `Ok(false)` if no such block exists, or
    /// `Err(StoreError::MissingParent)` if `target_tab` does not exist.
    pub fn move_block_to_tab(&self, id: &BlockId, target_tab: &TabId) -> Result<bool> {
        self.write(|tx| {
            let target_exists: Option<i64> = tx
                .prepare_cached("SELECT 1 FROM tabs WHERE id = ?1")?
                .query_row([target_tab.as_str()], |r| r.get(0))
                .optional()?;
            if target_exists.is_none() {
                return Err(crate::StoreError::MissingParent);
            }
            let current_tab: Option<String> = tx
                .prepare_cached("SELECT tab_id FROM blocks WHERE id = ?1")?
                .query_row([id.as_str()], |r| r.get(0))
                .optional()?;
            let Some(cur) = current_tab else {
                return Ok(false);
            };
            if cur == target_tab.as_str() {
                return Ok(true);
            }
            tx.prepare_cached("UPDATE blocks SET tab_id = ?1, version = version + 1 WHERE id = ?2")?
                .execute(params![target_tab.as_str(), id.as_str()])?;
            Ok(true)
        })
    }

    /// Return the subset of `ids` that currently exist in `blocks`, in chunked queries under one
    /// read lock (`PLT-018`, eliminates N-query orphan-reaper loops).
    pub fn existing_block_ids(&self, ids: &[BlockId]) -> Result<std::collections::HashSet<BlockId>> {
        let mut present = std::collections::HashSet::with_capacity(ids.len());
        if ids.is_empty() {
            return Ok(present);
        }
        self.read(|c| {
            for chunk in ids.chunks(500) {
                let mut sql = String::from("SELECT id FROM blocks WHERE id IN (");
                for i in 0..chunk.len() {
                    if i > 0 {
                        sql.push(',');
                    }
                    sql.push('?');
                }
                sql.push(')');
                let mut st = c.prepare(&sql)?;
                let refs: Vec<&str> = chunk.iter().map(BlockId::as_str).collect();
                let mut rows = st.query(rusqlite::params_from_iter(refs))?;
                while let Some(r) = rows.next()? {
                    present.insert(BlockId::new(r.get::<_, String>(0)?));
                }
            }
            Ok(present)
        })
    }

    /// Atomically merge `updates` into `id`'s `meta` JSON map (`null` removes a key),
    /// leaving `tab_id`, `view`, `connection` and `cwd` untouched. Returns `Ok(true)` when the
    /// block exists (bumping `version` only when `meta` actually changed), `Ok(false)` when no
    /// such block exists.
    pub fn merge_block_meta(
        &self,
        id: &BlockId,
        updates: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<bool> {
        if updates.is_empty() {
            return self.read(|c| {
                let exists: Option<i64> = c
                    .prepare_cached("SELECT 1 FROM blocks WHERE id = ?1")?
                    .query_row([id.as_str()], |r| r.get(0))
                    .optional()?;
                Ok(exists.is_some())
            });
        }
        self.write(|tx| {
            let existing: Option<zenterm_core::MetaMap> = tx
                .prepare_cached("SELECT meta FROM blocks WHERE id = ?1")?
                .query_row([id.as_str()], |r| json_col(r, 0))
                .optional()?;
            let Some(mut meta) = existing else {
                return Ok(false);
            };
            let mut changed = false;
            for (k, v) in updates {
                if v.is_null() {
                    if meta.remove(k).is_some() {
                        changed = true;
                    }
                } else if meta.get(k) != Some(v) {
                    meta.insert(k.clone(), v.clone());
                    changed = true;
                }
            }
            if changed {
                let encoded = to_json("block.meta", &meta)?;
                tx.prepare_cached("UPDATE blocks SET meta = ?1, version = version + 1 WHERE id = ?2")?
                    .execute(params![encoded, id.as_str()])?;
            }
            Ok(true)
        })
    }

    /// Return the subset of `ids` that currently exist in `blocks`, mapped to their authoritative
    /// `meta["term:job"]` value (if present), in chunked queries under one read lock.
    pub fn existing_block_term_jobs(
        &self,
        ids: &[BlockId],
    ) -> Result<std::collections::HashMap<BlockId, Option<String>>> {
        let mut present = std::collections::HashMap::with_capacity(ids.len());
        if ids.is_empty() {
            return Ok(present);
        }
        self.read(|c| {
            for chunk in ids.chunks(500) {
                let mut sql = String::from("SELECT id, meta FROM blocks WHERE id IN (");
                for i in 0..chunk.len() {
                    if i > 0 {
                        sql.push(',');
                    }
                    sql.push('?');
                }
                sql.push(')');
                let mut st = c.prepare(&sql)?;
                let refs: Vec<&str> = chunk.iter().map(BlockId::as_str).collect();
                let mut rows = st.query(rusqlite::params_from_iter(refs))?;
                while let Some(r) = rows.next()? {
                    let bid = BlockId::new(r.get::<_, String>(0)?);
                    let meta: zenterm_core::MetaMap = json_col(r, 1)?;
                    let job = meta
                        .get("term:job")
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned);
                    present.insert(bid, job);
                }
            }
            Ok(present)
        })
    }

    /// Delete a block; jobs attached to it are detached (`block_id` becomes `None`).
    pub fn delete_block(&self, id: &BlockId) -> Result<()> {
        self.write(|tx| {
            tx.prepare_cached("DELETE FROM blocks WHERE id = ?1")?
                .execute([id.as_str()])?;
            Ok(())
        })
    }

    /// Insert or update a job (bumps its stored version). A set `block_id` must exist.
    pub fn put_job(&self, j: &Job) -> Result<()> {
        let cmd = to_json("job.cmd", &j.cmd)?;
        let connection = to_json("job.connection", &j.connection)?;
        let status = to_json("job.status", &j.status)?;
        let meta = to_json("job.meta", &j.meta)?;
        self.write(|tx| {
            tx.prepare_cached(
                "INSERT INTO jobs (id, block_id, cmd, cwd, connection, status, created_ms, meta, version)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9 + 1)
                 ON CONFLICT (id) DO UPDATE SET
                     block_id = excluded.block_id,
                     cmd = excluded.cmd,
                     cwd = excluded.cwd,
                     connection = excluded.connection,
                     status = excluded.status,
                     created_ms = excluded.created_ms,
                     meta = excluded.meta,
                     version = max(jobs.version + 1, excluded.version)",
            )?
            .execute(params![
                j.id,
                j.block_id.as_ref().map(BlockId::as_str),
                cmd,
                j.cwd,
                connection,
                status,
                j.created_ms,
                meta,
                version_param(j.version),
            ])?;
            Ok(())
        })
    }

    /// Fetch a job by id.
    pub fn get_job(&self, id: &str) -> Result<Option<Job>> {
        self.read(|c| {
            let mut st = c.prepare_cached(select_job!("WHERE id = ?1"))?;
            Ok(st.query_row([id], row_to_job).optional()?)
        })
    }

    /// All jobs, oldest first.
    pub fn list_jobs(&self) -> Result<Vec<Job>> {
        self.read(|c| {
            let mut st = c.prepare_cached(select_job!("ORDER BY created_ms, id"))?;
            let rows = st.query_map([], row_to_job)?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    /// Delete a job.
    pub fn delete_job(&self, id: &str) -> Result<()> {
        self.write(|tx| {
            tx.prepare_cached("DELETE FROM jobs WHERE id = ?1")?
                .execute([id])?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StoreError;
    use zenterm_core::{
        AccentToken, ConnectionRef, JobStatus, MetaMap, Tab, TabKind, Workspace, new_id, now_ms,
    };

    fn setup() -> (Store, Tab) {
        let s = Store::open_in_memory().unwrap();
        let w = Workspace::new("/r", ConnectionRef::Local, AccentToken::Sage);
        s.put_workspace(&w).unwrap();
        let t = Tab::new(w.id.clone(), TabKind::Main, "main", "/r");
        s.put_tab(&t).unwrap();
        (s, t)
    }

    fn job(block: Option<BlockId>, created_ms: i64) -> Job {
        Job {
            id: new_id("job"),
            block_id: block,
            cmd: vec!["sh".into(), "-c".into(), "echo '; DROP TABLE jobs; --".into()],
            cwd: "/r".into(),
            connection: "wsl://Ubuntu".parse().unwrap(),
            status: JobStatus::Running,
            created_ms,
            meta: MetaMap::new(),
            version: 0,
        }
    }

    #[test]
    fn blocks_roundtrip_in_insertion_order() {
        let (s, t) = setup();
        let mut ids = Vec::new();
        for view in ["term", "files", "preview"] {
            let mut b = Block::new(t.id.clone(), view);
            b.connection = "ssh://u@h".parse().unwrap();
            b.cwd = Some("/srv/ü".into());
            s.put_block(&b).unwrap();
            ids.push(b.id);
        }
        // Updating the first block must not move it.
        let mut first = s.get_block(&ids[0]).unwrap().unwrap();
        first.cwd = None;
        s.put_block(&first).unwrap();
        let got = s.list_blocks(&t.id).unwrap();
        assert_eq!(got.iter().map(|b| b.id.clone()).collect::<Vec<_>>(), ids);
        assert_eq!(got[0].cwd, None);
        assert_eq!(got[0].version, 2);
        assert_eq!(got[1].connection, "ssh://u@h".parse::<ConnectionRef>().unwrap());
    }

    #[test]
    fn block_requires_tab() {
        let s = Store::open_in_memory().unwrap();
        let b = Block::new(TabId::new("tab-missing"), "term");
        assert!(matches!(s.put_block(&b), Err(StoreError::MissingParent)));
    }

    #[test]
    fn jobs_roundtrip_order_and_detach_on_block_delete() {
        let (s, t) = setup();
        let b = Block::new(t.id.clone(), "term");
        s.put_block(&b).unwrap();
        let late = job(None, now_ms());
        let mut early = job(Some(b.id.clone()), 5);
        early.status = JobStatus::Exited { code: -9 };
        s.put_job(&late).unwrap();
        s.put_job(&early).unwrap();
        let got = s.get_job(&early.id).unwrap().unwrap();
        assert_eq!(got.cmd, early.cmd);
        assert_eq!(got.status, early.status);
        assert_eq!(got.connection, early.connection);
        let order: Vec<_> = s.list_jobs().unwrap().into_iter().map(|j| j.id).collect();
        assert_eq!(order, vec![early.id.clone(), late.id.clone()]);

        s.delete_block(&b.id).unwrap();
        assert!(s.get_block(&b.id).unwrap().is_none());
        assert_eq!(s.get_job(&early.id).unwrap().unwrap().block_id, None);

        s.delete_job(&early.id).unwrap();
        assert!(s.get_job(&early.id).unwrap().is_none());
        assert_eq!(s.list_jobs().unwrap().len(), 1);
    }

    #[test]
    fn job_with_unknown_block_is_rejected() {
        let s = Store::open_in_memory().unwrap();
        let j = job(Some(BlockId::new("blk-missing")), 1);
        assert!(matches!(s.put_job(&j), Err(StoreError::MissingParent)));
    }

    #[test]
    fn merge_block_meta_and_existing_term_jobs() {
        let (s, t) = setup();
        let mut b = Block::new(t.id.clone(), "term");
        b.cwd = Some("/work".into());
        b.meta.insert("argv".into(), serde_json::json!(["/bin/sh"]));
        s.put_block(&b).unwrap();
        let mut up = serde_json::Map::new();
        up.insert("term:job".into(), serde_json::json!("job-1"));
        assert!(s.merge_block_meta(&b.id, &up).unwrap());
        let got = s.get_block(&b.id).unwrap().unwrap();
        assert_eq!(got.cwd.as_deref(), Some("/work"));
        assert_eq!(got.meta.get("argv"), Some(&serde_json::json!(["/bin/sh"])));
        assert_eq!(got.meta.get("term:job"), Some(&serde_json::json!("job-1")));
        let ver_after_set = got.version;
        // Idempotent merge does not bump version.
        assert!(s.merge_block_meta(&b.id, &up).unwrap());
        assert_eq!(s.get_block(&b.id).unwrap().unwrap().version, ver_after_set);
        let jobs = s
            .existing_block_term_jobs(&[b.id.clone(), BlockId::new("blk-missing")])
            .unwrap();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs.get(&b.id).and_then(|v| v.as_deref()), Some("job-1"));
        // Null removes key.
        let mut rm = serde_json::Map::new();
        rm.insert("term:job".into(), serde_json::Value::Null);
        assert!(s.merge_block_meta(&b.id, &rm).unwrap());
        assert!(!s.get_block(&b.id).unwrap().unwrap().meta.contains_key("term:job"));
        assert!(!s.merge_block_meta(&BlockId::new("blk-missing"), &up).unwrap());
    }

    #[test]
    fn list_all_blocks_max_grid_num_and_move_block_to_tab() {
        let (s, t1) = setup();
        let t2 = Tab::new(t1.workspace_id.clone(), TabKind::TermTab, "page-2", "/r");
        s.put_tab(&t2).unwrap();

        assert_eq!(s.max_grid_num().unwrap(), 0);
        let mut b1 = Block::new(t1.id.clone(), "term");
        b1.set_grid_num(3);
        b1.set_pinned(true);
        b1.cwd = Some("/work/one".into());
        s.put_block(&b1).unwrap();
        let j = job(Some(b1.id.clone()), 10);
        s.put_job(&j).unwrap();

        let mut b2 = Block::new(t2.id.clone(), "term");
        b2.set_grid_num(11);
        s.put_block(&b2).unwrap();

        assert_eq!(s.list_all_blocks().unwrap().len(), 2);
        assert_eq!(s.max_grid_num().unwrap(), 11);

        // Moving to missing tab fails cleanly.
        assert!(matches!(
            s.move_block_to_tab(&b1.id, &TabId::new("tab-nope")),
            Err(StoreError::MissingParent)
        ));
        // Moving missing block returns Ok(false).
        assert!(!s.move_block_to_tab(&BlockId::new("blk-nope"), &t2.id).unwrap());
        // Same-tab move is a no-op (version unchanged).
        let v_before = s.get_block(&b1.id).unwrap().unwrap().version;
        assert!(s.move_block_to_tab(&b1.id, &t1.id).unwrap());
        assert_eq!(s.get_block(&b1.id).unwrap().unwrap().version, v_before);

        // Cross-tab move updates tab_id, bumps version, preserves meta/cwd/job.
        assert!(s.move_block_to_tab(&b1.id, &t2.id).unwrap());
        let moved = s.get_block(&b1.id).unwrap().unwrap();
        assert_eq!(moved.tab_id, t2.id);
        assert_eq!(moved.version, v_before + 1);
        assert_eq!(moved.grid_num(), Some(3));
        assert!(moved.is_pinned());
        assert_eq!(moved.cwd.as_deref(), Some("/work/one"));
        assert_eq!(s.get_job(&j.id).unwrap().unwrap().block_id, Some(b1.id.clone()));
        assert!(s.list_blocks(&t1.id).unwrap().is_empty());
        assert_eq!(s.list_blocks(&t2.id).unwrap().len(), 2);
    }
}
