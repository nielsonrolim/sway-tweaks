//! Gravar o arquivo do app sem nunca deixar um config que o Sway recuse.
//!
//! 1. escreve `.<nome>.new` na mesma pasta (o `include …/config.d/*` não lê arquivos com ponto na frente);
//! 2. confere esse arquivo com o Sway (`sway -C -c`): as linhas do app já passaram pelo
//!    [`crate::file::Tweaks::set`], e isto pega o que mudar entre versões do Sway;
//! 3. troca pelo `rename`, que é atômico na mesma pasta.

use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use crate::file::Tweaks;

#[derive(Debug)]
pub enum SaveError {
    Io(std::io::Error),
    /// O Sway recusou o arquivo; o texto é a saída dele.
    Invalid(String),
}

/// Grava `tweaks` em `path`. Um `path` que é um link (para um repositório de dotfiles, por exemplo) continua
/// link: grava-se no arquivo para onde ele aponta.
pub fn save(path: &Path, tweaks: &Tweaks, validate: impl Fn(&Path) -> Result<(), String>) -> Result<(), SaveError> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(SaveError::Io)?;
    }
    let path = match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => std::fs::canonicalize(path).map_err(SaveError::Io)?,
        _ => path.to_path_buf(),
    };
    let new = temporary(&path);
    let text = tweaks.render();
    let check = |text: &str| {
        write_synced(&new, text.as_bytes()).map_err(SaveError::Io)?;
        validate(&new).map_err(SaveError::Invalid)
    };
    let result = check(&text)
        .or_else(|error| match (&error, without_class(&text)) {
            (SaveError::Invalid(_), Some(rest)) => check(&rest).map_err(|_| error),
            _ => Err(error),
        })
        .and_then(|()| std::fs::rename(&new, &path).map_err(SaveError::Io));
    if result.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    result
}

/// O texto sem as regras por `class`, se ele tem alguma: um Sway compilado sem o XWayland não conhece esse
/// critério e recusa o arquivo.
fn without_class(text: &str) -> Option<String> {
    let class = |line: &&str| line.starts_with("for_window [class=");
    text.lines().any(|l| class(&l)).then(|| text.lines().filter(|l| !class(l)).map(|l| format!("{l}\n")).collect())
}

fn write_synced(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut file = std::fs::File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// `.40-sway-tweaks.conf.new`, ao lado do arquivo.
pub fn temporary(path: &Path) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!(".{name}.new"))
}

