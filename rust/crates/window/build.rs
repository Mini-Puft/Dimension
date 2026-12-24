//! The icon and the version Windows shows for Dimension.exe.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    {
        let icon = "../../../packaging/dimension.ico";
        println!("cargo:rerun-if-changed={icon}");
        let mut about = winresource::WindowsResource::new();
        about.set_icon(icon).set("ProductName", "Dimension").set("FileDescription", "Dimension").set("OriginalFilename", "Dimension.exe");
        about.compile().expect("the resource compiler comes with the build tools of Visual Studio");
    }
}
