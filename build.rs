fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=assets/visionmouse.ico");
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon("assets/visionmouse.ico")
        .set("ProductName", "VisionMouse");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
        resource.set_windres_path("windres").set_ar_path("ar");
    }
    resource.compile()
}
