use std::path::PathBuf;
use std::{env, fs};

const ICONS: [(u16, &str); 2] = [(1, "assets/icon.ico"), (2, "assets/icon_paused.ico")];
const MANIFEST: &str = "assets/app.manifest";
const MANIFEST_ID: u16 = 1;
const RT_MANIFEST: u16 = 24;
const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const LANG_EN_US: u16 = 0x0409;
const ICO_HEADER_LEN: usize = 6;
const ICO_ENTRY_LEN: usize = 16;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let mut res = Vec::new();
    push_resource(&mut res, 0, 0, 0, &[]);

    let mut next_image_id = 1;
    for (group_id, path) in ICONS {
        let ico = read_asset(path);
        push_icon(&mut res, group_id, &ico, &mut next_image_id);
    }

    push_resource(&mut res, RT_MANIFEST, MANIFEST_ID, LANG_EN_US, &read_asset(MANIFEST));

    let out_dir = env::var_os("OUT_DIR").expect("OUT_DIR is not set");
    let out = PathBuf::from(out_dir).join("app.res");
    fs::write(&out, res).expect("cannot write app resources");
    println!("cargo:rustc-link-arg={}", out.display());
}

fn read_asset(path: &str) -> Vec<u8> {
    println!("cargo:rerun-if-changed={path}");
    fs::read(path).unwrap_or_else(|e| panic!("cannot read {path}: {e}"))
}

fn push_icon(res: &mut Vec<u8>, group_id: u16, ico: &[u8], next_image_id: &mut u16) {
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut group = ico[..ICO_HEADER_LEN].to_vec();

    for entry in ico[ICO_HEADER_LEN..].chunks_exact(ICO_ENTRY_LEN).take(count) {
        let len = read_u32(entry, 8);
        let offset = read_u32(entry, 12);
        push_resource(res, RT_ICON, *next_image_id, LANG_EN_US, &ico[offset..offset + len]);
        group.extend_from_slice(&entry[..12]);
        group.extend_from_slice(&next_image_id.to_le_bytes());
        *next_image_id += 1;
    }

    push_resource(res, RT_GROUP_ICON, group_id, LANG_EN_US, &group);
}

fn push_resource(res: &mut Vec<u8>, kind: u16, id: u16, lang: u16, data: &[u8]) {
    const HEADER_LEN: u32 = 32;
    const ORDINAL: u16 = 0xFFFF;

    res.extend((data.len() as u32).to_le_bytes());
    res.extend(HEADER_LEN.to_le_bytes());
    for word in [ORDINAL, kind, ORDINAL, id, 0, 0, 0, lang] {
        res.extend(word.to_le_bytes());
    }
    res.extend([0u8; 8]);
    res.extend_from_slice(data);
    res.resize(res.len().next_multiple_of(4), 0);
}

fn read_u32(bytes: &[u8], at: usize) -> usize {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize
}
