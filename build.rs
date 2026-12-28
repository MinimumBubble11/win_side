fn main() {
    println!("cargo:rerun-if-changed=resources/win-side.rc");
    println!("cargo:rerun-if-changed=resources/win-side.manifest");
    println!("cargo:rerun-if-changed=resources/win-side.ico");
    let _ = embed_resource::compile("resources/win-side.rc", embed_resource::NONE);
}
