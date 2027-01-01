fn main() {
    // The one piece Android needs in Java, compiled here because cargo-apk builds none.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        java();
    }
    // Embed the icon and version info into the Windows executable.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "OpenView");
        res.set("FileDescription", "OpenView chart viewer");
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") && !cfg!(windows) {
            res.set_toolkit_path("/usr/bin").set_windres_path("x86_64-w64-mingw32-windres").set_ar_path("x86_64-w64-mingw32-ar");
        }
        res.compile().expect("Windows resources");
    }
}

fn java() {
    let sources = ["GoogleSignIn", "TextPrompt", "Updater"].map(|c| format!("android/java/com/jasonpieterk/openview/{c}.java"));
    for source in &sources {
        println!("cargo:rerun-if-changed={source}");
    }
    let sdk = std::env::var("ANDROID_HOME").expect("ANDROID_HOME");
    let out = std::env::var("OUT_DIR").expect("OUT_DIR");
    let newest = |dir: &str| {
        let mut all: Vec<_> = std::fs::read_dir(format!("{sdk}/{dir}")).expect(dir).flatten().map(|e| e.path()).collect();
        all.sort();
        all.pop().expect(dir)
    };
    let jar = newest("platforms").join("android.jar");
    let run = |c: &mut std::process::Command| assert!(c.status().expect("Java tools").success(), "{c:?}");
    run(std::process::Command::new("javac").args(["--release", "8", "-d", &out, "-classpath"]).arg(&jar).args(&sources));
    run(std::process::Command::new(newest("build-tools").join("d8"))
        .args(["--min-api", "26", "--output", &out, "--lib"])
        .arg(&jar)
        .args(["GoogleSignIn", "TextPrompt", "Updater"].map(|c| format!("{out}/com/jasonpieterk/openview/{c}.class"))));
}
