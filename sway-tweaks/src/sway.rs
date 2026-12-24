//! Conversar com o Sway em uso pelo `swaymsg` e executar os passos da organização automática.

use std::path::Path;
use std::process::Command;

use sway_tweaks_logic::apply::harmless;
use sway_tweaks_logic::autotiling::{wait_gone, Step};
use sway_tweaks_logic::model::valid_name;

/// O erro de um resultado, se não é inofensivo.
fn error(result: &serde_json::Value) -> Option<String> {
    let failed = result.get("success").and_then(|s| s.as_bool()) != Some(true);
    let error = || result.get("error").and_then(|e| e.as_str()).unwrap_or("?").to_string();
    failed.then(error).filter(|e| !harmless(e))
}

/// Os erros de uma resposta do `swaymsg -r` (uma lista com um resultado por comando), sem os inofensivos.
pub fn errors_in(reply: &str) -> Vec<String> {
    match serde_json::from_str::<Vec<serde_json::Value>>(reply) {
        Ok(results) => results.iter().filter_map(error).collect(),
        Err(_) => vec![reply.trim().to_string()],
    }
}

fn swaymsg(text: &str) -> std::io::Result<std::process::Output> {
    Command::new("swaymsg").arg("-r").arg("--").arg(text).output()
}

/// Roda um comando do Sway; devolve os erros dele.
pub fn command(text: &str) -> Vec<String> {
    match swaymsg(text) {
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

/// Roda os comandos na ordem. Os seguidos que mudam janelas abertas (`[critério] …`) vão numa mensagem só: um de
/// cada vez, a tela mostraria os valores do meio.
pub fn commands(texts: &[String]) -> Vec<String> {
    let window = |text: &String| text.starts_with('[');
    texts.chunk_by(|a, b| window(a) && window(b)).flat_map(|run| together(run).unwrap_or_else(|| run.iter().flat_map(|t| command(t)).collect())).collect()
}

/// Os erros da lista mandada de uma vez, ou None se é um comando só ou se o Sway parou no meio dela (um comando que ele
/// não entende, como o `[class=…]` sem o XWayland): aí vai um de cada vez.
fn together(run: &[String]) -> Option<Vec<String>> {
    if run.len() < 2 {
        return None;
    }
    let reply = String::from_utf8_lossy(&swaymsg(&run.join("; ")).ok()?.stdout).into_owned();
    errors_of(run, &reply)
}

/// Os erros da resposta à lista, cada um com o seu comando, ou None se falta algum resultado.
fn errors_of(run: &[String], reply: &str) -> Option<Vec<String>> {
    let results: Vec<serde_json::Value> = serde_json::from_str(reply).ok().filter(|r: &Vec<_>| r.len() == run.len())?;
    Some(run.iter().zip(&results).filter_map(|(text, result)| Some(format!("{text}: {}", error(result)?))).collect())
}

/// Os apps das janelas abertas (o `app_id`, ou a classe no XWayland), sem repetir e em ordem alfabética. Só os
/// nomes que uma regra do app aceita.
pub fn open_apps() -> Vec<String> {
    Command::new("swaymsg").args(["-r", "-t", "get_tree"]).output().map(|o| apps_in(&String::from_utf8_lossy(&o.stdout))).unwrap_or_default()
}

fn apps_in(tree: &str) -> Vec<String> {
    let mut names = std::collections::BTreeSet::new();
    let mut nodes = vec![serde_json::from_str::<serde_json::Value>(tree).unwrap_or_default()];
    while let Some(mut node) = nodes.pop() {
        let name = node["app_id"].as_str().or_else(|| node["window_properties"]["class"].as_str());
        names.extend(name.filter(|n| valid_name(n)).map(String::from));
        for list in ["nodes", "floating_nodes"] {
            if let serde_json::Value::Array(children) = node[list].take() {
                nodes.extend(children);
            }
        }
    }
    names.into_iter().collect()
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
    fn an_error_of_a_batch_names_its_command() {
        let run = ["[all] opacity 0.9".to_string(), "[app_id=a] opacity 1.5".to_string()];
        let reply = r#"[{"success":true},{"success":false,"error":"opacity float invalid"}]"#;
        assert_eq!(errors_of(&run, reply).unwrap(), ["[app_id=a] opacity 1.5: opacity float invalid"]);
        // O Sway parou no meio, ou não respondeu
        assert_eq!((errors_of(&run, r#"[{"success":false}]"#), errors_of(&run, "")), (None, None));
    }

    #[test]
    fn the_open_apps_come_from_every_level_of_the_tree() {
        let tree = r#"{"type":"root","nodes":[{"type":"workspace","app_id":null,
            "nodes":[{"app_id":"mpv","nodes":[]},{"nodes":[{"app_id":"foot"},{"app_id":"foot"}]},{"app_id":"a \"b"}],
            "floating_nodes":[{"app_id":null,"window_properties":{"class":"Gimp"}},{"window_properties":{"class":"VirtualBox Manager"}}]}]}"#;
        assert_eq!(apps_in(tree), ["Gimp", "VirtualBox Manager", "foot", "mpv"]);
        assert!(apps_in("").is_empty());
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
