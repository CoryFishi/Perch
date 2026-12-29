//! Read-only discovery for T3 Desktop's connection-runtime cache. This is a
//! display source, never an address book for opening remote network sessions.
//! Only two object stores are useful here. No database locks or writes.
use super::{DesktopProject, DesktopThread, Environment};
use leveldb_core::Record;
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const MIB: usize = 1024 * 1024;
const STRING_LIMIT: usize = 2 * MIB;

pub(super) fn machines(base: &Path, local: &str) -> Vec<Environment> {
    // This file is just a presence check for the desktop profile. Its contents
    // are private to T3. A second check binds the cache to the server's UUID.
    if !base.join("userdata/connection-catalog.json").is_file()
        || uuid::Uuid::try_parse(local).is_err()
    {
        return Vec::new();
    }
    std::env::var_os("APPDATA")
        .and_then(|root| {
            let path =
                PathBuf::from(root).join("t3code-v2/IndexedDB/t3code_app_0.indexeddb.leveldb");
            load(&path, local)
        })
        .unwrap_or_default()
}

fn load(dir: &Path, local: &str) -> Option<Vec<Environment>> {
    // Bound the work, including when a compaction is in progress. Process one
    // file at a time on Perch's T3 worker and keep only candidate records.
    let mut budget = 64 * MIB;
    let mut rows = Vec::new();
    for file in fs::read_dir(dir).ok()? {
        let file = file.ok()?;
        let path = file.path();
        let parse = match path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
        {
            "ldb" | "sst" => leveldb_core::parse_table_bytes,
            "log" => leveldb_core::parse_log_bytes,
            _ => continue,
        };
        if !file.file_type().ok()?.is_file()
            || !path
                .file_stem()?
                .to_str()?
                .bytes()
                .all(|b| b.is_ascii_digit())
        {
            continue;
        }
        let max = budget.min(16 * MIB);
        let mut buf = Vec::new();
        fs::File::open(&path)
            .ok()?
            .take((max + 1) as u64)
            .read_to_end(&mut buf)
            .ok()?;
        if buf.len() > max {
            return None;
        }
        budget -= buf.len();
        let records = parse(&buf, &path).ok()?;
        rows.extend(records.into_iter().filter(|r| {
            matches!(
                r.key.as_slice(),
                [0, 0, 0, 0, 201, ..] | [0, _, 0, 0, 50, _, 0] | [0, _, _, 1, 1, 36, ..]
            )
        }));
    }
    Some(read_records(rows, local))
}

// T3 uses string UUID primary keys. Chromium stores these UTF-16BE, with a
// single-byte database, store and index ID in the current small database.
fn primary(key: &[u8], database: u8, store: u8) -> Option<String> {
    let bytes = key.strip_prefix(&[0, database, store, 1, 1, 36])?;
    if bytes.len() != 72 {
        return None;
    }
    let id = utf16(bytes, u16::from_be_bytes)?;
    uuid::Uuid::try_parse(&id).ok()?;
    Some(id)
}

fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> Option<String> {
    let (pairs, tail) = bytes.as_chunks::<2>();
    if !tail.is_empty() {
        return None;
    }
    char::decode_utf16(pairs.iter().copied().map(unit))
        .collect::<Result<String, _>>()
        .ok()
}

fn varint(bytes: &mut &[u8]) -> Option<usize> {
    let mut n = 0u64;
    for shift in (0..63).step_by(7) {
        let (&b, rest) = bytes.split_first()?;
        *bytes = rest;
        n |= u64::from(b & 127) << shift;
        if b < 128 {
            return n.try_into().ok();
        }
    }
    None
}

