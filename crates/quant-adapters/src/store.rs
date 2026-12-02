use anyhow::{bail, Context, Result};
use parquet::{
    data_type::{ByteArray, ByteArrayType, Int64Type},
    file::{
        properties::WriterProperties,
        reader::{FileReader, SerializedFileReader},
        writer::SerializedFileWriter,
    },
    record::RowAccessor,
    schema::parser::parse_message_type,
};
use quant_core::{
    data::{Bar, DatasetInput, DatasetManifest},
    identity::{canonical, digest, identity, valid_digest},
    ledger::parse_micros,
};
use serde::de::{DeserializeOwned, MapAccess, SeqAccess, Visitor};
use serde_json::Value;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
const MAX_BYTES: u64 = 256 * 1024 * 1024;
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
pub fn unique() -> String {
    format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )
}
pub fn json<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    if bytes.len() as u64 > MAX_BYTES {
        bail!("input exceeds 256 MiB")
    }
    struct Strict;
    impl<'de> serde::Deserialize<'de> for StrictValue {
        fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
            d.deserialize_any(Strict)
        }
    }
    struct StrictValue(Value);
    impl<'de> Visitor<'de> for Strict {
        type Value = StrictValue;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("strict JSON")
        }
        fn visit_map<M: MapAccess<'de>>(
            self,
            mut m: M,
        ) -> std::result::Result<Self::Value, M::Error> {
            let mut out = serde_json::Map::new();
            while let Some(k) = m.next_key::<String>()? {
                if out.contains_key(&k) {
                    return Err(serde::de::Error::custom("duplicate JSON object key"));
                }
                let v = m.next_value::<StrictValue>()?;
                out.insert(k, v.0);
            }
            Ok(StrictValue(Value::Object(out)))
        }
        fn visit_seq<S: SeqAccess<'de>>(
            self,
            mut s: S,
        ) -> std::result::Result<Self::Value, S::Error> {
            let mut out = vec![];
            while let Some(v) = s.next_element::<StrictValue>()? {
                out.push(v.0)
            }
            Ok(StrictValue(Value::Array(out)))
        }
        fn visit_bool<E: serde::de::Error>(self, v: bool) -> std::result::Result<Self::Value, E> {
            Ok(StrictValue(Value::Bool(v)))
        }
        fn visit_i64<E: serde::de::Error>(self, v: i64) -> std::result::Result<Self::Value, E> {
            Ok(StrictValue(v.into()))
        }
        fn visit_u64<E: serde::de::Error>(self, v: u64) -> std::result::Result<Self::Value, E> {
            Ok(StrictValue(v.into()))
        }
        fn visit_f64<E: serde::de::Error>(self, v: f64) -> std::result::Result<Self::Value, E> {
            Ok(StrictValue(Value::Number(
                serde_json::Number::from_f64(v).ok_or_else(|| E::custom("nonfinite JSON"))?,
            )))
        }
        fn visit_str<E: serde::de::Error>(self, v: &str) -> std::result::Result<Self::Value, E> {
            Ok(StrictValue(v.into()))
        }
        fn visit_string<E: serde::de::Error>(
            self,
            v: String,
        ) -> std::result::Result<Self::Value, E> {
            Ok(StrictValue(v.into()))
        }
        fn visit_none<E: serde::de::Error>(self) -> std::result::Result<Self::Value, E> {
            Ok(StrictValue(Value::Null))
        }
        fn visit_unit<E: serde::de::Error>(self) -> std::result::Result<Self::Value, E> {
            Ok(StrictValue(Value::Null))
        }
    }
    let StrictValue(v) = serde_json::from_slice(bytes)?;
    Ok(serde_json::from_value(v)?)
}
pub fn read_bounded(path: &Path) -> Result<Vec<u8>> {
    read_bounded_limit(path, MAX_BYTES)
}
pub fn read_bounded_limit(path: &Path, maximum: u64) -> Result<Vec<u8>> {
    if maximum == 0 || maximum > MAX_BYTES {
        bail!("invalid regular-file read bound");
    }
    let mut f = OpenOptions::new()
        .read(true)
        .custom_flags(0o400000 | 0o4000) // O_NOFOLLOW | O_NONBLOCK before fstat
        .open(path)?;
    let meta = f.metadata()?;
    if !meta.is_file() || meta.len() > maximum {
        bail!("not a bounded regular file")
    };
    let mut b = Vec::new();
    std::io::Read::by_ref(&mut f)
        .take(maximum + 1)
        .read_to_end(&mut b)?;
    if b.len() as u64 > maximum {
        bail!("input exceeds size bound")
    }
    Ok(b)
}
#[derive(Clone)]
pub struct Store {
    pub root: PathBuf,
}
impl Store {
    pub fn open_readonly(root: &Path) -> Result<Self> {
        let meta = fs::symlink_metadata(root)?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            bail!("read-only store root must be a real directory");
        }
        if read_bounded(&root.join("FORMAT"))? != b"kerrco-state/1\n" {
            bail!("unrecognized read-only store format");
        }
        for kind in ["objects", "datasets", "results", "reports"] {
            let meta = fs::symlink_metadata(root.join(kind))?;
            if meta.file_type().is_symlink() || !meta.is_dir() {
                bail!("read-only store namespace must be a real directory");
            }
        }
        Ok(Self {
            root: root.canonicalize()?,
        })
    }
    pub fn open(root: &Path) -> Result<Self> {
        if let Ok(m) = fs::symlink_metadata(root) {
            if !m.is_dir() || m.file_type().is_symlink() {
                bail!("state path must be a real directory")
            }
        }
        fs::create_dir_all(root)?;
        fs::set_permissions(root, fs::Permissions::from_mode(0o700))?;
        let marker = root.join("FORMAT");
        if !marker.exists() {
            if fs::read_dir(root)?.next().is_some() {
                bail!("refusing unrecognized nonempty state directory")
            }
            fs::write(&marker, b"kerrco-state/1\n")?;
        }
        if read_bounded(&marker)? != b"kerrco-state/1\n" {
            bail!("wrong state identity")
        }
        for d in ["objects", "datasets", "results", "reports"] {
            let p = root.join(d);
            fs::create_dir_all(&p)?;
            if fs::symlink_metadata(&p)?.file_type().is_symlink() {
                bail!("state subdirectory symlink denied")
            }
        }
        Ok(Self {
            root: root.canonicalize()?,
        })
    }
    fn lock(&self) -> Result<File> {
        let f = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(0o400000)
            .open(self.root.join("LOCK"))?;
        f.lock()?;
        Ok(f)
    }
    pub fn publish(&self, bytes: &[u8]) -> Result<String> {
        if bytes.len() as u64 > MAX_BYTES {
            bail!("object exceeds size bound")
        }
        let id = digest(bytes);
        let dest = self.root.join("objects").join(&id);
        let _lock = self.lock()?;
        if dest.exists() {
            if read_bounded(&dest)? != bytes {
                bail!("existing content-addressed object corrupted")
            }
            return Ok(id);
        }
        let temp = self
            .root
            .join("objects")
            .join(format!(".stage-{}", unique()));
        let result = (|| {
            let mut f = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&temp)?;
            f.write_all(bytes)?;
            f.sync_all()?;
            fs::hard_link(&temp, &dest)?;
            File::open(self.root.join("objects"))?.sync_all()?;
            Ok::<_, anyhow::Error>(())
        })();
        let _ = fs::remove_file(&temp);
        result?;
        Ok(id)
    }
    pub fn object(&self, id: &str) -> Result<Vec<u8>> {
        self.object_with_limit(id, MAX_BYTES as usize)
    }
    pub fn object_with_limit(&self, id: &str, maximum: usize) -> Result<Vec<u8>> {
        if !valid_digest(id) {
            bail!("invalid object digest")
        }
        if maximum == 0 || maximum as u64 > MAX_BYTES {
            bail!("invalid bounded object limit");
        }
        let mut file = OpenOptions::new()
            .read(true)
            .custom_flags(0o400000 | 0o4000)
            .open(self.root.join("objects").join(id))?;
        let meta = file.metadata()?;
        if !meta.is_file() || meta.len() > maximum as u64 {
            bail!("object exceeds frozen regular-file bound");
        }
        let mut b = Vec::new();
        Read::by_ref(&mut file)
            .take(maximum as u64 + 1)
            .read_to_end(&mut b)?;
        if b.len() > maximum {
            bail!("object exceeds frozen byte bound");
        }
        if digest(&b) != id {
            bail!("object checksum mismatch")
        }
        Ok(b)
    }
    pub fn index(&self, kind: &str, id: &str, bytes: &[u8]) -> Result<()> {
        if !["datasets", "results", "reports"].contains(&kind) || !valid_digest(id) {
            bail!("invalid artifact namespace/identity")
        }
        let _lock = self.lock()?;
        let p = self.root.join(kind).join(format!("{id}.json"));
        if p.exists() {
            if read_bounded(&p)? != bytes {
                bail!("immutable artifact identity conflict")
            }
            return Ok(());
        }
        let temp = self.root.join(kind).join(format!(".stage-{}", unique()));
        let result = (|| {
            let mut f = OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(&temp)?;
            f.write_all(bytes)?;
            f.sync_all()?;
            fs::hard_link(&temp, &p)?;
            File::open(self.root.join(kind))?.sync_all()?;
            Ok::<_, anyhow::Error>(())
        })();
        let _ = fs::remove_file(temp);
        result
    }
    pub fn import(&self, raw: &[u8]) -> Result<(String, DatasetManifest)> {
        let mut input: DatasetInput = json(raw)?;
        let quality = input.normalize(now()).map_err(anyhow::Error::msg)?;
        let raw_hash = self.publish(raw)?;
        let normalized = canonical(&input.bars).map_err(anyhow::Error::msg)?;
        let normalized_hash = self.publish(&normalized)?;
        let parquet = write_parquet(&input.bars)?;
        let parquet_hash = self.publish(&parquet)?;
        let mut symbols: Vec<_> = input.bars.iter().map(|b| b.symbol.clone()).collect();
        symbols.sort();
        symbols.dedup();
        let manifest = DatasetManifest {
            schema: "dataset-manifest/1".into(),
            raw_hash,
            normalized_hash,
            parquet_hash,
            frequency: input.frequency,
            availability_basis: input.availability_basis,
            calendar_reference: input.calendar_reference,
            corporate_action_basis: input.corporate_action_basis,
            price_adjustment: input.price_adjustment,
            license: input.license,
            rows: input.bars.len(),
            symbols,
            earliest: input.bars.iter().map(|b| b.start).min().unwrap(),
            latest: input.bars.iter().map(|b| b.available_at).max().unwrap(),
            quality,
        };
        let bytes = canonical(&manifest).map_err(anyhow::Error::msg)?;
        let id = identity("dataset-manifest/1", &manifest).map_err(anyhow::Error::msg)?;
        self.index("datasets", &id, &bytes)?;
        Ok((id, manifest))
    }
    pub fn dataset(&self, id: &str) -> Result<(DatasetManifest, Vec<Bar>)> {
        if !valid_digest(id) {
            bail!("invalid dataset digest")
        }
        let manifest: DatasetManifest = json(&read_bounded(
            &self.root.join("datasets").join(format!("{id}.json")),
        )?)?;
        manifest.validate(now()).map_err(anyhow::Error::msg)?;
        if identity("dataset-manifest/1", &manifest).map_err(anyhow::Error::msg)? != id {
            bail!("manifest identity mismatch")
        };
        self.object(&manifest.raw_hash)?;
        let bars: Vec<Bar> = json(&self.object(&manifest.normalized_hash)?)?;
        let parquet = self.object(&manifest.parquet_hash)?;
        if read_parquet(&parquet)? != bars {
            bail!("Parquet and normalized streams differ")
        };
        if bars.len() != manifest.rows {
            bail!("manifest row count mismatch")
        }
        for b in &bars {
            b.validate(manifest.frequency).map_err(anyhow::Error::msg)?;
        }
        Ok((manifest, bars))
    }
    pub fn list(&self, kind: &str) -> Result<Vec<Value>> {
        if !["datasets", "results", "reports"].contains(&kind) {
            bail!("invalid listing namespace")
        }
        let mut entries: Vec<_> =
            fs::read_dir(self.root.join(kind))?.collect::<std::io::Result<Vec<_>>>()?;
        entries.sort_by_key(|e| e.file_name());
        let mut values = vec![];
        for e in entries.into_iter().take(1000) {
            if e.path().extension().is_some_and(|e| e == "json") {
                let mut v: Value = json(&read_bounded(&e.path())?)?;
                if let Some(m) = v.as_object_mut() {
                    m.insert(
                        "artifact_id".into(),
                        e.path()
                            .file_stem()
                            .unwrap()
                            .to_string_lossy()
                            .to_string()
                            .into(),
                    );
                }
                values.push(v);
            }
        }
        Ok(values)
    }
    pub fn backup(&self, dest: &Path) -> Result<()> {
        if dest.exists() {
            bail!("backup destination must not exist")
        }
        let parent = dest.parent().unwrap_or(Path::new("."));
        fs::create_dir_all(parent)?;
        let parent = parent.canonicalize()?;
        if parent.starts_with(&self.root) {
            bail!("backup must be outside state tree")
        }
        let _lock = self.lock()?;
        let stage = parent.join(format!(".backup-{}", unique()));
        fs::create_dir(&stage)?;
        let mut entries = BTreeMapCompat::new();
        for kind in ["objects", "datasets", "results", "reports"] {
            fs::create_dir(stage.join(kind))?;
            for e in fs::read_dir(self.root.join(kind))? {
                let e = e?;
                if e.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                let b = read_bounded(&e.path())?;
                let path = format!("{kind}/{}", e.file_name().to_string_lossy());
                fs::write(stage.join(&path), &b)?;
                entries.insert(path, digest(&b));
            }
        }
        fs::write(stage.join("FORMAT"), b"kerrco-state/1\n")?;
        fs::write(
            stage.join("BACKUP.json"),
            canonical(&entries).map_err(anyhow::Error::msg)?,
        )?;
        fs::rename(&stage, dest)?;
        Ok(())
    }
    pub fn verify_backup(path: &Path) -> Result<()> {
        let entries: BTreeMapCompat = json(&read_bounded(&path.join("BACKUP.json"))?)?;
        for (k, v) in entries {
            if k.split('/').count() != 2
                || k.contains("..")
                || k.starts_with('/')
                || !valid_digest(&v)
            {
                bail!("invalid backup manifest path")
            }
            if digest(&read_bounded(&path.join(k))?) != v {
                bail!("backup object checksum mismatch")
            }
        }
        Ok(())
    }
}
type BTreeMapCompat = std::collections::BTreeMap<String, String>;
fn write_parquet(bars: &[Bar]) -> Result<Vec<u8>> {
    let schema=Arc::new(parse_message_type("message bars { REQUIRED BINARY symbol (UTF8); REQUIRED BINARY session (UTF8); REQUIRED INT64 start; REQUIRED INT64 end; REQUIRED INT64 available_at; REQUIRED INT64 open_micros; REQUIRED INT64 high_micros; REQUIRED INT64 low_micros; REQUIRED INT64 close_micros; REQUIRED INT64 volume; }")?);
    let props = Arc::new(
        WriterProperties::builder()
            .set_created_by("kerrco/0.1 parquet/56.0.0".into())
            .build(),
    );
    let mut bytes = Vec::new();
    {
        let mut writer = SerializedFileWriter::new(&mut bytes, schema, props)?;
        for batch in bars.chunks(10000) {
            let mut group = writer.next_row_group()?;
            for index in 0..10 {
                let mut col = group.next_column()?.context("missing parquet column")?;
                if index < 2 {
                    let values: Vec<_> = batch
                        .iter()
                        .map(|b| {
                            ByteArray::from(if index == 0 {
                                b.symbol.as_str()
                            } else {
                                b.session.as_str()
                            })
                        })
                        .collect();
                    col.typed::<ByteArrayType>()
                        .write_batch(&values, None, None)?;
                } else {
                    let values: Vec<i64> = batch
                        .iter()
                        .map(|b| -> Result<i64> {
                            Ok(match index {
                                2 => b.start,
                                3 => b.end,
                                4 => b.available_at,
                                5 => i64::try_from(
                                    parse_micros(&b.open).map_err(anyhow::Error::msg)?,
                                )?,
                                6 => i64::try_from(
                                    parse_micros(&b.high).map_err(anyhow::Error::msg)?,
                                )?,
                                7 => i64::try_from(
                                    parse_micros(&b.low).map_err(anyhow::Error::msg)?,
                                )?,
                                8 => i64::try_from(
                                    parse_micros(&b.close).map_err(anyhow::Error::msg)?,
                                )?,
                                _ => i64::try_from(b.volume)?,
                            })
                        })
                        .collect::<Result<_>>()?;
                    col.typed::<Int64Type>().write_batch(&values, None, None)?;
                }
                col.close()?;
            }
            group.close()?;
        }
        writer.close()?;
    }
    Ok(bytes)
}
fn read_parquet(bytes: &[u8]) -> Result<Vec<Bar>> {
    let tmp = std::env::temp_dir().join(format!("kerrco-parquet-{}", unique()));
    let result = (|| {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(bytes)?;
        drop(f);
        let reader = SerializedFileReader::new(File::open(&tmp)?)?;
        let mut out = Vec::new();
        for row in reader.get_row_iter(None)? {
            let row = row?;
            out.push(Bar {
                symbol: row.get_string(0)?.clone(),
                session: row.get_string(1)?.clone(),
                start: row.get_long(2)?,
                end: row.get_long(3)?,
                available_at: row.get_long(4)?,
                open: quant_core::ledger::format_micros(row.get_long(5)? as i128),
                high: quant_core::ledger::format_micros(row.get_long(6)? as i128),
                low: quant_core::ledger::format_micros(row.get_long(7)? as i128),
                close: quant_core::ledger::format_micros(row.get_long(8)? as i128),
                volume: u64::try_from(row.get_long(9)?)?,
            });
        }
        Ok(out)
    })();
    let _ = fs::remove_file(tmp);
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn request_reader_enforces_explicit_bound_before_allocation_and_denies_symlinks() {
        let root = std::env::temp_dir().join(format!("kerrco-request-limit-{}", unique()));
        fs::create_dir(&root).unwrap();
        let file = root.join("request.json");
        fs::write(&file, b"12345").unwrap();
        assert!(read_bounded_limit(&file, 4).is_err());
        assert_eq!(read_bounded_limit(&file, 5).unwrap(), b"12345");
        assert!(read_bounded_limit(&file, 0).is_err());
        let link = root.join("link");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(read_bounded_limit(&link, 5).is_err());
        assert!(read_bounded_limit(&root, 5).is_err());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn strict_duplicates() {
        assert!(json::<Value>(br#"{"a":1,"a":2}"#).is_err());
        assert!(json::<Value>(br#"{"a":{"b":1,"b":2}}"#).is_err());
    }
    #[test]
    fn checksum_and_backup() {
        let p = std::env::temp_dir().join(format!("kerrco-store-{}", unique()));
        let store = Store::open(&p).unwrap();
        let id = store.publish(b"a").unwrap();
        assert_eq!(store.object(&id).unwrap(), b"a");
        assert!(store.object("../../etc/passwd").is_err());
        let dest = p.with_extension("backup");
        store.backup(&dest).unwrap();
        Store::verify_backup(&dest).unwrap();
        fs::write(p.join("objects").join(&id), b"bad").unwrap();
        assert!(store.object(&id).is_err());
        fs::remove_dir_all(p).unwrap();
        fs::remove_dir_all(dest).unwrap();
    }
}
