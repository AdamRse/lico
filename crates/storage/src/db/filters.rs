//! `FilterRepository` on SQLite: smart filters (one row each, tags one per line) and the sort
//! order (a `settings` row). Unknown tags or orders (written by a newer lico) are skipped.

use lico_core::CoreResult;
use lico_core::model::{SmartFilter, SortOrder, Tag};
use lico_core::services::FilterRepository;
use rusqlite::params;

use super::Database;
use super::convert::db_err;

/// `settings` key of the console sort order.
const SORT_KEY: &str = "console.sort";

impl FilterRepository for Database {
    fn smart_filters(&self) -> CoreResult<Vec<SmartFilter>> {
        let conn = self.conn();
        let read = || -> rusqlite::Result<Vec<SmartFilter>> {
            let mut stmt = conn.prepare(
                "SELECT name, include, exclude, sort FROM smart_filters ORDER BY position",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(SmartFilter {
                    name: r.get(0)?,
                    include: tags(&r.get::<_, String>(1)?),
                    exclude: tags(&r.get::<_, String>(2)?),
                    sort: r
                        .get::<_, Option<String>>(3)?
                        .and_then(|s| SortOrder::parse(&s)),
                })
            })?;
            rows.collect()
        };
        read().map_err(db_err("cannot read smart filters"))
    }

    fn set_smart_filters(&self, filters: &[SmartFilter]) -> CoreResult<()> {
        let mut conn = self.conn();
        let mut write = || -> rusqlite::Result<()> {
            let tx = conn.transaction()?;
            tx.execute("DELETE FROM smart_filters", [])?;
            let mut insert = tx.prepare(
                "INSERT INTO smart_filters (position, name, include, exclude, sort)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for (i, f) in filters.iter().enumerate() {
                insert.execute(params![
                    i64::try_from(i).unwrap_or(i64::MAX),
                    f.name,
                    lines(&f.include),
                    lines(&f.exclude),
                    f.sort.map(|s| s.to_string()),
                ])?;
            }
            drop(insert);
            tx.commit()
        };
        write().map_err(db_err("cannot save smart filters"))
    }

    fn sort_order(&self) -> CoreResult<SortOrder> {
        let value = self
            .setting(SORT_KEY)
            .map_err(|e| lico_core::CoreError::backend("database: cannot read sort order", e))?;
        Ok(value.and_then(|v| SortOrder::parse(&v)).unwrap_or_default())
    }

    fn set_sort_order(&self, order: SortOrder) -> CoreResult<()> {
        self.set_setting(SORT_KEY, &order.to_string())
            .map_err(|e| lico_core::CoreError::backend("database: cannot save sort order", e))
    }
}

fn tags(text: &str) -> Vec<Tag> {
    text.lines().filter_map(Tag::parse).collect()
}

fn lines(tags: &[Tag]) -> String {
    tags.iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}