/// Roda o `sway -C -c <path>` por `run`. O Sway 1.10 cria o backend e o socket Wayland antes de ler o
/// config, e na saída pela conferência deixa o `wayland-N` e o lock dele para trás (conferido num
/// contêiner). Por isso ele roda com o backend headless e o pixman (nunca aninhado na sessão), sem as
/// variáveis da sessão, e num `XDG_RUNTIME_DIR` próprio dentro de `scratch_parent`, apagado no fim.
pub fn check_with(
    path: &Path,
    scratch_parent: &Path,
    run: impl FnOnce(&mut std::process::Command) -> std::io::Result<std::process::Output>,
) -> Result<(), String> {
    let runtime = scratch_parent.join(format!(".sway-tweaks-check-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&runtime);
    std::fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(&runtime)
        .map_err(|e| format!("{}: {e}", runtime.display()))?;
    let mut command = std::process::Command::new("sway");
    command
        .env("XDG_RUNTIME_DIR", &runtime)
        .env("WLR_BACKENDS", "headless")
        .env("WLR_RENDERER", "pixman")
        .env("WLR_LIBINPUT_NO_DEVICES", "1")
        .env_remove("SWAYSOCK")
        .env_remove("I3SOCK")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("DISPLAY")
        .arg("-C")
        .arg("-c")
        .arg(path);
    let output = run(&mut command);
    let _ = std::fs::remove_dir_all(&runtime);
    let output = output.map_err(|e| format!("sway: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

/// O conferidor de verdade. A pasta temporária fica dentro do `XDG_RUNTIME_DIR` da sessão (curto, como o
/// caminho de um socket precisa, e só do usuário), ou na pasta temporária do sistema sem ele.
pub fn sway_validate(path: &Path) -> Result<(), String> {
    let parent = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    check_with(path, &parent, |command| command.output())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Key;

    /// Uma pasta temporária, apagada no fim do teste.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let dir = std::env::temp_dir().join(format!("sway-tweaks-save-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            Scratch(dir)
        }

        fn file(&self) -> PathBuf {
            self.0.join("config.d").join("40-sway-tweaks.conf")
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn tweaks() -> Tweaks {
        let mut t = Tweaks::default();
        t.set(Key::GapsInner, "8").unwrap();
        t
    }

    #[test]
    fn the_temporary_is_hidden_from_the_include_glob() {
        assert_eq!(temporary(Path::new("/c/config.d/40-sway-tweaks.conf")), Path::new("/c/config.d/.40-sway-tweaks.conf.new"));
    }

    #[test]
    fn a_valid_file_replaces_the_old_one_and_the_folder_is_created() {
        let scratch = Scratch::new("ok");
        let path = scratch.file();
        let checked = std::cell::RefCell::new(None);
        save(&path, &tweaks(), |p| {
            *checked.borrow_mut() = Some((p.to_path_buf(), std::fs::read_to_string(p).unwrap()));
            Ok(())
        })
        .unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), tweaks().render());
        assert_eq!(checked.take(), Some((temporary(&path), tweaks().render())));
        assert!(!temporary(&path).exists());
    }

    #[test]
    fn a_file_the_sway_refuses_leaves_the_old_one_alone() {
        let scratch = Scratch::new("refused");
        let path = scratch.file();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "old\n").unwrap();
        let err = save(&path, &tweaks(), |_| Err("Error on line 3".into())).unwrap_err();
        assert!(matches!(err, SaveError::Invalid(ref text) if text == "Error on line 3"), "{err:?}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "old\n");
        assert!(!temporary(&path).exists());
    }

    #[test]
    fn a_sway_without_xwayland_gets_the_file_without_the_class_rules() {
        let scratch = Scratch::new("no-class");
        let path = scratch.file();
        let mut t = tweaks();
        t.add_opaque_app("mpv").unwrap();
        let no_class = |p: &Path| match std::fs::read_to_string(p).unwrap().contains("[class=") {
            true => Err("Token 'class' is not recognized".to_string()),
            false => Ok(()),
        };
        save(&path, &t, no_class).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("[class="), "{text}");
        assert_eq!(Tweaks::parse(&text), t);
        // Outro erro continua recusando, com o texto do primeiro
        let err = save(&path, &t, |_| Err("Error on line 3".into())).unwrap_err();
        assert!(matches!(err, SaveError::Invalid(ref text) if text == "Error on line 3"), "{err:?}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn a_linked_file_keeps_its_link_and_the_target_changes() {
        let scratch = Scratch::new("link");
        let path = scratch.file();
        let target = scratch.0.join("dotfiles").join("tweaks.conf");
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&target, "old\n").unwrap();
        std::os::unix::fs::symlink(&target, &path).unwrap();
        save(&path, &tweaks(), |_| Ok(())).unwrap();
        assert!(std::fs::symlink_metadata(&path).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), tweaks().render());
        assert!(!temporary(&target).exists());
    }

    #[test]
    fn the_check_runs_in_a_runtime_folder_of_its_own_that_is_removed() {
        let scratch = Scratch::new("runtime");
        std::fs::create_dir_all(&scratch.0).unwrap();
        let conf = scratch.0.join("c.conf");
        std::fs::write(&conf, "").unwrap();
        let seen = std::cell::RefCell::new(None);
        let result = check_with(&conf, &scratch.0, |command| {
            let envs: Vec<(String, Option<String>)> = command
                .get_envs()
                .map(|(k, v)| (k.to_string_lossy().into(), v.map(|v| v.to_string_lossy().into())))
                .collect();
            let runtime = envs.iter().find(|(k, _)| k == "XDG_RUNTIME_DIR").and_then(|(_, v)| v.clone()).unwrap();
            assert!(Path::new(&runtime).is_dir());
            std::fs::write(Path::new(&runtime).join("wayland-1"), "").unwrap();
            *seen.borrow_mut() = Some((runtime, envs));
            Ok(std::process::Output { status: std::os::unix::process::ExitStatusExt::from_raw(0), stdout: vec![], stderr: vec![] })
        });
        assert!(result.is_ok());
        let (runtime, envs) = seen.take().unwrap();
        assert!(Path::new(&runtime).starts_with(&scratch.0));
        assert!(!Path::new(&runtime).exists(), "a pasta ficou");
        for gone in ["SWAYSOCK", "WAYLAND_DISPLAY", "DISPLAY", "I3SOCK"] {
            assert!(envs.contains(&(gone.to_string(), None)), "{gone}");
        }
        assert!(envs.contains(&("WLR_BACKENDS".into(), Some("headless".into()))));
    }
}
