//! Locate the repository `data/` directory (cwd -> crate manifest -> exe ancestors).

use std::path::{Path, PathBuf};

fn looks_like_data(dir: &Path) -> bool {
    dir.join("fixtures").join("truth-radar-v1.json").is_file()
        || dir.join("assets-ledger.csv").is_file()
        || dir.join("README.md").is_file()
}

/// `data/` 根目录解析：
/// 1. 当前工作目录下的 `data/`（diff/bench 工作目录里放了 data 副本时命中）；
/// 2. 编译期 `CARGO_MANIFEST_DIR/../../data`（cargo test / 源码仓）；
/// 3. 可执行文件向上最多 5 层的 `data/`（target/release/standard-radar.exe → 仓库根）。
pub fn data_root() -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let cand = cwd.join("data");
    if looks_like_data(&cand) {
        return cand;
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let cand = manifest.join("..").join("..").join("data");
    if looks_like_data(&cand) {
        return cand;
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut cur = exe.parent().map(|p| p.to_path_buf());
        for _ in 0..5 {
            match cur {
                Some(dir) => {
                    let cand = dir.join("data");
                    if looks_like_data(&cand) {
                        return cand;
                    }
                    cur = dir.parent().map(|p| p.to_path_buf());
                }
                None => break,
            }
        }
    }
    cwd.join("data")
}