fn decode_string(mut bytes: &[u8]) -> Option<String> {
    varint(&mut bytes)?; // IndexedDB record version
    let decompressed;
    let mut bytes = if let Some(raw) = bytes.strip_prefix(&[255, 17, 2]) {
        if snap::raw::decompress_len(raw).ok()? > STRING_LIMIT {
            return None;
        }
        decompressed = snap::raw::Decoder::new().decompress_vec(raw).ok()?;
        decompressed.as_slice()
    } else {
        bytes
    };
    // Blink envelope with a trailer offset and size, then V8's string tag.
    // External blob references and non-string values are deliberately ignored.
    if bytes.len() > STRING_LIMIT || !bytes.starts_with(&[255, 21, 254]) {
        return None;
    }
    bytes = bytes.get(15..)?.strip_prefix(&[255, 16])?;
    bytes = bytes.strip_prefix(&[0]).unwrap_or(bytes);
    let (&kind, mut rest) = bytes.split_first()?;
    let size = varint(&mut rest)?;
    if rest.len() != size {
        return None;
    }
    match kind {
        b'"' => Some(rest.iter().copied().map(char::from).collect()),
        b'c' => utf16(rest, u16::from_le_bytes),
        b'S' => String::from_utf8(rest.to_vec()).ok(),
        _ => None,
    }
}

fn read_records(records: impl IntoIterator<Item = Record>, local: &str) -> Vec<Environment> {
    let mut latest = BTreeMap::new();
    for r in records {
        if latest
            .get(&r.key)
            .is_none_or(|prev: &Record| r.seq > prev.seq)
        {
            latest.insert(r.key.clone(), r);
        }
    }
    latest.retain(|_, r| !r.deleted);
    let mut name = vec![0, 0, 0, 0, 201];
    for part in ["t3code_app_0@1", "t3code:connection-runtime"] {
        name.push(part.len() as u8);
        name.extend(part.encode_utf16().flat_map(u16::to_be_bytes));
    }
    let Some(&[db]) = latest.get(&name).map(|r| r.value.as_slice()) else {
        return vec![];
    };
    let store = |name: &str| {
        latest.values().find_map(|r| match r.key.as_slice() {
            [0, d, 0, 0, 50, s, 0]
                if *d == db && utf16(&r.value, u16::from_be_bytes).as_deref() == Some(name) =>
            {
                Some(*s)
            }
            _ => None,
        })
    };
    let Some(config) = store("server-config") else {
        return vec![];
    };
    let shell = store("shell");
    let rows = latest
        .values()
        .filter_map(|r| Some((primary(&r.key, db, config)?, r)));
    if !rows.clone().any(|(id, _)| id == local) {
        return vec![];
    }
    let mut machines = Vec::new();
    for (id, row) in rows {
        if id == local {
            continue;
        }
        let Some(doc) = decode_string(&row.value) else {
            continue;
        };
        let Ok(data) = serde_json::from_str::<serde_json::Value>(&doc) else {
            continue;
        };
        if data["schemaVersion"] != 1 || data["environmentId"] != id {
            continue;
        }
        let mut env = Environment::from_config(&data["config"]);
        if env.id == id && !env.label.is_empty() {
            if let Some(store) = shell {
                let mut key = vec![0, db, store, 1, 1, 36];
                key.extend(id.encode_utf16().flat_map(u16::to_be_bytes));
                env.projects = latest
                    .get(&key)
                    .and_then(|r| projects(&r.value, &id))
                    .unwrap_or_default();
            }
            machines.push(env);
        }
    }
    machines.sort_by_cached_key(|e| e.label.to_lowercase());
    machines
}

