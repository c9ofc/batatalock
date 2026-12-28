use crate::{
    files::{self, Stamp},
    net,
    pack::{Pack, Part, Selection},
    steam,
};
use anyhow::{Context, Result, ensure};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Seek, Write},
    path::PathBuf,
};
use tempfile::NamedTempFile;

const VERSION: &str = "2";
const MAGIC: u32 = 0x55aa_1234;
const EMBEDDED: u16 = 0x7fff;

const RELABEL: &str = r#"
(function () {
  var root = $.GetContextPanel();
  function label(p) {
    if (p.text) return p;
    for (var i = 0; i < p.GetChildCount(); i++) { var l = label(p.GetChild(i)); if (l) return l; }
    return null;
  }
  function look(left) {
    var rows = root.FindChildrenWithClassTraverse("HudppMenuRow");
    var l = rows.length ? label(rows[0]) : null;
    if (l) l.text = "BATATALOCK";
    else if (left > 0) $.Schedule(0.5, function () { look(left - 1); });
  }
  look(20);
})();
"#;

const MENU: &[(&str, &str)] = &[
    ("#5FE69E", "#DEA862"),
    ("#86F2BA", "#F2C58A"),
    ("#0B0B09EB", "#1A1009F2"),
    (
        ".HudppTitle { font-family: block; font-size: 34px; letter-spacing: 3px; color: #FFEFD7;",
        ".HudppTitle { font-family: block; font-size: 30px; letter-spacing: 1px; color: #DEA862;",
    ),
];
const MENU_ADD: &str = "\n.HudppMenuRow Label { color: #DEA862; }\n";
const MINIMAP: &[(&str, &str)] = &[("#FFEFD799", "#DEA862"), ("#FFEFD724", "#DEA86255")];
const BARS: &[(&str, &str)] = &[("#FFEFD7", "#F2C58A")];
const NAMES_ADD: &str = "\n.HudppName { color: #F2C58A; }\n";
const COOLDOWN_ADD: &str =
    "\n.cooldown_timer, CitadelHudAbilities .cooldown_timer { color: #F2C58A; }\n";

struct Entry {
    path: [String; 3],
    data: Vec<u8>,
}

struct Reader<'a>(&'a [u8], usize);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.1.checked_add(n).context("Invalid VPK")?;
        let out = self.0.get(self.1..end).context("Invalid VPK")?;
        self.1 = end;
        Ok(out)
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into()?))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }
    fn text(&mut self) -> Result<String> {
        let rest = self.0.get(self.1..).context("Invalid VPK")?;
        let n = rest.iter().position(|b| *b == 0).context("Invalid VPK")?;
        let out = String::from_utf8(self.take(n)?.to_vec())?;
        self.1 += 1;
        Ok(out)
    }
}

fn unpack(raw: &[u8]) -> Result<Vec<Entry>> {
    let mut r = Reader(raw, 0);
    ensure!(r.u32()? == MAGIC && r.u32()? == 2, "Unsupported VPK");
    let tree = r.u32()? as usize;
    r.take(16)?;
    let data = r.1 + tree;
    let mut out = vec![];
    loop {
        let ext = r.text()?;
        if ext.is_empty() {
            break;
        }
        loop {
            let dir = r.text()?;
            if dir.is_empty() {
                break;
            }
            loop {
                let name = r.text()?;
                if name.is_empty() {
                    break;
                }
                r.u32()?;
                let preload = r.u16()? as usize;
                ensure!(r.u16()? == EMBEDDED, "Unsupported VPK");
                let start = data + r.u32()? as usize;
                let len = r.u32()? as usize;
                r.u16()?;
                let mut body = r.take(preload)?.to_vec();
                body.extend_from_slice(Reader(raw, start).take(len)?);
                out.push(Entry {
                    path: [ext.clone(), dir.clone(), name],
                    data: body,
                });
            }
        }
    }
    Ok(out)
}

fn pack(entries: &[Entry]) -> Result<Vec<u8>> {
    let mut groups = BTreeMap::<&str, BTreeMap<&str, Vec<&Entry>>>::new();
    for e in entries {
        let dirs = groups.entry(&e.path[0]).or_default();
        dirs.entry(&e.path[1]).or_default().push(e);
    }
    let (mut tree, mut data) = (vec![], vec![]);
    for (ext, dirs) in groups {
        tree.extend_from_slice(ext.as_bytes());
        tree.push(0);
        for (dir, list) in dirs {
            tree.extend_from_slice(dir.as_bytes());
            tree.push(0);
            for e in list {
                tree.extend_from_slice(e.path[2].as_bytes());
                tree.push(0);
                tree.extend(crc32fast::hash(&e.data).to_le_bytes());
                tree.extend(0u16.to_le_bytes());
                tree.extend(EMBEDDED.to_le_bytes());
                tree.extend(u32::try_from(data.len())?.to_le_bytes());
                tree.extend(u32::try_from(e.data.len())?.to_le_bytes());
                tree.extend(0xffffu16.to_le_bytes());
                data.extend_from_slice(&e.data);
            }
            tree.push(0);
        }
        tree.push(0);
    }
    tree.push(0);
    let mut out = vec![];
    for n in [
        MAGIC,
        2,
        u32::try_from(tree.len())?,
        u32::try_from(data.len())?,
        0,
        0,
        0,
    ] {
        out.extend(n.to_le_bytes());
    }
    out.extend(tree);
    out.extend(data);
    Ok(out)
}

