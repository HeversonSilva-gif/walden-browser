//! Verify the C library selected for Servo, not just the Rust package version.
use rusqlite::Connection;

#[test]
fn bundled_sqlite_includes_the_wal_fix_and_preserves_transactions() -> rusqlite::Result<()> {
    let mut db = Connection::open_in_memory()?;
    let version: String = db.query_row("SELECT sqlite_version()", [], |r| r.get(0))?;
    assert!(rusqlite::version_number() >= 3_054_000, "SQLite {version}");
    eprintln!("SQLite {version}");
    db.execute(
        "CREATE TABLE entries (id INTEGER PRIMARY KEY, title TEXT)",
        [],
    )?;
    let tx = db.transaction()?;
    tx.execute("INSERT INTO entries (title) VALUES (?)", ["Órbita"])?;
    tx.commit()?;
    let tx = db.transaction()?;
    tx.execute("DELETE FROM entries", [])?;
    tx.rollback()?;
    let title: String = db.query_row("SELECT title FROM entries", [], |row| row.get(0))?;
    assert_eq!(title, "Órbita");
    Ok(())
}
