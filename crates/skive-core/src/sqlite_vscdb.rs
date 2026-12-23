//! Pure-Rust read-only SQLite3 (+ WAL) reader for VS Code / Electron `ItemTable` stores.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

const SQLITE_MAGIC: &[u8; 16] = b"SQLite format 3\0";
const WAL_MAGIC_LE: u32 = 0x377f_0682;
const WAL_MAGIC_BE: u32 = 0x377f_0683;

/// Reads selected string keys from a SQLite3 `ItemTable` (applying any committed WAL frames).
pub fn read_item_table_keys(
    db_path: &Path,
    keys: &[&str],
) -> Result<HashMap<String, String>, String> {
    if keys.is_empty() {
        return Ok(HashMap::new());
    }
    let db_bytes = fs::read(db_path).map_err(|e| format!("read sqlite db: {e}"))?;
    let mut wal_os = OsString::from(db_path.as_os_str());
    wal_os.push("-wal");
    let wal_path = PathBuf::from(wal_os);
    let wal_bytes = fs::read(&wal_path).ok();
    parse_item_table_keys(&db_bytes, wal_bytes.as_deref(), keys)
}

/// Parses selected string keys directly from raw SQLite3 database bytes and optional WAL bytes.
pub fn parse_item_table_keys(
    db: &[u8],
    wal: Option<&[u8]>,
    keys: &[&str],
) -> Result<HashMap<String, String>, String> {
    if keys.is_empty() {
        return Ok(HashMap::new());
    }
    if db.len() < 100 || &db[0..16] != SQLITE_MAGIC {
        return Err("Invalid SQLite3 header".to_string());
    }
    let raw_ps = u16::from_be_bytes([db[16], db[17]]) as usize;
    let page_size = if raw_ps == 1 { 65536 } else { raw_ps };
    if !(512..=65536).contains(&page_size) || !page_size.is_power_of_two() {
        return Err(format!("Unsupported SQLite page size: {page_size}"));
    }
    let reserved = db[20] as usize;
    let usable_size = page_size
        .checked_sub(reserved)
        .ok_or_else(|| "Invalid SQLite reserved byte count".to_string())?;
    if usable_size < 480 {
        return Err(format!("Unsupported SQLite usable page size: {usable_size}"));
    }

    let wal_pages = wal
        .map(|w| parse_wal_overlay(w, page_size))
        .unwrap_or_default();

    let pager = SqlitePager {
        db,
        wal_pages,
        page_size,
        usable_size,
    };

    let item_table_root =
        find_item_table_root(&pager).ok_or_else(|| "ItemTable not found in schema".to_string())?;
    let wanted: HashSet<&str> = keys.iter().copied().collect();

    let mut out = HashMap::new();
    let mut visited = HashSet::new();
    collect_item_table_rows(&pager, item_table_root, &wanted, &mut visited, &mut out);
    Ok(out)
}

struct SqlitePager<'a> {
    db: &'a [u8],
    wal_pages: HashMap<u32, &'a [u8]>,
    page_size: usize,
    usable_size: usize,
}

impl<'a> SqlitePager<'a> {
    fn page(&self, pgno: u32) -> Option<&'a [u8]> {
        if pgno == 0 {
            return None;
        }
        if let Some(p) = self.wal_pages.get(&pgno) {
            return Some(p);
        }
        let idx = (pgno as usize).checked_sub(1)?;
        let start = idx.checked_mul(self.page_size)?;
        let end = start.checked_add(self.page_size)?;
        self.db.get(start..end)
    }
}