fn edit(file: &mut Vec<u8>, style: bool, change: impl Fn(Cow<str>) -> String) -> Option<()> {
    let u32_at = |d: &[u8], at: usize| {
        d.get(at..at + 4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize)
    };
    let count = u32_at(file, 12)?;
    let entry = 8 + u32_at(file, 8)? + count.checked_sub(1)? * 12;
    let start = entry + 4 + u32_at(file, entry + 4)?;
    let len = u32_at(file, entry + 8)?;
    if file.get(entry..entry + 4)? != b"DATA" || start + len != file.len() {
        return None;
    }
    let skip = if style { 6 } else { 0 };
    let text = std::str::from_utf8(file.get(start + skip..)?).ok()?;
    let next = change(Cow::Borrowed(text));
    if style {
        file[start..start + 4].copy_from_slice(&crc32fast::hash(next.as_bytes()).to_le_bytes());
    }
    file.truncate(start + skip);
    file.extend_from_slice(next.as_bytes());
    let size = u32::try_from(file.len()).ok()?;
    file[..4].copy_from_slice(&size.to_le_bytes());
    let len = size - u32::try_from(start).ok()?;
    file[entry + 8..entry + 12].copy_from_slice(&len.to_le_bytes());
    Some(())
}

fn swap(text: &str, pairs: &[(&str, &str)], add: &str) -> String {
    let mut out = text.to_owned();
    for (from, to) in pairs {
        out = out.replace(from, to);
    }
    out + add
}

fn apply(raw: &[u8]) -> Result<Vec<u8>> {
    let mut entries = unpack(raw)?;
    for e in &mut entries {
        let style = e.path[0] == "vcss_c";
        let (pairs, add): (&[_], _) = match (e.path[0].as_str(), e.path[2].as_str()) {
            ("vjs_c", "hudpp_menu") => {
                edit(&mut e.data, style, |text| {
                    let title = r#"var TITLE = "BATATALOCK""#;
                    match regex::Regex::new(r#"var TITLE = "[^"]*""#) {
                        Ok(re) => re.replace(&text, title).into_owned() + RELABEL,
                        Err(_) => text.into_owned(),
                    }
                });
                continue;
            }
            ("vcss_c", "hudpp_menu") => (MENU, MENU_ADD),
            ("vcss_c", "clean_minimap") => (MINIMAP, ""),
            ("vcss_c", "hudpp_oldbars") => (BARS, ""),
            ("vcss_c", "clean_topbar") => (&[], NAMES_ADD),
            ("vcss_c", "hud_ability_icon") => (&[], COOLDOWN_ADD),
            _ => continue,
        };
        edit(&mut e.data, style, |text| swap(&text, pairs, add));
    }
    pack(&entries)
}

fn path(part: &Part) -> PathBuf {
    let name = part.sha256.to_ascii_lowercase();
    steam::home()
        .join("hud")
        .join(format!("{name}-{VERSION}.vpk"))
}

pub fn cached(src: &str, part: &Part) -> Result<Option<(PathBuf, Stamp)>> {
    if !src.starts_with("hud") {
        return Ok(None);
    }
    let path = path(part);
    Ok(files::stamp(&path)?.map(|stamp| (path, stamp)))
}

pub fn prepare(p: &Pack, s: &Selection, progress: impl Fn(u64)) -> Result<bool> {
    let mut fresh = false;
    for (_, src, file) in p.resolve(s)?.paks.values() {
        let [part] = file.parts.as_slice() else {
            continue;
        };
        if !src.starts_with("hud") || cached(src, part)?.is_some() {
            continue;
        }
        let mut original = tempfile::tempfile()?;
        net::download(&net::client()?, part, &mut original, &progress)?;
        original.rewind()?;
        let mut raw = vec![];
        original.read_to_end(&mut raw)?;
        let target = path(part);
        let dir = target.parent().context("Missing parent")?;
        fs::create_dir_all(dir)?;
        let mut temp = NamedTempFile::new_in(dir)?;
        temp.write_all(&apply(&raw).unwrap_or(raw))?;
        temp.persist(&target)?;
        fresh = true;
    }
    if fresh {
        let parts = p.files.values().flat_map(|f| &f.parts);
        let keep: BTreeSet<_> = parts.map(path).collect();
        for old in fs::read_dir(steam::home().join("hud"))?.flatten() {
            if !keep.contains(&old.path()) {
                let _ = fs::remove_file(old.path());
            }
        }
    }
    Ok(fresh)
}
