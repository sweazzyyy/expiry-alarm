fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "ExpiryAlarm");
        res.set("FileDescription", "Expiry Alarm");
        // Common Controls 6 нужны меню трея и диалогам, без них exe может не запуститься.
        res.set_manifest(include_str!("assets/app.manifest"));
        res.compile().expect("не удалось встроить иконку");
    }
}