fn parse_wal_overlay(wal: &[u8], page_size: usize) -> HashMap<u32, &[u8]> {
    let mut committed = HashMap::new();
    if wal.len() < 32 {
        return committed;
    }
    let magic = u32::from_be_bytes([wal[0], wal[1], wal[2], wal[3]]);
    if magic != WAL_MAGIC_LE && magic != WAL_MAGIC_BE {
        return committed;
    }
    let wal_ps = u32::from_be_bytes([wal[8], wal[9], wal[10], wal[11]]) as usize;
    if wal_ps != page_size {
        return committed;
    }
    let salt = &wal[16..24];
    let frame_size = match 24usize.checked_add(page_size) {
        Some(n) => n,
        None => return committed,
    };
    let mut pending: Vec<(u32, &[u8])> = Vec::new();
    let mut offset = 32usize;

    while let Some(end) = offset.checked_add(frame_size) {
        if end > wal.len() {
            break;
        }
        let frame = &wal[offset..end];
        if &frame[8..16] != salt {
            break;
        }
        let pgno = u32::from_be_bytes([frame[0], frame[1], frame[2], frame[3]]);
        let commit_pages = u32::from_be_bytes([frame[4], frame[5], frame[6], frame[7]]);
        if pgno > 0 {
            pending.push((pgno, &frame[24..24 + page_size]));
        }
        if commit_pages > 0 {
            for (p, data) in pending.drain(..) {
                committed.insert(p, data);
            }
        }
        offset = end;
    }
    committed
}

fn find_item_table_root(pager: &SqlitePager<'_>) -> Option<u32> {
    let mut visited = HashSet::new();
    find_item_table_root_in_page(pager, 1, &mut visited)
}

fn find_item_table_root_in_page(
    pager: &SqlitePager<'_>,
    pgno: u32,
    visited: &mut HashSet<u32>,
) -> Option<u32> {
    if !visited.insert(pgno) || visited.len() > 10_000 {
        return None;
    }
    let page = pager.page(pgno)?;
    let hdr = if pgno == 1 { 100 } else { 0 };
    let page_type = *page.get(hdr)?;
    let cell_count = u16::from_be_bytes([*page.get(hdr + 3)?, *page.get(hdr + 4)?]) as usize;

    match page_type {
        0x05 => {
            let ptr_base = hdr + 12;
            for i in 0..cell_count {
                let ptr_off = ptr_base + i * 2;
                let cell_off =
                    u16::from_be_bytes([*page.get(ptr_off)?, *page.get(ptr_off + 1)?]) as usize;
                let left_child = u32::from_be_bytes([
                    *page.get(cell_off)?,
                    *page.get(cell_off + 1)?,
                    *page.get(cell_off + 2)?,
                    *page.get(cell_off + 3)?,
                ]);
                if let Some(found) = find_item_table_root_in_page(pager, left_child, visited) {
                    return Some(found);
                }
            }
            let right_child = u32::from_be_bytes([
                *page.get(hdr + 8)?,
                *page.get(hdr + 9)?,
                *page.get(hdr + 10)?,
                *page.get(hdr + 11)?,
            ]);
            find_item_table_root_in_page(pager, right_child, visited)
        }
        0x0D => {
            let ptr_base = hdr + 8;
            for i in 0..cell_count {
                let ptr_off = ptr_base + i * 2;
                let cell_off =
                    u16::from_be_bytes([*page.get(ptr_off)?, *page.get(ptr_off + 1)?]) as usize;
                let Some(payload) = read_leaf_cell_payload(pager, page, cell_off) else {
                    continue;
                };
                if let Some(cols) = decode_record_columns(&payload, 4) {
                    let obj_type = cols.first().and_then(|c| c.as_text());
                    let obj_name = cols.get(1).and_then(|c| c.as_text());
                    let root_pg = cols.get(3).and_then(|c| c.as_int());
                    if obj_type.as_deref() == Some("table")
                        && obj_name
                            .as_deref()
                            .map(|n| n.eq_ignore_ascii_case("ItemTable"))
                            .unwrap_or(false)
                    {
                        if let Some(r) = root_pg.filter(|&r| r > 0) {
                            return Some(r as u32);
                        }
                    }
                }
            }
            None
        }
        _ => None,
    }
}

