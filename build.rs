use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=assets/icon.ico");

    // ---- 1. 嵌入 requireAdministrator 清单 ----
    let manifest = fs::canonicalize("app.manifest").expect("app.manifest not found");
    // 去掉 \\?\ 前缀，避免链接器不识别
    let manifest = manifest.to_string_lossy();
    let manifest = manifest.strip_prefix(r"\\?\").unwrap_or(&manifest);
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{manifest}");
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:NO");

    // ---- 2. 把 assets/icon.ico 编成 .res 交给链接器嵌入 exe ----
    // 不依赖 rc.exe：直接按 Win32 资源文件（RES）格式生成 RT_ICON / RT_GROUP_ICON
    if let Ok(ico) = fs::read("assets/icon.ico") {
        if let Some(res) = build_icon_res(&ico) {
            let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("icon.res");
            if fs::write(&out, &res).is_ok() {
                println!("cargo:rustc-link-arg-bins={}", out.display());
            }
        }
    }
}

struct IcoImage {
    w: u8,
    h: u8,
    planes: u16,
    bitcount: u16,
    data: Vec<u8>,
}

fn build_icon_res(ico: &[u8]) -> Option<Vec<u8>> {
    if ico.len() < 6 || u16::from_le_bytes([ico[0], ico[1]]) != 0 || ico[2] != 1 {
        return None;
    }
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    if count == 0 || ico.len() < 6 + count * 16 {
        return None;
    }
    let mut images = Vec::with_capacity(count);
    for i in 0..count {
        let e = &ico[6 + i * 16..6 + (i + 1) * 16];
        let size = u32::from_le_bytes([e[8], e[9], e[10], e[11]]) as usize;
        let off = u32::from_le_bytes([e[12], e[13], e[14], e[15]]) as usize;
        if off + size > ico.len() {
            return None;
        }
        images.push(IcoImage {
            w: e[0],
            h: e[1],
            planes: u16::from_le_bytes([e[4], e[5]]),
            bitcount: u16::from_le_bytes([e[6], e[7]]),
            data: ico[off..off + size].to_vec(),
        });
    }

    // RT_GROUP_ICON 数据：ICONDIR + GRPICONDIRENTRY[]
    let mut grp = Vec::new();
    grp.extend_from_slice(&0u16.to_le_bytes()); // reserved
    grp.extend_from_slice(&1u16.to_le_bytes()); // type = icon
    grp.extend_from_slice(&(count as u16).to_le_bytes());
    for (idx, img) in images.iter().enumerate() {
        grp.push(img.w);
        grp.push(img.h);
        grp.push(0); // colorCount
        grp.push(0); // reserved
        grp.extend_from_slice(&img.planes.to_le_bytes());
        grp.extend_from_slice(&img.bitcount.to_le_bytes());
        grp.extend_from_slice(&(img.data.len() as u32).to_le_bytes());
        grp.extend_from_slice(&((idx as u16) + 1).to_le_bytes()); // nID
    }

    let mut res = vec![0u8; 32]; // 资源文件头：DataSize=0, HeaderSize=32, 其余为 0
    res[4] = 32;
    const RT_ICON: u16 = 3;
    const RT_GROUP_ICON: u16 = 14;
    for (idx, img) in images.iter().enumerate() {
        push_res_entry(&mut res, RT_ICON, (idx as u16) + 1, &img.data);
    }
    push_res_entry(&mut res, RT_GROUP_ICON, 1, &grp);
    Some(res)
}

fn push_res_entry(res: &mut Vec<u8>, ty: u16, name: u16, data: &[u8]) {
    res.extend_from_slice(&(data.len() as u32).to_le_bytes()); // DataSize
    res.extend_from_slice(&32u32.to_le_bytes()); // HeaderSize
    res.extend_from_slice(&(0xFFFFu32 | ((ty as u32) << 16)).to_le_bytes()); // Type（序号形式）
    res.extend_from_slice(&(0xFFFFu32 | ((name as u32) << 16)).to_le_bytes()); // Name（序号形式）
    res.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    res.extend_from_slice(&0x1030u16.to_le_bytes()); // MemoryFlags
    res.extend_from_slice(&1033u16.to_le_bytes()); // LanguageId（en-US）
    res.extend_from_slice(&0u32.to_le_bytes()); // Version
    res.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    res.extend_from_slice(data);
    while res.len() % 4 != 0 {
        res.push(0);
    }
}