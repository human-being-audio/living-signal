use std::path::Path;

fn main() {
    let vendor = Path::new("vendor");
    let sdk = vendor.join("public.sdk/source");
    let mut b = cc::Build::new();
    b.cpp(true)
        .std("c++17")
        .include(vendor)
        .define(if std::env::var("PROFILE").as_deref() == Ok("release") { "RELEASE" } else { "DEVELOPMENT" }, "1")
        .flag("-fobjc-arc")
        .flag("-Wno-unused-parameter")
        .warnings(false);
    for f in [
        "vst/hosting/module.cpp",
        "vst/hosting/module_mac.mm",
        "vst/hosting/hostclasses.cpp",
        "vst/hosting/plugprovider.cpp",
        "vst/hosting/connectionproxy.cpp",
        "vst/hosting/pluginterfacesupport.cpp",
        "vst/utility/stringconvert.cpp",
        "common/commoniids.cpp",
        "common/commonstringconvert.cpp",
        "common/threadchecker_mac.mm",
    ] {
        b.file(sdk.join(f));
    }
    for f in ["coreiids.cpp", "funknown.cpp"] {
        b.file(vendor.join("pluginterfaces/base").join(f));
    }
    b.file("src/remote.mm").compile("spike_shim");
    for f in ["Cocoa", "QuartzCore", "ScreenCaptureKit", "CoreMedia", "CoreVideo"] {
        println!("cargo:rustc-link-lib=framework={f}");
    }
    println!("cargo:rerun-if-changed=src/shim.mm");
    println!("cargo:rerun-if-changed=src/remote.mm");
    println!("cargo:rerun-if-changed=build.rs");
}
