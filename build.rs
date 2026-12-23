fn main() {
    println!("cargo:rerun-if-changed=assets/orbit.ico");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("assets/orbit.ico").set("ProductName", "Orbit").set("FileDescription", "Orbit");
    r.compile().expect("Windows resource compiler (part of the Windows SDK)");
}
