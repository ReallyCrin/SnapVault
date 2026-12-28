use std::{env, fs, path::{Path, PathBuf}, process::Command};

fn has_rc(path: &Path) -> bool { path.is_file() }

fn resource_compiler() -> PathBuf {
    if let Some(path) = env::var_os("NEXUS_RC") {
        return PathBuf::from(path);
    }
    if let Some(path) = env::var_os("PATH").and_then(|p|
        env::split_paths(&p).map(|d| d.join("rc.exe")).find(|p| has_rc(p))
    ) { return path; }
    let host = if cfg!(target_arch = "aarch64") {"arm64"} else {"x64"};
    let base = env::var_os("WindowsSdkDir").map(PathBuf::from).or_else(||
        env::var_os("ProgramFiles(x86)").map(|p| Path::new(&p).join("Windows Kits").join("10"))
    ).expect("Windows SDK required for Nexus icon/version resources");
    let mut candidates: Vec<_> = fs::read_dir(base.join("bin")).into_iter().flatten().flatten()
        .filter_map(|e| {
            let version=e.file_name().to_string_lossy().split('.').map(str::parse::<u32>).collect::<Result<Vec<_>,_>>().ok()?;
            let rc=e.path().join(host).join("rc.exe");
            has_rc(&rc).then_some((version,rc))
        }).collect();
    candidates.sort_by(|a,b| a.0.cmp(&b.0));
    candidates.pop().map(|(_,p)|p).expect("Install the Windows 10/11 SDK (rc.exe), or set NEXUS_RC to its resource compiler.")
}
fn main() {
    for input in ["packaging/Nexus.rc","packaging/Nexus.manifest","assets/nexus.ico"] {
        println!("cargo:rerun-if-changed={input}");
    }
    println!("cargo:rerun-if-env-changed=NEXUS_RC");
    if env::var("CARGO_CFG_TARGET_OS").as_deref()!=Ok("windows") {return;}
    let out=PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("Nexus.res");
    let rc=resource_compiler();
    let status=Command::new(&rc)
        .args(["/nologo","/fo"]).arg(&out).arg("packaging/Nexus.rc")
        .status().unwrap_or_else(|e|panic!("Could not run {}: {e}",rc.display()));
    assert!(status.success(),"Windows resource compilation failed");
    println!("cargo:rustc-link-arg-bin=Nexus={}",out.display());
}
