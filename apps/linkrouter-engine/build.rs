//! Embeds the icons and version details into the program.

fn main() {
    println!("cargo:rerun-if-changed=../../assets");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("../../assets/icon.ico", "1")
            .set_icon_with_id("../../assets/tray.ico", "2")
            .set_icon_with_id("../../assets/tray-paused.ico", "3")
            .set("ProductName", "Link Router")
            .set("FileDescription", "Link Router engine");
        res.compile().expect("the icons could not be embedded");
    }
}
