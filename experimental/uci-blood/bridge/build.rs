// Links what test.sh built. UCI_BRIDGE_LINK is "static" or "dylib".
fn main() {
    println!("cargo:rerun-if-env-changed=UCI_BRIDGE_LIB");
    println!("cargo:rerun-if-env-changed=UCI_BRIDGE_LINK");
    let dir =
        std::env::var("UCI_BRIDGE_LIB").expect("run ./test.sh, which builds the Blood library");
    let kind = std::env::var("UCI_BRIDGE_LINK").expect("UCI_BRIDGE_LINK is static or dylib");
    println!("cargo:rerun-if-changed={dir}");
    println!("cargo:rustc-link-search=native={dir}");
    println!("cargo:rustc-link-lib={kind}=uci_c");
    if kind == "dylib" {
        println!("cargo:rustc-link-arg=-Wl,-rpath,{dir}");
    }
}
