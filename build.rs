//! The tray and Explorer use the same small Perch mark. Build the icon at
//! each required pixel size so the portable executable needs no asset files.
use std::{env, fs, path::PathBuf};

fn icon(n: usize) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let mut colors = [0u32; 4];
            for i in 0..16 {
                let x = (x as f64 + (i % 4) as f64 / 4. + 0.125) * 32. / n as f64;
                let y = (y as f64 + (i / 4) as f64 / 4. + 0.125) * 32. / n as f64;
                let dx = ((x - 16.).abs() - 8.).max(0.);
                let dy = ((y - 16.).abs() - 8.).max(0.);
                if dx * dx + dy * dy > 64. {
                    continue;
                }
                let stem = (8.0..12.5).contains(&x) && (6.5..25.5).contains(&y);
                let d = (x - 16.7).max(0.).powi(2) + (y - 13.5).powi(2);
                let ring = x >= 12.5 && (7.6..=49.).contains(&d);
                let dot = (x - 22.9).powi(2) + (y - 23.7).powi(2) <= 7.1;
                let px = if dot {
                    [105, 229, 180]
                } else if stem || ring {
                    [210, 192, 255]
                } else {
                    [26, 24, 40]
                };
                for k in 0..3 {
                    colors[k] += px[k];
                }
                colors[3] += 1;
            }
            for c in &colors[..3] {
                rgba.push((c / colors[3].max(1)) as u8)
            }
            rgba.push((colors[3] * 255 / 16) as u8);
        }
    }
    rgba
}
fn dib(n: usize, rgba: &[u8]) -> Vec<u8> {
    let mut bytes = vec![];
    for num in [
        40,
        n as u32,
        (2 * n) as u32,
        (32 << 16) | 1,
        0,
        (4 * n * n) as u32,
        0,
        0,
        0,
        0,
    ] {
        bytes.extend(num.to_le_bytes());
    }
    for line in rgba.chunks_exact(n * 4).rev() {
        for pos in line.as_chunks::<4>().0 {
            bytes.extend([pos[2], pos[1], pos[0], pos[3]])
        }
    }
    bytes.resize(bytes.len() + n.div_ceil(32) * 4 * n, 0);
    bytes
}
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let sizes = [16usize, 20, 24, 32, 40, 48, 64, 128, 256];
    let mut directory = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut data = vec![];
    for size in sizes {
        let image = icon(size);
        if size == 32 {
            fs::write(out.join("tray.rgba"), &image).unwrap()
        }
        let pixels = dib(size, &image);
        directory.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        directory.extend((pixels.len() as u32).to_le_bytes());
        directory.extend(((6 + 16 * sizes.len() + data.len()) as u32).to_le_bytes());
        data.extend(pixels);
    }
    let icon = out.join("Perch.ico");
    directory.extend(data);
    fs::write(&icon, directory).unwrap();
    let rc = out.join("Perch.rc");
    let version = env!("CARGO_PKG_VERSION");
    let numbers = version.replace('.', ",");
    let path = icon.to_string_lossy().replace('\\', "/");
    let resources = format!(
        r#"
1 ICON "{path}"
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
FILEOS 0x40004
FILETYPE 1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "FileDescription", "Perch for Windows\0"
            VALUE "FileVersion", "{version}\0"
            VALUE "OriginalFilename", "Perch.exe\0"
            VALUE "ProductName", "Perch\0"
            VALUE "ProductVersion", "{version}\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END"#
    );
    fs::write(&rc, resources).unwrap();
    embed_resource::compile_for(rc, ["perch"], embed_resource::NONE)
        .manifest_required()
        .expect("Windows SDK resource compiler");
}