fn collect_item_table_rows(
    pager: &SqlitePager<'_>,
    pgno: u32,
    wanted: &HashSet<&str>,
    visited: &mut HashSet<u32>,
    out: &mut HashMap<String, String>,
) {
    if out.len() == wanted.len() || !visited.insert(pgno) || visited.len() > 20_000 {
        return;
    }
    let Some(page) = pager.page(pgno) else {
        return;
    };
    let hdr = if pgno == 1 { 100 } else { 0 };
    let Some(&page_type) = page.get(hdr) else {
        return;
    };
    let (Some(&c_hi), Some(&c_lo)) = (page.get(hdr + 3), page.get(hdr + 4)) else {
        return;
    };
    let cell_count = u16::from_be_bytes([c_hi, c_lo]) as usize;

    match page_type {
        0x05 => {
            let ptr_base = hdr + 12;
            for i in 0..cell_count {
                let ptr_off = ptr_base + i * 2;
                let (Some(&hi), Some(&lo)) = (page.get(ptr_off), page.get(ptr_off + 1)) else {
                    break;
                };
                let cell_off = u16::from_be_bytes([hi, lo]) as usize;
                let Some(child_end) = cell_off.checked_add(4) else {
                    continue;
                };
                let Some(child_slice) = page.get(cell_off..child_end) else {
                    continue;
                };
                let left_child = u32::from_be_bytes([
                    child_slice[0],
                    child_slice[1],
                    child_slice[2],
                    child_slice[3],
                ]);
                collect_item_table_rows(pager, left_child, wanted, visited, out);
                if out.len() == wanted.len() {
                    return;
                }
            }
            if let Some(rc) = page.get(hdr + 8..hdr + 12) {
                let right_child = u32::from_be_bytes([rc[0], rc[1], rc[2], rc[3]]);
                collect_item_table_rows(pager, right_child, wanted, visited, out);
            }
        }
        0x0D => {
            let ptr_base = hdr + 8;
            for i in 0..cell_count {
                let ptr_off = ptr_base + i * 2;
                let (Some(&hi), Some(&lo)) = (page.get(ptr_off), page.get(ptr_off + 1)) else {
                    break;
                };
                let cell_off = u16::from_be_bytes([hi, lo]) as usize;
                let Some(payload) = read_leaf_cell_payload(pager, page, cell_off) else {
                    continue;
                };
                let Some(cols) = decode_record_columns(&payload, 2) else {
                    continue;
                };
                let Some(key) = cols.first().and_then(|c| c.as_text()) else {
                    continue;
                };
                if wanted.contains(key.as_str()) {
                    if let Some(val) = cols.get(1).and_then(|c| c.as_text()) {
                        out.insert(key, val);
                        if out.len() == wanted.len() {
                            return;
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

fn read_leaf_cell_payload(
    pager: &SqlitePager<'_>,
    page: &[u8],
    cell_off: usize,
) -> Option<Vec<u8>> {
    let mut pos = cell_off;
    let payload_len = read_varint(page, &mut pos)? as usize;
    let _rowid = read_varint(page, &mut pos)?;
    if payload_len > 1_048_576 {
        return None;
    }

    let u = pager.usable_size;
    let x = u.checked_sub(35)?;
    if payload_len <= x {
        let end = pos.checked_add(payload_len)?;
        return Some(page.get(pos..end)?.to_vec());
    }

    let u_minus_12 = u.checked_sub(12)?;
    let u_minus_4 = u.checked_sub(4)?;
    if u_minus_4 == 0 {
        return None;
    }
    let m = (u_minus_12 * 32 / 255).saturating_sub(23);
    let k = m + (payload_len.checked_sub(m)? % u_minus_4);
    let inline_len = if k <= x { k } else { m };
    let inline_end = pos.checked_add(inline_len)?;
    let ov_end = inline_end.checked_add(4)?;

    let mut buf = Vec::with_capacity(payload_len);
    buf.extend_from_slice(page.get(pos..inline_end)?);
    let ov_slice = page.get(inline_end..ov_end)?;
    let mut ov_pgno = u32::from_be_bytes([ov_slice[0], ov_slice[1], ov_slice[2], ov_slice[3]]);
    let mut visited_ov = HashSet::new();

    while buf.len() < payload_len && ov_pgno != 0 {
        if !visited_ov.insert(ov_pgno) || visited_ov.len() > 512 {
            return None;
        }
        let ov_page = pager.page(ov_pgno)?;
        let next = u32::from_be_bytes([
            *ov_page.first()?,
            *ov_page.get(1)?,
            *ov_page.get(2)?,
            *ov_page.get(3)?,
        ]);
        let chunk_max = u_minus_4.min(payload_len - buf.len());
        let chunk_end = 4usize.checked_add(chunk_max)?;
        buf.extend_from_slice(ov_page.get(4..chunk_end)?);
        ov_pgno = next;
    }

    if buf.len() == payload_len {
        Some(buf)
    } else {
        None
    }
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Option<u64> {
    let mut val: u64 = 0;
    for i in 0..9 {
        let b = *buf.get(*pos)?;
        *pos += 1;
        if i == 8 {
            val = (val << 8) | (b as u64);
            return Some(val);
        }
        val = (val << 7) | ((b & 0x7f) as u64);
        if b & 0x80 == 0 {
            return Some(val);
        }
    }
    Some(val)
}

enum SqliteVal<'a> {
    Null,
    Int(i64),
    Bytes(&'a [u8]),
}

impl<'a> SqliteVal<'a> {
    fn as_text(&self) -> Option<String> {
        match self {
            SqliteVal::Bytes(b) => Some(String::from_utf8_lossy(b).into_owned()),
            _ => None,
        }
    }

    fn as_int(&self) -> Option<i64> {
        match self {
            SqliteVal::Int(n) => Some(*n),
            _ => None,
        }
    }
}

fn decode_record_columns<'a>(payload: &'a [u8], max_cols: usize) -> Option<Vec<SqliteVal<'a>>> {
    let mut hdr_pos = 0;
    let hdr_size = read_varint(payload, &mut hdr_pos)? as usize;
    if hdr_size < hdr_pos || hdr_size > payload.len() {
        return None;
    }

    let mut serial_types = Vec::new();
    while hdr_pos < hdr_size && serial_types.len() < max_cols {
        serial_types.push(read_varint(payload, &mut hdr_pos)?);
    }

    let mut data_pos = hdr_size;
    let mut out = Vec::with_capacity(serial_types.len());
    for st in serial_types {
        match st {
            0 => out.push(SqliteVal::Null),
            1 => {
                let b = *payload.get(data_pos)? as i8;
                data_pos += 1;
                out.push(SqliteVal::Int(b as i64));
            }
            2 => {
                let s = payload.get(data_pos..data_pos.checked_add(2)?)?;
                data_pos += 2;
                out.push(SqliteVal::Int(i16::from_be_bytes([s[0], s[1]]) as i64));
            }
            3 => {
                let s = payload.get(data_pos..data_pos.checked_add(3)?)?;
                data_pos += 3;
                let sign = if s[0] & 0x80 != 0 { 0xff } else { 0x00 };
                out.push(SqliteVal::Int(
                    i32::from_be_bytes([sign, s[0], s[1], s[2]]) as i64
                ));
            }
            4 => {
                let s = payload.get(data_pos..data_pos.checked_add(4)?)?;
                data_pos += 4;
                out.push(SqliteVal::Int(
                    i32::from_be_bytes([s[0], s[1], s[2], s[3]]) as i64
                ));
            }
            5 => {
                let s = payload.get(data_pos..data_pos.checked_add(6)?)?;
                data_pos += 6;
                let sign = if s[0] & 0x80 != 0 { 0xff } else { 0x00 };
                out.push(SqliteVal::Int(i64::from_be_bytes([
                    sign, sign, s[0], s[1], s[2], s[3], s[4], s[5],
                ])));
            }
            6 => {
                let s = payload.get(data_pos..data_pos.checked_add(8)?)?;
                data_pos += 8;
                out.push(SqliteVal::Int(i64::from_be_bytes([
                    s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
                ])));
            }
            7 => {
                data_pos = data_pos.checked_add(8)?;
                out.push(SqliteVal::Null);
            }
            8 => out.push(SqliteVal::Int(0)),
            9 => out.push(SqliteVal::Int(1)),
            n if n >= 12 => {
                let len = ((n - 12) / 2) as usize;
                let end = data_pos.checked_add(len)?;
                let bytes = payload.get(data_pos..end)?;
                data_pos = end;
                out.push(SqliteVal::Bytes(bytes));
            }
            _ => return None,
        }
    }
    Some(out)
}

#[cfg(test)]
pub(crate) mod test_helpers {
    use super::SQLITE_MAGIC;

    fn encode_varint(mut v: u64) -> Vec<u8> {
        if v == 0 {
            return vec![0];
        }
        let mut chunks = Vec::new();
        chunks.push((v & 0x7f) as u8);
        v >>= 7;
        while v > 0 {
            chunks.push(((v & 0x7f) as u8) | 0x80);
            v >>= 7;
        }
        chunks.reverse();
        chunks
    }

    pub enum FixtureCol<'a> {
        Text(&'a str),
        Int8(i8),
    }

    fn build_record(cols: &[FixtureCol<'_>]) -> Vec<u8> {
        let mut hdr = Vec::new();
        let mut body = Vec::new();
        for col in cols {
            match col {
                FixtureCol::Text(s) => {
                    let st = (s.len() as u64) * 2 + 13;
                    hdr.extend(encode_varint(st));
                    body.extend_from_slice(s.as_bytes());
                }
                FixtureCol::Int8(n) => {
                    hdr.extend(encode_varint(1));
                    body.push(*n as u8);
                }
            }
        }
        let mut hdr_len = hdr.len() + 1;
        while encode_varint(hdr_len as u64).len() + hdr.len() != hdr_len {
            hdr_len = encode_varint(hdr_len as u64).len() + hdr.len();
        }
        let mut rec = encode_varint(hdr_len as u64);
        rec.extend(hdr);
        rec.extend(body);
        rec
    }

    pub fn write_leaf_page(page: &mut [u8], hdr_off: usize, rows: &[(u64, Vec<u8>)]) {
        page.fill(0);
        let mut content_pos = page.len();
        let mut ptrs = Vec::with_capacity(rows.len());
        for (rowid, rec) in rows {
            let mut cell = encode_varint(rec.len() as u64);
            cell.extend(encode_varint(*rowid));
            cell.extend_from_slice(rec);
            content_pos -= cell.len();
            page[content_pos..content_pos + cell.len()].copy_from_slice(&cell);
            ptrs.push(content_pos as u16);
        }
        page[hdr_off] = 0x0D;
        let count_bytes = (rows.len() as u16).to_be_bytes();
        page[hdr_off + 3] = count_bytes[0];
        page[hdr_off + 4] = count_bytes[1];
        let start_bytes = (content_pos as u16).to_be_bytes();
        page[hdr_off + 5] = start_bytes[0];
        page[hdr_off + 6] = start_bytes[1];
        for (i, ptr) in ptrs.iter().enumerate() {
            let b = ptr.to_be_bytes();
            page[hdr_off + 8 + i * 2] = b[0];
            page[hdr_off + 8 + i * 2 + 1] = b[1];
        }
    }

    pub fn build_item_page(rows: &[(&str, &str)], page_size: usize) -> Vec<u8> {
        let mut page = vec![0u8; page_size];
        let item_rows: Vec<(u64, Vec<u8>)> = rows
            .iter()
            .enumerate()
            .map(|(idx, (k, v))| {
                (
                    (idx + 1) as u64,
                    build_record(&[FixtureCol::Text(k), FixtureCol::Text(v)]),
                )
            })
            .collect();
        write_leaf_page(&mut page, 0, &item_rows);
        page
    }

    pub fn build_synthetic_vscdb(rows: &[(&str, &str)]) -> Vec<u8> {
        let page_size = 4096usize;
        let mut db = vec![0u8; page_size * 2];
        let schema_rec = build_record(&[
            FixtureCol::Text("table"),
            FixtureCol::Text("ItemTable"),
            FixtureCol::Text("ItemTable"),
            FixtureCol::Int8(2),
            FixtureCol::Text("CREATE TABLE ItemTable (key TEXT, value BLOB)"),
        ]);
        write_leaf_page(&mut db[0..page_size], 100, &[(1, schema_rec)]);
        db[0..16].copy_from_slice(SQLITE_MAGIC);
        let ps = (page_size as u16).to_be_bytes();
        db[16] = ps[0];
        db[17] = ps[1];
        db[21] = 64;
        db[22] = 32;
        db[23] = 32;

        let item_page = build_item_page(rows, page_size);
        db[page_size..page_size * 2].copy_from_slice(&item_page);
        db
    }

    pub fn build_wal(page_size: usize, frames: &[(u32, u32, Vec<u8>)]) -> Vec<u8> {
        let salt = [0x11u8, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88];
        let mut wal = Vec::with_capacity(32 + frames.len() * (24 + page_size));
        wal.extend_from_slice(&super::WAL_MAGIC_LE.to_be_bytes());
        wal.extend_from_slice(&3007000u32.to_be_bytes());
        wal.extend_from_slice(&(page_size as u32).to_be_bytes());
        wal.extend_from_slice(&0u32.to_be_bytes());
        wal.extend_from_slice(&salt);
        wal.extend_from_slice(&[0u8; 8]);
        for (pgno, commit_pages, page) in frames {
            wal.extend_from_slice(&pgno.to_be_bytes());
            wal.extend_from_slice(&commit_pages.to_be_bytes());
            wal.extend_from_slice(&salt);
            wal.extend_from_slice(&[0u8; 8]);
            wal.extend_from_slice(page);
        }
        wal
    }
}

#[cfg(test)]
mod tests {
    use super::test_helpers::{build_item_page, build_synthetic_vscdb, build_wal};
    use super::*;

    #[test]
    fn reads_keys_and_applies_only_committed_wal_frames() {
        let db = build_synthetic_vscdb(&[("k1", "old-val"), ("k2", "keep-val")]);
        let committed_page = build_item_page(&[("k1", "new-wal-val"), ("k2", "keep-val")], 4096);
        let uncommitted_page =
            build_item_page(&[("k1", "should-not-appear"), ("k2", "bad")], 4096);
        let wal = build_wal(
            4096,
            &[(2, 2, committed_page), (2, 0, uncommitted_page)],
        );

        let parsed = parse_item_table_keys(&db, Some(&wal), &["k1", "k2", "missing"]).unwrap();
        assert_eq!(parsed.get("k1").map(String::as_str), Some("new-wal-val"));
        assert_eq!(parsed.get("k2").map(String::as_str), Some("keep-val"));
        assert!(!parsed.contains_key("missing"));

        let dir = std::env::temp_dir().join(format!("skive_vscdb_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("state.vscdb");
        let wal_path = dir.join("state.vscdb-wal");
        fs::write(&db_path, &db).unwrap();
        fs::write(&wal_path, &wal).unwrap();

        let from_disk = read_item_table_keys(&db_path, &["k1"]).unwrap();
        assert_eq!(from_disk.get("k1").map(String::as_str), Some("new-wal-val"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_invalid_sqlite_header() {
        let err = parse_item_table_keys(b"not a sqlite file", None, &["k1"]).unwrap_err();
        assert!(err.contains("Invalid SQLite3"));
    }
}
