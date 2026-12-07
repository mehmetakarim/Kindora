//! Veritabanı içeriğinin dökümü ve karması — geçişin veri kaybetmediğini
//! kanıtlamak için. Yalnız okur.
//!
//! Döküm: her tablo için ad, sütun adları ve `rowid` sırasıyla bütün satırlar;
//! her değer türüyle birlikte yazılır (`NULL`, tamsayı, gerçek, metin, blob).
//! Karma: dökümün FNV-1a 64 bit özeti. Kriptografik değildir; aynı içeriğin
//! aynı karmayı verdiğini göstermek içindir. Testler ayrıca dökümün kendisini
//! karşılaştırır.

use rusqlite::types::ValueRef;
use rusqlite::Connection;

fn fnv1a(hash: &mut u64, bytes: &[u8]) {
    for b in bytes {
        *hash ^= u64::from(*b);
        *hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
}

/// Kullanıcı tablolarının adları (SQLite iç tabloları hariç), ada göre sıralı.
pub fn table_names(conn: &Connection) -> rusqlite::Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT name FROM sqlite_master
         WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
    )?;
    let names = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(names)
}

/// Şema tanımları (`sqlite_master`): tür, ad ve boşlukları sadeleştirilmiş SQL.
pub fn schema_objects(conn: &Connection) -> rusqlite::Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT type, name, COALESCE(sql, '') FROM sqlite_master
         WHERE name NOT LIKE 'sqlite_%' ORDER BY type, name",
    )?;
    let rows = stmt
        .query_map([], |r| {
            let sql: String = r.get(2)?;
            let sql = sql.split_whitespace().collect::<Vec<_>>().join(" ");
            Ok(format!(
                "{} {} {}",
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                sql
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Bir tablonun satır satır dökümü.
pub fn table_dump(conn: &Connection, table: &str) -> rusqlite::Result<Vec<String>> {
    // Tablo adı `sqlite_master`'dan gelir; yine de yalnız güvenli adlar kabul edilir.
    if !table.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(rusqlite::Error::InvalidParameterName(table.to_owned()));
    }
    let mut stmt = conn.prepare(&format!("SELECT * FROM \"{table}\" ORDER BY rowid"))?;
    let columns: Vec<String> = stmt.column_names().map(str::to_string).collect();
    let mut lines = vec![format!("# {table} ({})", columns.join(","))];
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let mut cells = Vec::with_capacity(columns.len());
        for i in 0..columns.len() {
            cells.push(match row.get_ref(i)? {
                ValueRef::Null => "NULL".to_string(),
                ValueRef::Integer(n) => format!("i:{n}"),
                ValueRef::Real(f) => format!("r:{f:?}"),
                ValueRef::Text(t) => format!("t:{:?}", String::from_utf8_lossy(t)),
                ValueRef::Blob(b) => format!("b:{b:?}"),
            });
        }
        lines.push(cells.join("|"));
    }
    Ok(lines)
}

/// `exclude` dışındaki bütün kullanıcı tablolarının dökümü.
pub fn content_dump(conn: &Connection, exclude: &[&str]) -> rusqlite::Result<Vec<String>> {
    let mut lines = Vec::new();
    for table in table_names(conn)? {
        if exclude.contains(&table.as_str()) {
            continue;
        }
        lines.extend(table_dump(conn, &table)?);
    }
    Ok(lines)
}

/// [`content_dump`]'ın 16 haneli onaltılık karması.
pub fn content_hash(conn: &Connection, exclude: &[&str]) -> rusqlite::Result<String> {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for line in content_dump(conn, exclude)? {
        fnv1a(&mut hash, line.as_bytes());
        fnv1a(&mut hash, b"\n");
    }
    Ok(format!("{hash:016x}"))
}

/// `PRAGMA integrity_check`; `Ok(true)`: veritabanı sağlam.
pub fn integrity_ok(conn: &Connection) -> rusqlite::Result<bool> {
    let result: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    Ok(result == "ok")
}

/// Dosyanın ham baytlarının FNV-1a karması (dosyanın hiç değişmediğini göstermek için).
pub fn file_hash(path: &std::path::Path) -> std::io::Result<String> {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    fnv1a(&mut hash, &std::fs::read(path)?);
    Ok(format!("{hash:016x}"))
}
