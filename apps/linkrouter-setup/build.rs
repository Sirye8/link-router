//! Embeds the icon, and the release zip named by LINKROUTER_SETUP_ZIP.
//! tools/package.ps1 sets it; a plain build embeds nothing.

fn main() {
    println!("cargo:rerun-if-changed=../../assets");
    println!("cargo:rerun-if-env-changed=LINKROUTER_SETUP_ZIP");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("payload.zip");
    match std::env::var("LINKROUTER_SETUP_ZIP") {
        Ok(zip) => {
            println!("cargo:rerun-if-changed={zip}");
            std::fs::copy(&zip, &out).expect("LINKROUTER_SETUP_ZIP could not be read");
        }
        Err(_) => std::fs::write(&out, b"").unwrap(),
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("../../assets/icon.ico", "1").set("ProductName", "Link Router").set("FileDescription", "Link Router setup");
        res.compile().expect("the icons could not be embedded");
    }
}
