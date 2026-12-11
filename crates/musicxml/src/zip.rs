//! Just enough of the ZIP format to read a compressed MusicXML file (`.mxl`):
//! the central directory, and entries that are stored or deflated. No ZIP64,
//! no encryption, no multi-disk archives.

use crate::Error;

const EOCD_SIG: u32 = 0x0605_4b50;
const CENTRAL_SIG: u32 = 0x0201_4b50;
const LOCAL_SIG: u32 = 0x0403_4b50;
/// Largest file we inflate (a MusicXML score is a few MB at most).
const MAX_SIZE: usize = 256 << 20;

/// `true` if `bytes` start like a ZIP archive.
pub fn is_zip(bytes: &[u8]) -> bool {
    bytes.len() >= 4 && u32le(bytes, 0) == Some(LOCAL_SIG)
}

struct Entry {
    name: String,
    method: u16,
    compressed: usize,
    local_offset: usize,
}

/// The score inside an `.mxl`: the file named by `META-INF/container.xml`, or
/// else the first `.xml` / `.musicxml` file outside `META-INF/`.
pub fn score_xml(bytes: &[u8]) -> Result<Vec<u8>, Error> {
    let entries = central_directory(bytes)?;
    let find = |name: &str| entries.iter().find(|e| e.name == name);
    if let Some(container) = find("META-INF/container.xml") {
        let xml = read(bytes, container)?;
        let text = String::from_utf8_lossy(&xml);
        let doc = roxmltree::Document::parse(&text)
            .map_err(|e| Error::Zip(format!("META-INF/container.xml: {e}")))?;
        if let Some(path) = doc.descendants().find(|n| n.has_tag_name("rootfile")).and_then(|n| n.attribute("full-path"))
        {
            let entry = find(path).ok_or_else(|| Error::Zip(format!("container names `{path}`, which is missing")))?;
            return read(bytes, entry);
        }
    }
    let entry = entries
        .iter()
        .find(|e| !e.name.starts_with("META-INF/") && (e.name.ends_with(".xml") || e.name.ends_with(".musicxml")))
        .ok_or_else(|| Error::Zip("no MusicXML file in the archive".into()))?;
    read(bytes, entry)
}

fn central_directory(b: &[u8]) -> Result<Vec<Entry>, Error> {
    let bad = |what: &str| Error::Zip(format!("damaged archive: {what}"));
    // The end record is at the end, followed by a comment of up to 64 KiB.
    let lowest = b.len().saturating_sub(22 + 0xFFFF);
    let eocd = (lowest..=b.len().saturating_sub(22))
        .rev()
        .find(|&i| u32le(b, i) == Some(EOCD_SIG))
        .ok_or_else(|| bad("no end-of-central-directory record"))?;
    let count = u16le(b, eocd + 10).ok_or_else(|| bad("end record"))? as usize;
    let mut pos = u32le(b, eocd + 16).ok_or_else(|| bad("end record"))? as usize;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        if u32le(b, pos) != Some(CENTRAL_SIG) {
            return Err(bad("central directory entry"));
        }
        let field16 = |o| u16le(b, pos + o).ok_or_else(|| bad("central directory entry"));
        let field32 = |o| u32le(b, pos + o).ok_or_else(|| bad("central directory entry"));
        let method = field16(10)?;
        let compressed = field32(20)? as usize;
        let name_len = field16(28)? as usize;
        let extra_len = field16(30)? as usize;
        let comment_len = field16(32)? as usize;
        let local_offset = field32(42)? as usize;
        let name = b.get(pos + 46..pos + 46 + name_len).ok_or_else(|| bad("entry name"))?;
        out.push(Entry { name: String::from_utf8_lossy(name).into_owned(), method, compressed, local_offset });
        pos += 46 + name_len + extra_len + comment_len;
    }
    Ok(out)
}

fn read(b: &[u8], e: &Entry) -> Result<Vec<u8>, Error> {
    let bad = |what: &str| Error::Zip(format!("{}: {what}", e.name));
    let p = e.local_offset;
    if u32le(b, p) != Some(LOCAL_SIG) {
        return Err(bad("damaged local header"));
    }
    let name_len = u16le(b, p + 26).ok_or_else(|| bad("damaged local header"))? as usize;
    let extra_len = u16le(b, p + 28).ok_or_else(|| bad("damaged local header"))? as usize;
    let start = p + 30 + name_len + extra_len;
    let data = b.get(start..start + e.compressed).ok_or_else(|| bad("data runs past the end"))?;
    match e.method {
        0 => Ok(data.to_vec()),
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(data, MAX_SIZE)
            .map_err(|err| bad(&format!("cannot inflate ({:?})", err.status))),
        m => Err(bad(&format!("unsupported compression method {m}"))),
    }
}

fn u16le(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}

fn u32le(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}
