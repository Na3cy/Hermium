//! Runs before Hermium is compiled. It puts the Hermium logo into hermium.exe,
//! so File Explorer, the taskbar and Task Manager show the wing icon.

fn main() {
    // Only rebuild the icon when the icon file changes.
    println!("cargo:rerun-if-changed=assets/hermium.ico");

    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("assets/hermium.ico");
    // The name in the file's properties. Code signing needs it to be the project's name.
    resource.set("ProductName", "Hermium");
    resource.set("FileDescription", "Hermium");
    if let Err(error) = resource.compile() {
        // A missing icon tool should not stop the build: the app still works without an icon.
        println!("cargo:warning=could not add the Hermium icon: {error}");
    }
}
