//! Caller-owned host capabilities. Source and saved state cannot grant authority.
#[path = "effects/failure.rs"]
mod failure;
#[cfg(feature = "http")]
#[path = "effects/http.rs"]
pub(crate) mod http;
use failure::{Reply, fault, io_fault};
#[cfg(not(feature = "http"))]
use failure::unavailable;
#[path = "effects/host.rs"]
mod host;
use host::{denied, object};
#[path = "effects/command.rs"]
mod command;
#[path = "effects/ssh.rs"]
mod ssh;
#[path = "effects/locks.rs"]
pub mod locks;
#[path = "effects/secrets.rs"]
mod secrets;
#[path = "effects/standard.rs"]
mod standard;
#[path = "effects/durable.rs"]
pub mod durable;
pub use host::{EffectHost, EffectLibrary, Libraries, ServerPolicy, ServerProgress, SshTarget};
pub use command::{CommandPolicy, CommandProgress, ProgressCallback};
use yaml_rust2::Yaml;
use crate::model::{Status, Vm};


impl EffectHost {
    /// Stop persistent SSH connections this host may have started; call once when the session ends.
    pub fn close_ssh_connections(&self) {
        if let Some(dir) = &self.ssh_control_dir { ssh::close_all(&self.ssh_targets, dir); }
    }
    pub fn run(&mut self, vm: &mut Vm) {
        loop {
            vm.run();
            if !self.resolve_pending(vm) { break; }
        }
    }
    /// Shared dispatch boundary for ephemeral and journaled controllers.
    fn resolve_pending(&mut self, vm: &mut Vm) -> bool {
        if vm.status() != Status::Signaled || vm.is_interrupted() { return false; }
        // Promise enforcement must happen before dispatch: an external action
        // cannot be rolled back when its reply exceeds a serialization budget.
        if vm.pending_effect().is_some_and(|request| !vm.can_dispatch_effect(&request.operation)) {
            *vm = vm.resolve_effect(Err(("promise".into(),
                "host dispatch is unavailable for promised machines".into())));
            return false;
        }
        let Some(request) = vm.pending_effect() else { return false; };
        if self.cancelled() {
            *vm = vm.signal(object([("kind", Yaml::String("cancelled".into()))]));
            return false;
        }
        let reply = if request.operation == "http_serve" {
            #[cfg(feature = "http")]
            { http::serve(self, vm) }
            #[cfg(not(feature = "http"))]
            { Err(unavailable("http", "http_serve")) }
        } else {
            self.handle_secret(request.id, &request.operation, &request.payload)
        };
        *vm = vm.resolve_effect(reply);
        true
    }

    /// Serve one operation through the registered host libraries; an unclaimed operation is a fault.
    fn handle_plain(&mut self, effect_id: u64, operation: &str, payload: &Yaml) -> Reply {
        let Some(handle) = self.libraries.serving(operation) else {
            return Err(fault("effect", &format!("unknown effect operation `{operation}`")));
        };
        handle(self, effect_id, operation, payload)
    }
}




