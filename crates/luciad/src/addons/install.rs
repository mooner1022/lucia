//! 패키지 설치(제안 addons.md 4.3의 1): 선언을 확인하고 설치본 디렉터리에 읽기 전용으로 복사한 뒤 검토 대기로 남긴다.
//!
//! 호스트의 디렉터리나 zip에서만 받는다(관리 화면 업로드는 두지 않는다). 링크는 따라가지 않고 받지 않는다.

use std::io::Read as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::Utc;
use lucia_store::Store;
use sha2::{Digest as _, Sha256};

use super::manifest::{self, Manifest};

/// 패키지 크기와 파일 수 상한 [제안].
pub const MAX_BYTES: u64 = 20 * 1024 * 1024;
pub const MAX_FILES: usize = 2000;

/// 복사하지 않는 것(만든 찌꺼기).
fn skipped(name: &str) -> bool {
    matches!(
        name,
        ".git" | "__pycache__" | ".DS_Store" | ".pytest_cache" | ".mypy_cache"
    ) || name.ends_with(".pyc")
}

/// 설치한 결과.
#[derive(Debug, Clone)]
pub struct Installed {
    pub manifest: Manifest,
    pub dir: PathBuf,
    pub hash: String,
}

/// `<root>/<id>/versions/<version>`.
pub fn version_dir(root: &Path, id: &str, version: &str) -> PathBuf {
    root.join(id).join("versions").join(version)
}

/// `<root>/<id>/data`.
pub fn data_dir(root: &Path, id: &str) -> PathBuf {
    root.join(id).join("data")
}

/// 디렉터리나 zip에서 설치한다. 저장소에는 검토 대기로 남는다(켜지 않는다).
pub fn install(root: &Path, store: &Arc<Mutex<Store>>, source: &Path) -> Result<Installed, String> {
    std::fs::create_dir_all(root).map_err(|e| format!("{}: {e}", root.display()))?;
    set_mode(root, 0o700);
    let meta =
        std::fs::symlink_metadata(source).map_err(|e| format!("{}: {e}", source.display()))?;
    if meta.file_type().is_symlink() {
        return Err("링크는 받지 않는다. 실제 디렉터리나 zip을 준다".into());
    }
    // zip이면 임시 디렉터리에 푼다.
    let incoming = root
        .join(".incoming")
        .join(uuid::Uuid::new_v4().simple().to_string());
    let src_dir = if meta.is_file() {
        unzip(source, &incoming)?;
        incoming.clone()
    } else {
        source.to_path_buf()
    };
    let result = install_dir(root, store, &src_dir);
    if incoming.exists() {
        remove_tree(&incoming);
    }
    result
}

fn install_dir(root: &Path, store: &Arc<Mutex<Store>>, src: &Path) -> Result<Installed, String> {
    let m = manifest::load(src)?;
    let files = collect(src)?;
    let hash = hash_files(src, &files)?;
    let dest = version_dir(root, &m.id, &m.version);
    {
        let s = store.lock().expect("store lock");
        // 쓰는 판과 같은 번호는 저장소가 거절한다. 그 전에 디렉터리를 건드리지 않게 먼저 본다.
        if let Ok(versions) = s.addon_versions(&m.id)
            && versions
                .iter()
                .any(|v| v.version == m.version && v.status != "review")
        {
            return Err(format!(
                "{} {}은(는) 이미 설치되어 쓰고 있다. 판 번호(version)를 올려서 설치한다",
                m.id, m.version
            ));
        }
    }
    if dest.exists() {
        remove_tree(&dest);
    }
    std::fs::create_dir_all(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    for rel in &files {
        let from = src.join(rel);
        let to = dest.join(rel);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        std::fs::copy(&from, &to).map_err(|e| format!("{}: {e}", from.display()))?;
    }
    // 데이터 디렉터리(애드온이 쓰는 곳).
    let data = data_dir(root, &m.id);
    std::fs::create_dir_all(&data).map_err(|e| format!("{}: {e}", data.display()))?;
    set_mode(&data, 0o700);
    seal(&dest);
    store
        .lock()
        .expect("store lock")
        .addon_install(
            &m.id,
            &m.version,
            &dest.to_string_lossy(),
            &hash,
            &m.to_json(),
            Utc::now(),
        )
        .map_err(|e| e.to_string())?;
    Ok(Installed {
        manifest: m,
        dir: dest,
        hash,
    })
}

/// 디렉터리의 파일(상대 경로, 정렬). 링크·특수 파일은 거절한다.
fn collect(src: &Path) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    let mut total = 0u64;
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        let dir = src.join(&rel);
        let entries = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| e.to_string())?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if skipped(&name) {
                continue;
            }
            let ty = entry.file_type().map_err(|e| e.to_string())?;
            let path = rel.join(&name);
            if ty.is_symlink() {
                return Err(format!("링크는 받지 않는다: {}", path.display()));
            } else if ty.is_dir() {
                stack.push(path);
            } else if ty.is_file() {
                total += entry.metadata().map_err(|e| e.to_string())?.len();
                out.push(path);
            } else {
                return Err(format!("보통 파일이 아니다: {}", path.display()));
            }
            if out.len() > MAX_FILES {
                return Err(format!("파일이 {MAX_FILES}개를 넘는다"));
            }
            if total > MAX_BYTES {
                return Err(format!("패키지가 {} MB를 넘는다", MAX_BYTES >> 20));
            }
        }
    }
    out.sort();
    Ok(out)
}