// Decode only the sidebar fields needed for the list. T3 still opens and
// authorizes the thread. No message, remote path, or model enters a draft.
fn projects(bytes: &[u8], machine: &str) -> Option<Vec<DesktopProject>> {
    use serde::{Deserialize, de::IgnoredAny};

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Shell {
        schema_version: u32,
        environment_id: String,
        snapshot: Snapshot,
    }

    #[derive(Deserialize)]
    struct Snapshot {
        projects: Vec<serde_json::Value>,
        threads: Vec<Shortcut>,
    }

    #[derive(Deserialize, Default)]
    #[serde(default, rename_all = "camelCase")]
    struct Shortcut {
        id: String,
        project_id: String,
        title: Option<String>,
        updated_at: Option<String>,
        deleted_at: Option<IgnoredAny>,
        archived_at: Option<IgnoredAny>,
        lineage: serde_json::Value,
    }

    let raw = decode_string(bytes)?;
    let shell: Shell = serde_json::from_str(&raw).ok()?;
    if shell.schema_version != 4 || shell.environment_id != machine {
        return None;
    }
    let Snapshot {
        projects,
        mut threads,
    } = shell.snapshot;
    threads.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    let mut recent = std::collections::HashMap::<String, Vec<DesktopThread>>::new();
    for t in threads {
        if t.deleted_at.is_some()
            || t.archived_at.is_some()
            || t.lineage["relationshipToParent"] == "subagent"
            || t.lineage["sideChat"] == true
            || t.lineage["workflowStep"] == true
            || !super::transport::valid_thread_id(&t.id)
        {
            continue;
        }
        let title = t
            .title
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Untitled thread".into());
        recent
            .entry(t.project_id)
            .or_default()
            .push(DesktopThread { id: t.id, title });
    }
    let mut result = Vec::new();
    for p in projects {
        if !p["archivedAt"].is_null() || !p["deletedAt"].is_null() {
            continue;
        }
        let project = super::Project::parse(&p);
        if !super::transport::valid_id(&project.id) || project.title.trim().is_empty() {
            continue;
        }
        result.push(DesktopProject {
            threads: recent.remove(&project.id).unwrap_or_default(),
            id: project.id,
            title: if project.scratch {
                "Scratch".into()
            } else {
                project.title
            },
            icon: project.icon,
        });
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const LOCAL: &str = "aaaaaaaa-0000-4000-8000-000000000001";
    const LAB: &str = "bbbbbbbb-0000-4000-8000-000000000002";
    const OTHER: &str = "cccccccc-0000-4000-8000-000000000003";

    fn be(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_be_bytes).collect()
    }

    fn record(key: Vec<u8>, data: Vec<u8>, seq: u64) -> Record {
        Record {
            key,
            value: data,
            seq,
            deleted: false,
            origin_file: Default::default(),
        }
    }

    // Blink's SerializedScriptValue header, followed by a V8 string.
    fn encoded(data: &str, wide: bool, compress: bool) -> Vec<u8> {
        let mut bytes = vec![255, 21, 254];
        bytes.resize(15, 0);
        bytes.extend([255, 16]);
        let string = if wide {
            bytes.extend([0, b'c']);
            data.encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>()
        } else {
            bytes.push(b'"');
            data.as_bytes().to_vec()
        };
        let mut n = string.len();
        while n >= 128 {
            bytes.push((n as u8) | 128);
            n >>= 7;
        }
        bytes.push(n as u8);
        bytes.extend(string);
        let mut value = vec![0xc4, 0x01];
        if compress {
            value.extend([255, 17, 2]);
            value.extend(snap::raw::Encoder::new().compress_vec(&bytes).unwrap());
        } else {
            value.extend(bytes);
        }
        value
    }

    fn key(store: u8, id: &str) -> Vec<u8> {
        let mut raw = vec![0, 3, store, 1, 1, 36];
        raw.extend(be(id));
        raw
    }

    fn config(id: &str, name: &str, seq: u64) -> Record {
        let json = json!({"schemaVersion":1,"environmentId":id,"config":{
            "environment":{"environmentId":id,"label":"old","platform":{"machine":"laptop"}},
            "settings":{"environmentName":name}}});
        record(key(8, id), encoded(&json.to_string(), true, true), seq)
    }

    fn data() -> Vec<Record> {
        let mut db = vec![0, 0, 0, 0, 201, 14];
        db.extend(be("t3code_app_0@1"));
        db.push(25);
        db.extend(be("t3code:connection-runtime"));
        vec![
            record(db, vec![3], 1),
            record(vec![0, 3, 0, 0, 50, 8, 0], be("server-config"), 2),
            record(vec![0, 3, 0, 0, 50, 6, 0], be("shell"), 3),
            config(LOCAL, "Studio", 4),
            config(LAB, "Lab 🛠", 8),
            config(OTHER, "Workshop", 7),
            config(LAB, "Old", 6),
        ]
    }

    #[test]
    fn desktop_cache_merges_latest_named_machines_and_only_for_this_profile() {
        let rows = data();
        let machines = read_records(rows.clone(), LOCAL);
        assert_eq!(
            machines.iter().map(Environment::name).collect::<Vec<_>>(),
            ["Lab 🛠", "Workshop"]
        );
        assert_eq!(machines[0].machine, "laptop");
        assert!(read_records(rows.clone(), "not-the-desktop").is_empty());
        let mut deleted = config(LAB, "", 9);
        deleted.deleted = true;
        let mut records = vec![deleted];
        records.extend(rows);
        let machines = read_records(records, LOCAL);
        assert_eq!(
            machines.iter().map(Environment::name).collect::<Vec<_>>(),
            ["Workshop"]
        );
    }

    #[test]
    fn desktop_cache_keeps_project_icons_and_only_recent_openable_threads_on_the_right_pc() {
        let mut rows = data();
        let shell = json!({"schemaVersion":4,"environmentId":LAB,"snapshot":{
            "projects":[
                {"id":"atlas","title":"Atlas","projectIcon":{"kind":"emoji","emoji":"🌐"}},
                {"id":"scratch","title":"No project"},
                {"id":"archived","title":"Retired","archivedAt":"2026-10-12"}
            ],
            "threads":[
                {"projectId":"atlas","title":"First","id":"t1","updatedAt":"2026-01-01T00:00:00Z"},
                {"projectId":"atlas","title":"Newest","id":"t2","updatedAt":"2026-02-01T00:00:00Z"},
                {"projectId":"atlas","id":"t3","archivedAt":"2026-02-04"},
                {"projectId":"atlas","id":"t4","deletedAt":"2026-01-02"},
                {"projectId":"atlas","id":"t5","lineage":{"relationshipToParent":"subagent"}},
                {"projectId":"atlas","id":"t6?prompt=go"},
                {"projectId":"gone","id":"t7"}
            ]
        }});
        let value = encoded(&shell.to_string(), true, true);
        rows.push(record(key(6, LAB), value.clone(), 11));
        rows.push(record(key(6, OTHER), value, 12));
        let machines = read_records(rows, LOCAL);
        assert!(machines[1].projects.is_empty());
        let projects = &machines[0].projects;
        assert_eq!(projects.len(), 2);
        let atlas = projects.iter().find(|p| p.id == "atlas").unwrap();
        assert_eq!(atlas.icon, crate::t3::ProjectIcon::Emoji("🌐".into()));
        assert_eq!(
            atlas
                .threads
                .iter()
                .map(|t| t.id.as_str())
                .collect::<Vec<_>>(),
            ["t2", "t1"]
        );
        assert_eq!(atlas.threads[0].title, "Newest");
        assert!(
            projects
                .iter()
                .any(|p| p.title == "Scratch" && p.threads.is_empty())
        );
    }

    #[test]
    fn desktop_cache_rejects_foreign_stores_mismatched_ids_and_bad_values() {
        let mut rows = data();
        rows[4].key = key(10, LAB);
        rows[5].key = key(8, LAB);
        assert!(read_records(rows, LOCAL).is_empty());
        let mut rows = data();
        rows[0].key.pop();
        assert!(read_records(rows, LOCAL).is_empty());
        for compressed in [true, false] {
            let encoded = encoded("{}", false, compressed);
            for len in 0..encoded.len() {
                assert!(decode_string(&encoded[..len]).is_none());
            }
            assert_eq!(decode_string(&encoded).as_deref(), Some("{}"));
        }
        for invalid in [
            vec![1, 255, 17, 1, 18, 0],
            vec![255; 20],
            vec![1, 255, 17, 2, 0xff, 0xff, 0xff, 0xff, 0xf],
        ] {
            assert!(decode_string(&invalid).is_none());
        }
    }
}
