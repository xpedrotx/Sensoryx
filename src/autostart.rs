//! Início automático com o Windows, por uma tarefa agendada com privilégio máximo (o Sensoryx roda como administrador;
//! a tarefa evita um pedido de UAC a cada login).

use std::{ffi::c_void, mem::size_of_val};
use windows::{
    core::{Result, BSTR, PWSTR},
    Win32::{
        Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL},
        Security::{Authorization::ConvertSidToStringSidW, GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER},
        System::{
            Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED},
            TaskScheduler::*,
            Threading::{GetCurrentProcess, OpenProcessToken},
            Variant::VARIANT,
        },
    },
};

const TASK: &str = "Sensoryx";

/// Executa `f` numa thread só para isto. O Agendador de Tarefas é acessado por COM, e cada thread só pode usar COM de
/// um jeito: a da tela de configurações já escolheu o dela.
fn with_com<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| {
        let work = s.spawn(|| unsafe {
            let started = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let out = f();
            if started {
                CoUninitialize();
            }
            out
        });
        work.join().unwrap()
    })
}

/// Pasta raiz do Agendador de Tarefas.
fn tasks() -> Result<ITaskFolder> {
    unsafe {
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        let this_pc = VARIANT::default();
        service.Connect(&this_pc, &this_pc, &this_pc, &this_pc)?;
        service.GetFolder(&BSTR::from("\\"))
    }
}

/// A tarefa existe e está ativada? Devolve também a definição dela.
fn active_task() -> Option<String> {
    unsafe {
        let task = tasks().ok()?.GetTask(&BSTR::from(TASK)).ok()?;
        task.Enabled().ok()?.as_bool().then_some(())?;
        Some(task.Xml().ok()?.to_string())
    }
}

fn register(name: &str, xml: &str, mode: TASK_CREATION) -> Result<()> {
    let none = VARIANT::default();
    match unsafe { tasks()?.RegisterTask(&BSTR::from(name), &BSTR::from(xml), mode.0, &none, &none, TASK_LOGON_INTERACTIVE_TOKEN, &none) } {
        Err(e) if e.code().is_err() => Err(e),
        _ => Ok(()), // só validando, o Windows não devolve a tarefa, mesmo com sucesso
    }
}

/// Cria (ou refaz) a tarefa que abre este executável.
fn create() {
    if let (Ok(exe), Some(sid)) = (std::env::current_exe(), user_sid()) {
        let _ = register(TASK, &task_xml(&exe.display().to_string(), &sid), TASK_CREATE_OR_UPDATE);
    }
}

pub fn is_enabled() -> bool {
    with_com(|| active_task().is_some())
}

/// Liga ou desliga o início automático. Devolve o estado final.
pub fn set(enable: bool) -> bool {
    with_com(|| {
        if enable {
            create();
        } else if let Ok(folder) = tasks() {
            let _ = unsafe { folder.DeleteTask(&BSTR::from(TASK), 0) };
        }
        active_task().is_some()
    })
}

/// Refaz a tarefa criada por uma versão antiga (até a 0.1.2), que tinha os limites padrão do Windows. Só mexe na
/// tarefa que abre este mesmo executável, e não religa uma que o usuário desativou.
pub fn repair() {
    with_com(|| {
        if let (Ok(exe), Some(xml)) = (std::env::current_exe(), active_task()) {
            if has_old_limits(&xml, &exe.display().to_string()) {
                create();
            }
        }
    });
}

fn has_old_limits(xml: &str, exe: &str) -> bool {
    let (xml, exe) = (xml.to_lowercase(), escape(exe).to_lowercase());
    xml.contains(&exe) && !xml.contains("<executiontimelimit>pt0s</executiontimelimit>")
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Definição da tarefa. Com os limites padrão, o Windows encerraria o Sensoryx depois de 3 dias ligado e, num
/// notebook, nem o abriria fora da tomada: aqui eles são desligados. A prioridade 5 é a normal, a mesma de quando ele
/// é aberto à mão; a padrão das tarefas é menor e atrasaria o painel com o processador todo ocupado por um jogo.
fn task_xml(exe: &str, sid: &str) -> String {
    let exe = escape(exe);
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{sid}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{sid}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>5</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>"{exe}"</Command>
    </Exec>
  </Actions>
</Task>"#
    )
}

/// Identificação (SID) do usuário deste processo.
fn user_sid() -> Option<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let mut buf = [0u64; 32]; // TOKEN_USER seguido do SID (até 68 bytes), alinhado para ponteiros
        let mut len = 0;
        let read = GetTokenInformation(token, TokenUser, Some(buf.as_mut_ptr() as *mut c_void), size_of_val(&buf) as u32, &mut len);
        let _ = CloseHandle(token);
        read.ok()?;
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text).ok()?;
        let sid = text.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(text.0 as *mut c_void)));
        sid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Program Files\Jogos & Cia\sensoryx.exe";

    #[test]
    fn windows_accepts_the_task_definition() {
        let sid = user_sid().unwrap();
        assert!(sid.starts_with("S-1-5-"));
        // Só valida: nenhuma tarefa é criada.
        let check = |xml: &str| with_com(|| register("SensoryxTeste", xml, TASK_VALIDATE_ONLY));
        check(&task_xml(EXE, &sid)).unwrap();
        assert!(check("<Task>quebrado").is_err());
        assert!(check(&task_xml(EXE, &sid).replace("PT0S", "nunca")).is_err());
    }

    #[test]
    fn only_old_tasks_of_this_program_are_rebuilt() {
        let old = r#"<Settings><DisallowStartIfOnBatteries>true</DisallowStartIfOnBatteries></Settings><Exec><Command>"C:\PROGRAM FILES\Jogos &amp; Cia\sensoryx.exe"</Command></Exec>"#;
        assert!(has_old_limits(old, EXE));
        assert!(!has_old_limits(old, r"D:\teste\sensoryx.exe")); // tarefa de outra cópia
        assert!(!has_old_limits(&task_xml(EXE, "S-1-5-18"), EXE));
    }
}
