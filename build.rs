fn main() {
    // Yalnızca kısa ömürlü süreçlerin kullandığı kütüphaneler gerekince yüklenir; küçük ada onları hiç taşımaz.
    for d in [
        "d3d11", "mfplat", "mfreadwrite", "winhttp", "pdh", "iphlpapi", "dxva2", "version", "bcrypt",
    ] {
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:{d}.dll");
    }
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    embed_resource::compile("assets/app.rc", embed_resource::NONE)
        .manifest_required()
        .unwrap();
}
