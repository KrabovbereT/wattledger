fn main() {
    println!("cargo:rerun-if-changed=assets/wattledger.rc");
    println!("cargo:rerun-if-changed=assets/wattledger.ico");
    // вшиваем assets/wattledger.ico как иконку exe
    let res = embed_resource::compile("assets/wattledger.rc", embed_resource::NONE);
    match res {
        embed_resource::CompilationResult::Ok | embed_resource::CompilationResult::NotWindows => {}
        other => panic!("embed_resource не смог встроить иконку: {other}"),
    }
}
