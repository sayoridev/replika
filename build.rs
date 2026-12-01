fn main() {
    println!("cargo:rerun-if-changed=packaging/replika.ico");

    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("packaging/replika.ico");
        res.set("CompanyName", "meoowchan");
        res.set("ProductName", "REPLIKA");
        res.set("FileDescription", "REPLIKA Application Launcher");
        if let Err(err) = res.compile() {
            eprintln!("cargo:warning=Failed to embed Windows icon: {err}");
        }
    }
}
