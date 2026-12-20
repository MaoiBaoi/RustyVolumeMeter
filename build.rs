use std::env;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=assets/volumemeter.ico");
    println!("cargo:rerun-if-changed=assets/settings.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));

    let vol_res = out_dir.join("volumemeter.res");
    write_ico_as_win32_res(Path::new("assets/volumemeter.ico"), &vol_res)
        .expect("failed to build volumemeter.res");
    println!("cargo:rustc-link-arg-bin=RustyVolumeMeter={}", vol_res.display());

    let set_res = out_dir.join("settings.res");
    write_ico_as_win32_res(Path::new("assets/settings.ico"), &set_res)
        .expect("failed to build settings.res");
    println!("cargo:rustc-link-arg-bin=RustyVolumeMeterSettings={}", set_res.display());
}

fn write_res_record(out: &mut Vec<u8>, res_type: u16, res_id: u16, data: &[u8]) {
    let header_size: u32 = 32;
    let data_size = data.len() as u32;
    out.extend_from_slice(&data_size.to_le_bytes());
    out.extend_from_slice(&header_size.to_le_bytes());
    // Type: ordinal 0xFFFF + u16
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&res_type.to_le_bytes());
    // Name: ordinal 0xFFFF + u16
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&res_id.to_le_bytes());
    // DataVersion (4), MemoryFlags (2), LanguageId (2 = 0x0409), Version (4), Characteristics (4)
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0x1030u16.to_le_bytes());
    out.extend_from_slice(&0x0409u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(data);
    while out.len() % 4 != 0 {
        out.push(0);
    }
}

fn write_ico_as_win32_res(ico_path: &Path, res_path: &Path) -> std::io::Result<()> {
    let ico = fs::read(ico_path)?;
    assert!(ico.len() >= 6, "invalid ICO header");
    let count = u16::from_le_bytes([ico[4], ico[5]]);

    let mut out = Vec::with_capacity(ico.len() + 256);
    // Standard 32-byte null leading Win32 .res header
    write_res_record(&mut out, 0, 0, &[]);

    // RT_GROUP_ICON = 14, RT_ICON = 3
    let mut group = Vec::with_capacity(6 + count as usize * 14);
    group.extend_from_slice(&ico[0..6]); // idReserved, idType=1, idCount

    for i in 0..count {
        let off = 6 + i as usize * 16;
        let bytes_in_res = u32::from_le_bytes([ico[off + 8], ico[off + 9], ico[off + 10], ico[off + 11]]);
        let img_offset = u32::from_le_bytes([ico[off + 12], ico[off + 13], ico[off + 14], ico[off + 15]]) as usize;
        let icon_data = &ico[img_offset..img_offset + bytes_in_res as usize];
        let icon_id = i + 1;

        write_res_record(&mut out, 3, icon_id, icon_data);

        // GRPICONDIRENTRY (14 bytes = first 12 bytes of ICONDIRENTRY + u16 nID)
        group.extend_from_slice(&ico[off..off + 12]);
        group.extend_from_slice(&icon_id.to_le_bytes());
    }

    write_res_record(&mut out, 14, 1, &group);

    let mut f = File::create(res_path)?;
    f.write_all(&out)
}
