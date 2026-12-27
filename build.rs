fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "FeatherRPC");
        res.set("FileDescription", "Ultra-lightweight Discord Rich Presence client");
        res.set("CompanyName", "Kuber Bassi");
        if let Ok(ver) = std::env::var("CARGO_PKG_VERSION") {
            res.set("ProductVersion", &ver);
            res.set("FileVersion", &ver);
        }
        res.compile().expect("Failed to compile Windows icon resource");
    }
}
