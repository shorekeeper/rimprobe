//! Build step: the version record and the icon of the executable.
//!
//! Both are packed into one resource file that is handed to the linker. The
//! resource format is written here: it is a flat sequence of fixed headers,
//! and link.exe accepts the result as a plain input, so no resource compiler
//! has to be found first.
//!
//! The identity comes from version.json, which the build command of the
//! shell maintains: three numbers and an optional name. It reaches the code
//! through the environment variables RIMPROBE_VERSION and RIMPROBE_LABEL and
//! the shell of the system through the version resource. Without the file
//! the version of the package stands in.
//!
//! A missing or unreadable icon is reported and skipped: the executable then
//! carries the default icon of the system.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Icon used when the environment names none.
const ICON_PATH: &str = "assets/rimprobe.ico";
const VERSION_PATH: &str = "version.json";

/// Resource identifier of the icon group. The window code loads the same
/// value, and the shell picks the lowest numbered group for the file icon.
const ICON_GROUP_ID: u16 = 1;
const VERSION_ID: u16 = 1;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;

/// What a build is called. Each number fits a word of the version resource.
struct Identity {
    major: u16,
    minor: u16,
    patch: u16,
    /// Name of the release line; empty when none was assigned.
    name: String,
}

impl Identity {
    fn version(&self) -> String {
        format!("{}.{}.{}", self.major, self.minor, self.patch)
    }

    fn label(&self) -> String {
        if self.name.is_empty() { format!("Ver {}", self.version()) } else { format!("Build {}.{}", self.name, self.patch) }
    }
}

fn main() {
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR not set"));
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", VERSION_PATH);

    let identity = read_identity();
    println!("cargo:rustc-env=RIMPROBE_VERSION={}", identity.version());
    println!("cargo:rustc-env=RIMPROBE_LABEL={}", identity.label());
    embed_resources(&out_dir, &identity);
}

/// Raw text of one field of a flat JSON object: the digits of a number or
/// the content of a string without escapes, which is all version.json holds.
fn field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let start = text.find(&format!("\"{}\"", key))? + key.len() + 2;
    let rest = text[start..].trim_start().strip_prefix(':')?.trim_start();
    match rest.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next(),
        None => {
            let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
            Some(&rest[..end])
        }
    }
}

fn read_identity() -> Identity {
    let number = |text: Option<&str>| text.and_then(|digits| digits.parse::<u16>().ok());
    if let Ok(text) = std::fs::read_to_string(VERSION_PATH) {
        let parts = (number(field(&text, "major")), number(field(&text, "minor")), number(field(&text, "patch")));
        if let (Some(major), Some(minor), Some(patch)) = parts {
            let name = field(&text, "name").unwrap_or("");
            let plain = name.chars().all(|c| c.is_ascii_alphanumeric() || " ._-".contains(c));
            return Identity { major, minor, patch, name: if plain { name.to_string() } else { String::new() } };
        }
        println!("cargo:warning={} is not a version record, the package version is used", VERSION_PATH);
    }
    let package = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let mut parts = package.split('.').map(|part| part.parse::<u16>().unwrap_or(0));
    let mut next = || parts.next().unwrap_or(0);
    Identity { major: next(), minor: next(), patch: next(), name: String::new() }
}

fn embed_resources(out_dir: &Path, identity: &Identity) {
    println!("cargo:rerun-if-env-changed=RIMPROBE_ICON");
    // Resources are a Windows notion; another target would reject the
    // linker argument.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let mut res = Vec::new();
    // A resource file opens with an empty entry, which marks it as the
    // thirty two bit form.
    push_entry(&mut res, 0, 0, &[]);
    push_entry(&mut res, RT_VERSION, VERSION_ID, &version_info(identity));

    let path = PathBuf::from(std::env::var("RIMPROBE_ICON").unwrap_or_else(|_| ICON_PATH.to_string()));
    println!("cargo:rerun-if-changed={}", path.display());
    match std::fs::read(&path) {
        Ok(ico) => match icon_entries(&ico) {
            Ok(entries) => res.extend_from_slice(&entries),
            Err(reason) => println!("cargo:warning={}: {}", path.display(), reason),
        },
        Err(_) => println!("cargo:warning=no icon at {}, the executable keeps the system default", path.display()),
    }

    let res_path = out_dir.join("rimprobe.res");
    if let Err(error) = std::fs::write(&res_path, &res) {
        println!("cargo:warning=cannot write {}: {}", res_path.display(), error);
        return;
    }
    // The Microsoft linker converts a resource file itself. The GNU one
    // needs an object.
    let linkable = if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
        match convert_resource(out_dir, &res_path) {
            Some(object) => object,
            None => return,
        }
    } else {
        res_path
    };
    println!("cargo:rustc-link-arg-bins={}", linkable.display());
}

/// Turns a resource file into a linkable object for the GNU toolchain.
fn convert_resource(out_dir: &Path, res_path: &Path) -> Option<PathBuf> {
    let object = out_dir.join("rimprobe-res.o");
    let status = Command::new("windres").args(["-J", "res", "-O", "coff", "-i"]).arg(res_path).arg("-o").arg(&object).status();
    match status {
        Ok(done) if done.success() => Some(object),
        _ => {
            println!("cargo:warning=windres did not run, resources skipped");
            None
        }
    }
}

/// UTF-16 text with its terminator, as bytes.
fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().chain(std::iter::once(0)).flat_map(|unit| unit.to_le_bytes()).collect()
}

fn pad(out: &mut Vec<u8>) {
    while out.len() % 4 != 0 {
        out.push(0);
    }
}

