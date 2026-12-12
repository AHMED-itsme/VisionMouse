fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=assets/visionmouse.ico");
    println!("cargo:rerun-if-changed=src/directshow.cpp");
    cc::Build::new()
        .cpp(true)
        .cpp_link_stdlib(None)
        .flag_if_supported("-fno-exceptions")
        .flag_if_supported("-fno-rtti")
        .file("src/directshow.cpp")
        .compile("camera_bridge");
    for lib in ["strmiids", "oleaut32", "ole32"] {
        println!("cargo:rustc-link-lib={lib}");
    }
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon("assets/visionmouse.ico")
        .set("ProductName", "VisionMouse");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
        resource.set_windres_path("windres").set_ar_path("ar");
    }
    resource.compile()
}
