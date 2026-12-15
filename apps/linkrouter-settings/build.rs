//! Compiles the user interface and embeds the icon and version details.

fn main() {
    let config = slint_build::CompilerConfiguration::new().with_style("fluent".into());
    slint_build::compile_with_config("ui/app.slint", config).expect("the user interface has errors");
    println!("cargo:rerun-if-changed=../../assets");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("../../assets/icon.ico", "1")
            .set("ProductName", "Link Router")
            .set("FileDescription", "Link Router settings");
        res.compile().expect("the icons could not be embedded");
    }
}