/// One node of a version resource: a header of three words, the key, the
/// value and the child nodes, each aligned to four bytes. With `text` the
/// value is UTF-16 and its length is stated in words; otherwise in bytes.
fn node(key: &str, text: bool, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![0u8; 2];
    let count = if text { value.len() / 2 } else { value.len() } as u16;
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&(text as u16).to_le_bytes());
    out.extend_from_slice(&utf16(key));
    pad(&mut out);
    out.extend_from_slice(value);
    for child in children {
        pad(&mut out);
        out.extend_from_slice(child);
    }
    let length = out.len() as u16;
    out[..2].copy_from_slice(&length.to_le_bytes());
    out
}

/// The version resource: the fixed numeric record, the strings the file
/// properties show, and the language they are stated in.
fn version_info(identity: &Identity) -> Vec<u8> {
    let ms = (identity.major as u32) << 16 | identity.minor as u32;
    let ls = (identity.patch as u32) << 16;
    // Signature, structure version, file and product version, flag mask,
    // flags, system (NT, 32 bit), type (application), subtype, date.
    let mut fixed = Vec::with_capacity(52);
    for word in [0xFEEF_04BDu32, 0x0001_0000, ms, ls, ms, ls, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0] {
        fixed.extend_from_slice(&word.to_le_bytes());
    }

    let version = identity.version();
    let product = format!("{} ({})", version, identity.label());
    let release = identity.patch.to_string();
    let strings: Vec<Vec<u8>> = [
        ("FileDescription", "Rimprobe graphing calculator"),
        ("FileVersion", version.as_str()),
        ("InternalName", "rimprobe"),
        ("OriginalFilename", "rimprobe.exe"),
        ("ProductName", "Rimprobe"),
        ("ProductVersion", product.as_str()),
        ("CodeName", identity.name.as_str()),
        ("Release", release.as_str()),
    ]
    .iter()
    .map(|(key, value)| node(key, true, &utf16(value), &[]))
    .collect();

    // US English, Unicode: the table key and the translation state the same.
    let table = node("040904B0", true, &[], &strings);
    let string_info = node("StringFileInfo", true, &[], &[table]);
    let translation = node("Translation", false, &[0x09, 0x04, 0xB0, 0x04], &[]);
    let var_info = node("VarFileInfo", true, &[], &[translation]);
    node("VS_VERSION_INFO", false, &fixed, &[string_info, var_info])
}

/// Resource entries of an icon file. Each image becomes one RT_ICON entry,
/// and the directory is rewritten as an RT_GROUP_ICON entry in which every
/// file offset is replaced by the identifier of the entry that holds those
/// bytes. The image data is copied verbatim.
fn icon_entries(ico: &[u8]) -> Result<Vec<u8>, String> {
    if ico.len() < 6 || u16le(ico, 0) != 0 || u16le(ico, 2) != 1 {
        return Err("not an icon file".to_string());
    }
    let count = u16le(ico, 4) as usize;
    if count == 0 || ico.len() < 6 + count * 16 {
        return Err("the icon directory is empty or truncated".to_string());
    }

    let mut group = Vec::with_capacity(6 + count * 14);
    group.extend_from_slice(&[0, 0, 1, 0]);
    group.extend_from_slice(&(count as u16).to_le_bytes());
    let mut out = Vec::with_capacity(ico.len() + count * 64);
    for index in 0..count {
        let at = 6 + index * 16;
        let (bytes, offset) = (u32le(ico, at + 8) as usize, u32le(ico, at + 12) as usize);
        let end = match offset.checked_add(bytes) {
            Some(end) if end <= ico.len() => end,
            _ => return Err(format!("image {} leaves the file", index)),
        };
        let data = &ico[offset..end];
        // Some tools leave the plane and bit counts at nought in the
        // directory; the loader picks an image by them.
        let (planes, bits) = geometry(data, u16le(ico, at + 4), u16le(ico, at + 6));
        let id = (index + 1) as u16;
        group.extend_from_slice(&ico[at..at + 4]);
        group.extend_from_slice(&planes.to_le_bytes());
        group.extend_from_slice(&bits.to_le_bytes());
        group.extend_from_slice(&(bytes as u32).to_le_bytes());
        group.extend_from_slice(&id.to_le_bytes());
        push_entry(&mut out, RT_ICON, id, data);
    }
    push_entry(&mut out, RT_GROUP_ICON, ICON_GROUP_ID, &group);
    Ok(out)
}

/// Plane and bit counts of one image, read from the image when the
/// directory does not state them.
fn geometry(data: &[u8], planes: u16, bits: u16) -> (u16, u16) {
    if planes != 0 && bits != 0 {
        return (planes, bits);
    }
    // A bitmap header states both at the same offsets in every revision. A
    // PNG entry has no such header and is full colour.
    if data.len() >= 16 && data[0] != 0x89 && u32le(data, 0) >= 40 {
        let (planes, bits) = (u16le(data, 12), u16le(data, 14));
        if planes != 0 && bits != 0 {
            return (planes, bits);
        }
    }
    (1, 32)
}

/// Appends one resource entry. Type and name are ordinals, which makes the
/// header thirty two bytes; the data is padded so the next entry is aligned.
fn push_entry(out: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&32u32.to_le_bytes());
    for word in [0xFFFF, kind, 0xFFFF, id] {
        out.extend_from_slice(&word.to_le_bytes());
    }
    // Data version, memory flags, neutral language, version, characteristics.
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0x1030u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&[0u8; 8]);
    out.extend_from_slice(data);
    pad(out);
}

fn u16le(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([data[at], data[at + 1]])
}

fn u32le(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
}