/// 파일들의 sha256(경로와 내용을 차례로).
fn hash_files(src: &Path, files: &[PathBuf]) -> Result<String, String> {
    let mut h = Sha256::new();
    for rel in files {
        h.update(rel.to_string_lossy().as_bytes());
        h.update([0]);
        let bytes = std::fs::read(src.join(rel)).map_err(|e| e.to_string())?;
        h.update((bytes.len() as u64).to_le_bytes());
        h.update(&bytes);
    }
    Ok(manifest::hex(&h.finalize()))
}

/// zip을 푼다. 경로는 안쪽으로만, 링크는 받지 않는다.
fn unzip(zip_path: &Path, dest: &Path) -> Result<(), String> {
    let file = std::fs::File::open(zip_path).map_err(|e| format!("{}: {e}", zip_path.display()))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("zip: {e}"))?;
    if archive.len() > MAX_FILES {
        return Err(format!("파일이 {MAX_FILES}개를 넘는다"));
    }
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let mut total = 0u64;
    // 모든 파일이 한 디렉터리 안에 있으면(흔한 zip 모양) 그 디렉터리를 뿌리로 본다.
    let names: Vec<String> = (0..archive.len())
        .filter_map(|i| {
            archive
                .by_index(i)
                .ok()
                .and_then(|f| f.name().ok().map(|n| n.into_owned()))
        })
        .collect();
    let strip = common_root(&names);
    for i in 0..archive.len() {
        let mut f = archive.by_index(i).map_err(|e| format!("zip: {e}"))?;
        let name = f
            .name()
            .map_err(|e| format!("zip 안의 이름: {e}"))?
            .into_owned();
        if f.is_symlink() {
            return Err(format!("zip 안의 링크는 받지 않는다: {name}"));
        }
        let rel = match &strip {
            Some(prefix) => name
                .strip_prefix(prefix.as_str())
                .unwrap_or(&name)
                .to_owned(),
            None => name.clone(),
        };
        if rel.is_empty() {
            continue;
        }
        let rel_path = Path::new(&rel);
        if rel_path.is_absolute()
            || rel_path
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err(format!("zip 안의 경로가 바깥을 가리킨다: {name}"));
        }
        let out = dest.join(rel_path);
        if f.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        total += f.size();
        if total > MAX_BYTES {
            return Err(format!("패키지가 {} MB를 넘는다", MAX_BYTES >> 20));
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut bytes = Vec::with_capacity(f.size() as usize);
        f.by_ref()
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("zip: {e}"))?;
        std::fs::write(&out, bytes).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn common_root(names: &[String]) -> Option<String> {
    let first = names.first()?.split('/').next()?.to_owned();
    if first.is_empty() || first == manifest::FILE {
        return None;
    }
    let prefix = format!("{first}/");
    names
        .iter()
        .all(|n| n.starts_with(&prefix) || *n == first)
        .then_some(prefix)
}

fn set_mode(path: &Path, mode: u32) {
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
}

/// 설치본을 읽기 전용으로(파일 0444, 디렉터리 0555).
fn seal(dir: &Path) {
    walk(dir, &mut |p, is_dir| {
        set_mode(p, if is_dir { 0o555 } else { 0o444 })
    });
}

/// 읽기 전용으로 만든 디렉터리도 지운다(먼저 쓰기를 연다).
pub fn remove_tree(dir: &Path) {
    walk(dir, &mut |p, is_dir| {
        if is_dir {
            set_mode(p, 0o700);
        }
    });
    let _ = std::fs::remove_dir_all(dir);
}

