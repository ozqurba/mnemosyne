//! Locked cases (M20): a case kept as one encrypted file, `<root>/<slug>.mnemo`.
//!
//! The file is the case folder as a tar archive, encrypted with age and a passphrase (scrypt).
//! Opening it unpacks the folder into a private working folder (on Linux in
//! `$XDG_RUNTIME_DIR`, which lives in memory), and the app works there as on any case. What
//! changed is written back to the encrypted file every minute and when the case closes; then
//! the working folder is removed. The file before the last save stays as `<slug>.mnemo.bak`.
//! A working folder left behind (a crash, a power cut) is newer than the file: opening the case
//! again picks it up and saves it.

use age::secrecy::SecretString;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

pub type Res<T> = Result<T, String>;

pub const EXT: &str = "mnemo";
/// Shortest passphrase accepted. Long sentences beat clever words.
pub const MIN_PASS: usize = 10;

pub fn locked_file(root: &Path, slug: &str) -> PathBuf {
    root.join(format!("{slug}.{EXT}"))
}

/// Slugs of the locked cases under root.
pub fn list_locked(root: &Path) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            n.strip_suffix(&format!(".{EXT}")).filter(|s| !s.is_empty() && !s.starts_with('.')).map(String::from)
        })
        .collect();
    out.sort();
    out
}

/// Where open locked cases live: private to this user, in memory where the system allows.
pub fn work_root() -> PathBuf {
    let base = std::env::var_os("MNEMOSYNE_WORK")
        .map(PathBuf::from)
        .or_else(|| if cfg!(target_os = "linux") { std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("mnemosyne-open")) } else { None })
        .unwrap_or_else(|| std::env::temp_dir().join(format!("mnemosyne-open-{}", whoami())));
    base
}

fn whoami() -> String {
    std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_else(|_| "user".into()).chars().filter(|c| c.is_ascii_alphanumeric()).collect()
}

