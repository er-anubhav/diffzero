//! Versioned, little-endian cache for trusted local use. Not an authentication format.
use super::{Cache, Cached, Stamp};
use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;

const MAGIC: &[u8; 8] = b"ODCACHE\x01";

// FNV-1a detects accidental corruption, not malicious edits.
fn checksum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    })
}
fn string(out: &mut Vec<u8>, s: &str) -> Result<()> {
    out.extend_from_slice(&u32::try_from(s.len()).context("cache string too long")?.to_le_bytes());
    out.extend_from_slice(s.as_bytes());
    Ok(())
}
fn optional_time(out: &mut Vec<u8>, n: Option<i128>) {
    match n {
        Some(v) => { out.push(1); out.extend_from_slice(&v.to_le_bytes()); }
        None => out.push(0),
    }
}
fn stamp(out: &mut Vec<u8>, s: &Stamp) {
    out.extend_from_slice(&s.len.to_le_bytes());
    optional_time(out, s.modified_ns);
    #[cfg(unix)] {
        let (dev, ino, sec, ns) = s.unix_identity;
        out.extend_from_slice(&dev.to_le_bytes());
        out.extend_from_slice(&ino.to_le_bytes());
        out.extend_from_slice(&sec.to_le_bytes());
        out.extend_from_slice(&ns.to_le_bytes());
    }
    #[cfg(windows)] optional_time(out, s.created_ns);
}

pub(super) fn encode(c: &Cache) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    string(&mut out, &c.platform)?;
    string(&mut out, &c.left)?;
    string(&mut out, &c.right)?;
    out.extend_from_slice(&u64::try_from(c.pairs.len())?.to_le_bytes());
    for (key, v) in &c.pairs {
        string(&mut out, key)?;
        stamp(&mut out, &v.left);
        stamp(&mut out, &v.right);
        out.push(u8::from(v.equal));
    }
    let hash = checksum(&out);
    out.extend_from_slice(&hash.to_le_bytes());
    Ok(out)
}

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if n > self.0.len() { bail!("truncated binary cache"); }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        Ok(self.take(N)?.try_into().expect("exact length"))
    }
    fn flag(&mut self) -> Result<bool> {
        match self.take(1)?[0] {
            0 => Ok(false), 1 => Ok(true), _ => bail!("invalid binary cache flag"),
        }
    }
    fn string(&mut self) -> Result<&'a str> {
        let n = u32::from_le_bytes(self.array()?) as usize;
        Ok(std::str::from_utf8(self.take(n)?)?)
    }
    fn optional_time(&mut self) -> Result<Option<i128>> {
        Ok(if self.flag()? { Some(i128::from_le_bytes(self.array()?)) } else { None })
    }
    fn stamp(&mut self) -> Result<Stamp> {
        Ok(Stamp {
            len: u64::from_le_bytes(self.array()?),
            modified_ns: self.optional_time()?,
            #[cfg(unix)] unix_identity: (
                u64::from_le_bytes(self.array()?), u64::from_le_bytes(self.array()?),
                i64::from_le_bytes(self.array()?), i64::from_le_bytes(self.array()?),
            ),
            #[cfg(windows)] created_ns: self.optional_time()?,
        })
    }
}

pub(super) fn decode(bytes: &[u8], left: &str, right: &str) -> Result<Cache> {
    if bytes.len() < MAGIC.len() + 8 { bail!("truncated binary cache header"); }
    let (payload, trailer) = bytes.split_at(bytes.len() - 8);
    if !payload.starts_with(MAGIC) { bail!("unsupported binary cache format/version"); }
    if checksum(payload) != u64::from_le_bytes(trailer.try_into().expect("exact length")) {
        bail!("binary cache checksum mismatch");
    }
    let mut r = Reader(&payload[MAGIC.len()..]);
    let platform = r.string()?;
    let stored_left = r.string()?;
    let stored_right = r.string()?;
    if platform != std::env::consts::OS || stored_left != left || stored_right != right {
        return Ok(Cache::new(left.into(), right.into()));
    }
    let n = usize::try_from(u64::from_le_bytes(r.array()?))?;
    // Every record contains at least a string length, two stamps and a flag.
    if n > r.0.len() / 23 { bail!("impossible binary cache record count"); }
    let mut pairs = BTreeMap::new();
    for _ in 0..n {
        let key = r.string()?.to_owned();
        let record = Cached { left: r.stamp()?, right: r.stamp()?, equal: r.flag()? };
        if pairs.last_key_value().is_some_and(|(prev, _)| prev >= &key) {
            bail!("unsorted or duplicate binary cache key");
        }
        pairs.insert(key, record);
    }
    if !r.0.is_empty() { bail!("trailing binary cache data"); }
    Ok(Cache { pairs, ..Cache::new(left.into(), right.into()) })
}