/// 디렉터리 안을 위에서 아래로 돈다(디렉터리는 안보다 먼저). 링크는 따라가지 않는다.
fn walk(dir: &Path, f: &mut dyn FnMut(&Path, bool)) {
    let Ok(meta) = std::fs::symlink_metadata(dir) else {
        return;
    };
    if meta.file_type().is_symlink() {
        return;
    }
    if meta.is_dir() {
        // 안을 읽으려면 먼저 열어야 할 수 있다(지울 때).
        f(dir, true);
        if let Ok(entries) = std::fs::read_dir(dir) {
            for e in entries.flatten() {
                walk(&e.path(), f);
            }
        }
        // 봉인할 때는 안을 다 바꾼 뒤 디렉터리를 닫아야 하므로 한 번 더 부른다.
        f(dir, true);
    } else {
        f(dir, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 시험이 끝나면 지우는 임시 디렉터리.
    struct Tmp(PathBuf);
    impl Tmp {
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            remove_tree(&self.0);
        }
    }
    mod tempfile {
        pub fn tempdir() -> std::io::Result<super::Tmp> {
            let p =
                std::env::temp_dir().join(format!("lucia-addon-{}", uuid::Uuid::new_v4().simple()));
            std::fs::create_dir_all(&p)?;
            Ok(super::Tmp(p))
        }
    }

    fn pkg(dir: &Path, version: &str) {
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("addon.toml"),
            format!(
                "id = \"echo\"\nname = \"에코\"\nversion = \"{version}\"\nabout = \"시험\"\nentry = \"main.py\"\n\n[[tool]]\nname = \"echo.say\"\ndescription = \"말한다\"\neffect = \"read\"\n"
            ),
        )
        .unwrap();
        std::fs::write(dir.join("main.py"), "print('x')\n").unwrap();
        std::fs::write(dir.join("src/helper.py"), "X = 1\n").unwrap();
        std::fs::create_dir_all(dir.join("__pycache__")).unwrap();
        std::fs::write(dir.join("__pycache__/a.pyc"), "zz").unwrap();
    }

    #[test]
    fn installs_read_only_copy_and_records_review() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src-pkg");
        pkg(&src, "0.1.0");
        let root = tmp.path().join("addons");
        let store = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
        let got = install(&root, &store, &src).unwrap();
        assert_eq!(got.manifest.id, "echo");
        assert!(got.dir.join("main.py").is_file());
        assert!(got.dir.join("src/helper.py").is_file());
        assert!(
            !got.dir.join("__pycache__").exists(),
            "찌꺼기는 복사하지 않는다"
        );
        let mode = std::fs::metadata(got.dir.join("main.py"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o444);
        let v = store.lock().unwrap().addon_versions("echo").unwrap();
        assert_eq!(v[0].status, "review");
        assert_eq!(v[0].hash, got.hash);
        // 같은 내용은 같은 해시.
        let again = install(&root, &store, &src).unwrap();
        assert_eq!(again.hash, got.hash);
        remove_tree(&got.dir);
        assert!(!got.dir.exists(), "읽기 전용이어도 지운다");
    }

    #[test]
    fn rejects_symlinks_and_bad_zip_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("p");
        pkg(&src, "1");
        std::os::unix::fs::symlink("/etc/passwd", src.join("leak")).unwrap();
        let store = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
        let err = install(&tmp.path().join("a"), &store, &src).unwrap_err();
        assert!(err.contains("링크"), "{err}");

        // zip: 한 디렉터리 안에 담긴 패키지는 풀어서 받는다, 바깥을 가리키는 경로는 거절한다.
        let zpath = tmp.path().join("p.zip");
        {
            let f = std::fs::File::create(&zpath).unwrap();
            let mut z = zip::ZipWriter::new(f);
            let opt: zip::write::SimpleFileOptions = Default::default();
            let toml = std::fs::read_to_string(src.join("addon.toml")).unwrap();
            for (name, body) in [
                ("echo/addon.toml", toml.as_str()),
                ("echo/main.py", "x = 1\n"),
            ] {
                z.start_file(name, opt).unwrap();
                std::io::Write::write_all(&mut z, body.as_bytes()).unwrap();
            }
            z.finish().unwrap();
        }
        let got = install(&tmp.path().join("b"), &store, &zpath).unwrap();
        assert!(got.dir.join("main.py").is_file());

        let evil = tmp.path().join("evil.zip");
        {
            let f = std::fs::File::create(&evil).unwrap();
            let mut z = zip::ZipWriter::new(f);
            let opt: zip::write::SimpleFileOptions = Default::default();
            z.start_file("../x.py", opt).unwrap();
            z.finish().unwrap();
        }
        assert!(install(&tmp.path().join("c"), &store, &evil).is_err());
    }
}
