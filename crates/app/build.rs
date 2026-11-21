//! Embeds the app icon in the Windows exe (shown in Explorer and on shortcuts).

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        #[cfg(windows)]
        {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("../../assets/icon.ico");
            res.set("FileDescription", "Branchwork");
            res.set("ProductName", "Branchwork");
            if let Err(e) = res.compile() {
                println!("cargo:warning=could not embed the exe icon: {e}");
            }
        }
    }
}