fn private_dir(p: &Path) -> Res<()> {
    fs::create_dir_all(p).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(p, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn work_dir(slug: &str) -> PathBuf {
    work_root().join(slug)
}

fn recipient(pass: &SecretString) -> age::scrypt::Recipient {
    #[allow(unused_mut)]
    let mut r = age::scrypt::Recipient::new(pass.clone());
    #[cfg(test)]
    r.set_work_factor(4); // fast in tests only; real files take about a second to open
    r
}

/// Encrypt `dir` into `file` (written beside it, then renamed; the old one becomes .bak).
pub fn pack(dir: &Path, file: &Path, pass: &SecretString) -> Res<()> {
    let part = file.with_extension(format!("{EXT}.part"));
    {
        let f = fs::File::create(&part).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            f.set_permissions(fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
        }
        let out = BufWriter::new(f);
        let r = recipient(pass);
        let enc = age::Encryptor::with_recipients(std::iter::once(&r as &dyn age::Recipient)).map_err(|e| e.to_string())?;
        let w = enc.wrap_output(out).map_err(|e| e.to_string())?;
        let mut tar = tar::Builder::new(w);
        tar.follow_symlinks(false);
        tar.append_dir_all(".", dir).map_err(|e| format!("Could not pack the case: {e}"))?;
        let w = tar.into_inner().map_err(|e| e.to_string())?;
        let mut out = w.finish().map_err(|e| e.to_string())?;
        out.flush().map_err(|e| e.to_string())?;
        out.into_inner().map_err(|e| e.to_string())?.sync_all().map_err(|e| e.to_string())?;
    }
    if file.exists() {
        fs::rename(file, file.with_extension(format!("{EXT}.bak"))).map_err(|e| e.to_string())?;
    }
    fs::rename(&part, file).map_err(|e| e.to_string())
}

fn decryptor(file: &Path, pass: &SecretString) -> Res<impl Read> {
    let f = BufReader::new(fs::File::open(file).map_err(|e| e.to_string())?);
    let d = age::Decryptor::new(f).map_err(|e| format!("Not a locked case: {e}"))?;
    let id = age::scrypt::Identity::new(pass.clone());
    d.decrypt(std::iter::once(&id as &dyn age::Identity)).map_err(|e| match e {
        age::DecryptError::DecryptionFailed | age::DecryptError::NoMatchingKeys => "Wrong passphrase".to_string(),
        e => e.to_string(),
    })
}

/// Is this the passphrase? (Reads only the file's header.)
pub fn check(file: &Path, pass: &SecretString) -> Res<()> {
    let mut r = decryptor(file, pass)?;
    let mut b = [0u8; 1];
    r.read(&mut b).map_err(|e| e.to_string())?;
    Ok(())
}

/// Decrypt `file` into `dest` (made empty first, private to this user).
pub fn unpack(file: &Path, pass: &SecretString, dest: &Path) -> Res<()> {
    let r = decryptor(file, pass)?;
    if dest.exists() {
        fs::remove_dir_all(dest).map_err(|e| e.to_string())?;
    }
    private_dir(dest)?;
    let mut a = tar::Archive::new(r);
    // `unpack` refuses entries that point outside dest ("..", absolute paths).
    a.unpack(dest).map_err(|e| format!("The locked case is damaged: {e}"))?;
    if !dest.join("mnemosyne.db").exists() {
        return Err("The locked file holds no case".into());
    }
    Ok(())
}

/// Changes since the last save show as a different number: names, sizes and times of the files.
pub fn signature(dir: &Path) -> u64 {
    fn walk(d: &Path, h: &mut std::collections::hash_map::DefaultHasher) {
        let Ok(rd) = fs::read_dir(d) else { return };
        let mut es: Vec<_> = rd.flatten().collect();
        es.sort_by_key(|e| e.file_name());
        for e in es {
            let Ok(m) = e.metadata() else { continue };
            e.file_name().hash(h);
            if m.is_dir() {
                walk(&e.path(), h);
            } else {
                m.len().hash(h);
                m.modified().ok().hash(h);
            }
        }
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    walk(dir, &mut h);
    h.finish()
}

/// Copy a folder (for "Remove the lock": from the working folder back to the cases folder).
pub fn copy_dir(from: &Path, to: &Path) -> Res<()> {
    fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for e in fs::read_dir(from).map_err(|e| e.to_string())?.flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        let t = e.file_type().map_err(|e| e.to_string())?;
        if t.is_dir() {
            copy_dir(&src, &dst)?;
        } else if t.is_file() {
            fs::copy(&src, &dst).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// "Remove the lock": copy the working folder to `dest` (a plain case), then remove the
/// working folder, the encrypted file and its backup. `dest` must not exist yet.
pub fn unlock_into(work: &Path, file: &Path, dest: &Path) -> Res<()> {
    if dest.exists() {
        return Err(format!("{} exists already", dest.display()));
    }
    if let Err(e) = copy_dir(work, dest) {
        let _ = fs::remove_dir_all(dest);
        return Err(e);
    }
    let _ = fs::remove_dir_all(work);
    fs::remove_file(file).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(file.with_extension(format!("{EXT}.bak")));
    Ok(())
}

/// The folder of a case for programs outside the app (browser extension, `mnemo push`):
/// a plain case, or a locked one that is open now.
pub fn case_dir(root: &Path, slug: &str) -> Option<PathBuf> {
    if slug.is_empty() || slug.contains(['/', '\\']) || slug.starts_with('.') {
        return None;
    }
    [root.join(slug), work_dir(slug)].into_iter().find(|d| d.join("mnemosyne.db").exists())
}

pub fn secret(s: String) -> SecretString {
    SecretString::from(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_open_save_and_wrong_passphrase() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("cases");
        let c = crate::db::Case::create(&root, "Secret case").unwrap();
        let note = c.add_note("hidden words").unwrap();
        let photo = c.add_photo(b"\x89PNG pixels", "png", "", "paste").unwrap();
        c.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
        drop(c);

        let pass = secret("correct horse battery".into());
        let file = locked_file(&root, "secret-case");
        pack(&root.join("secret-case"), &file, &pass).unwrap();
        let raw = fs::read(&file).unwrap();
        assert!(raw.starts_with(b"age-encryption.org/v1"));
        assert!(!raw.windows(12).any(|w| w == b"hidden words"), "nothing readable in the file");
        assert_eq!(list_locked(&root), vec!["secret-case"]);

        assert_eq!(check(&file, &secret("wrong passphrase!".into())).unwrap_err(), "Wrong passphrase");
        check(&file, &pass).unwrap();

        let work = t.path().join("work").join("secret-case");
        unpack(&file, &pass, &work).unwrap();
        let c = crate::db::Case::open(&work).unwrap();
        assert_eq!(c.card(note.id).unwrap().text, "hidden words");
        assert!(work.join("shots").join(Path::new(&photo.path).file_name().unwrap()).exists());

        // A change, saved: the old file stays as .bak, the new one has it.
        let before = signature(&work);
        c.add_note("second").unwrap();
        c.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
        assert_ne!(signature(&work), before);
        pack(&work, &file, &pass).unwrap();
        assert!(file.with_extension("mnemo.bak").exists());
        let again = t.path().join("again");
        unpack(&file, &pass, &again).unwrap();
        assert_eq!(crate::db::Case::open(&again).unwrap().cards().unwrap().len(), 3);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(fs::metadata(&again).unwrap().permissions().mode() & 0o777, 0o700);
        }

        // Back to a plain folder: the file, its backup and the working folder go.
        let plain = root.join("secret-case");
        fs::remove_dir_all(&plain).unwrap(); // case_lock removes the plain folder after locking
        assert!(unlock_into(&again, &file, &plain).is_ok());
        assert!(plain.join("mnemosyne.db").exists() && plain.join("MANIFEST.csv").exists());
        assert!(!file.exists() && !file.with_extension("mnemo.bak").exists() && !again.exists());
        assert_eq!(crate::db::Case::open(&plain).unwrap().cards().unwrap().len(), 3);
        assert!(list_locked(&root).is_empty());
        assert!(unlock_into(&work, &file, &plain).unwrap_err().contains("exists already"));
    }

    #[test]
    fn finds_open_locked_cases_and_refuses_odd_slugs() {
        let t = tempfile::tempdir().unwrap();
        std::env::set_var("MNEMOSYNE_WORK", t.path().join("w"));
        let root = t.path().join("r");
        crate::db::Case::create(&root, "plain").unwrap();
        assert_eq!(case_dir(&root, "plain"), Some(root.join("plain")));
        assert_eq!(case_dir(&root, "locked"), None);
        crate::db::Case::open(&work_dir("locked")).unwrap();
        assert_eq!(case_dir(&root, "locked"), Some(work_dir("locked")));
        assert_eq!(case_dir(&root, "../r/plain"), None);
        assert_eq!(case_dir(&root, ".hidden"), None);
    }
}
