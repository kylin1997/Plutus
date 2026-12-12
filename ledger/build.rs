fn main() {
    println!("cargo:rerun-if-changed=apple/CloudKit.m");
    if std::env::var_os("CARGO_FEATURE_CLOUDKIT").is_some()
        && std::env::var("CARGO_CFG_TARGET_VENDOR").as_deref() == Ok("apple")
    {
        cc::Build::new()
            .file("apple/CloudKit.m")
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .flag("-Wno-deprecated-declarations")
            .compile("plutus_cloud");
        println!("cargo:rustc-link-lib=framework=CloudKit");
        println!("cargo:rustc-link-lib=framework=Foundation");
    }
}
