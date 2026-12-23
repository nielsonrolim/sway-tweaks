//! Conversar com o Sway em uso pelo `swaymsg` e executar os passos da organização automática.

use std::path::Path;
use std::process::Command;

use sway_tweaks_logic::apply::harmless;
use sway_tweaks_logic::autotiling::{wait_gone, Step};

/// Os erros de uma resposta do `swaymsg -r` (uma lista com um resultado por comando), sem os inofensivos.
pub fn errors_in(reply: &str) -> Vec<String> {
    let Ok(serde_json::Value::Array(results)) = serde_json::from_str::<serde_json::Value>(reply) else {
        return vec![reply.trim().to_string()];
    };
    results
        .iter()
        .filter(|r| r.get("success").and_then(|s| s.as_bool()) != Some(true))
        .map(|r| r.get("error").and_then(|e| e.as_str()).unwrap_or("?").to_string())
        .filter(|e| !harmless(e))
        .collect()
}

/// Roda um comando do Sway; devolve os erros dele.
pub fn command(text: &str) -> Vec<String> {
    match Command::new("swaymsg").arg("-r").arg("--").arg(text).output() {
        Ok(output) => {
            let reply = String::from_utf8_lossy(&output.stdout);
            if reply.trim().is_empty() {
                vec![format!("{text}: {}", String::from_utf8_lossy(&output.stderr).trim())]
            } else {
                errors_in(&reply).into_iter().map(|e| format!("{text}: {e}")).collect()
            }
        }
        Err(e) => vec![format!("swaymsg: {e}")],
    }
}

pub fn commands(texts: &[String]) -> Vec<String> {
    texts.iter().flat_map(|t| command(t)).collect()
}

/// SIGTERM e espera o processo sumir (até 1 s). Um processo que já não existe conta como parado.
fn stop(pid: u32) -> Result<(), String> {
    let pid_t = libc::pid_t::try_from(pid).map_err(|_| format!("pid {pid}"))?;
    // SAFETY: só manda um sinal; o PID veio do /proc, do mesmo usuário e da mesma sessão
    if unsafe { libc::kill(pid_t, libc::SIGTERM) } != 0 {
        let error = std::io::Error::last_os_error();
        return if error.raw_os_error() == Some(libc::ESRCH) { Ok(()) } else { Err(format!("autotiling ({pid}): {error}")) };
    }
    if wait_gone(Path::new("/proc"), pid, std::time::Duration::from_secs(1)) {
        Ok(())
    } else {
        Err(format!("autotiling ({pid}): still running after SIGTERM"))
    }
}

/// Os passos do `autotiling::plan`, em ordem; depois de cada SIGTERM, espera o processo sumir, e para tudo se
/// ele não sumir.
pub fn run_steps(steps: &[Step]) -> Vec<String> {
    let mut errors = Vec::new();
    for step in steps {
        match step {
            Step::Run { program, args } => match Command::new(program).args(args).status() {
                Ok(status) if status.success() => {}
                Ok(status) => errors.push(format!("{program}: {status}")),
                Err(e) => errors.push(format!("{program}: {e}")),
            },
            Step::Swaymsg(text) => errors.extend(command(text)),
            Step::Kill(pid) => {
                if let Err(error) = stop(*pid) {
                    // O passo seguinte (o sway-autotiling) não inicia outro com este vivo: parar aqui e dizer
                    errors.push(error);
                    break;
                }
            }
        }
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_failures_are_errors() {
        assert!(errors_in(r#"[{"success":true}]"#).is_empty());
        assert!(errors_in(r#"[{"success":false,"parse_error":false,"error":"No matching node."}]"#).is_empty());
        assert_eq!(
            errors_in(r#"[{"success":true},{"success":false,"parse_error":true,"error":"Unknown/invalid command 'x'"}]"#),
            ["Unknown/invalid command 'x'"]
        );
        assert_eq!(errors_in("not json"), ["not json"]);
    }

    #[test]
    fn a_process_that_is_already_gone_counts_as_stopped() {
        // Um PID livre: o maior possível não existe
        assert_eq!(stop(4_194_303), Ok(()));
    }

    #[test]
    fn a_process_that_ignores_sigterm_stops_the_steps() {
        let mut child = std::process::Command::new("sh")
            .args(["-c", "trap '' TERM; sleep 5"])
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(200));
        let errors = run_steps(&[Step::Kill(child.id()), Step::Swaymsg("exec never-run".into())]);
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("still running"), "{errors:?}");
    }
}
