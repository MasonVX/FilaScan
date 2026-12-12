fn main() {
    println!("cargo:rerun-if-changed=../core/ui");
    slint_build::compile_with_config(
        "../core/ui/appwindow.slint",
        slint_build::CompilerConfiguration::new()
            .embed_resources(slint_build::EmbedResourcesKind::EmbedForSoftwareRenderer),
    )
    .expect("compile the FilaScan device UI");
}
