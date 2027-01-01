//! Puts the icon into the program for Windows, where Explorer and the taskbar look for it.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=icon/Shaku.ico");
    // The linker of Visual C++ takes resources as they are; the one of GNU does not.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let out = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("icon.res");
        std::fs::write(&out, resources(&std::fs::read("icon/Shaku.ico").unwrap())).unwrap();
        println!("cargo:rustc-link-arg-bins={}", out.display());
    }
}

/// A `.res` file with the pictures of an `.ico` file, and the list of them that Windows chooses from.
fn resources(ico: &[u8]) -> Vec<u8> {
    const ICON: u16 = 3;
    const GROUP_ICON: u16 = 14;
    let mut out = vec![];
    add(&mut out, 0, 0, &[]); // every .res file begins with an empty one
    let mut list = ico[..6].to_vec();
    for (e, id) in ico[6..].chunks(16).take(ico[4] as usize).zip(1u16..) {
        let n = |i: usize| u32::from_le_bytes(e[i..i + 4].try_into().unwrap()) as usize;
        add(&mut out, ICON, id, &ico[n(12)..][..n(8)]);
        // The same entry, with the number of the picture instead of its place in the file.
        list.extend(&e[..12]);
        list.extend(id.to_le_bytes());
    }
    add(&mut out, GROUP_ICON, 1, &list);
    out
}

fn add(out: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes()); // length of this head
    for v in [0xffff, kind, 0xffff, id, 0, 0, 0, 0, 0, 0, 0, 0] {
        out.extend(v.to_le_bytes());
    }
    out.extend(data);
    out.resize(out.len().next_multiple_of(4), 0);
}
