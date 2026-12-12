//! Supervised worker execution and serialized actor turns, kept together because actor
//! handlers run as workers and workers may call actors. Persistence remains an ordinary
//! captured Helix function.
use crate::vm::effects::host::{EffectHost, ServerPolicy};
use crate::vm::effects::failure::{fault, Failure};
use crate::model::{Value, Function, Vm, Status, string as s};
use std::{sync::{Arc, atomic::Ordering}, time::Duration};
use tokio::{task::JoinSet, time::Instant};
use crate::graph::http::validate_function;
use crate::graph::http::{definition, Definition};
use std::collections::{BTreeMap, BTreeSet};
use tokio::sync::{mpsc, oneshot};

/// A request worker inherits the server's grants but neither serves, reads stdin, reports
/// progress nor sets the exit code. The exhaustive destructuring makes every new grant a
/// compile error here until it is decided.
pub(super) fn worker_host(parent: &EffectHost) -> EffectHost {
    let EffectHost {
        read_roots, write_roots, env_names, commands, secret_files, command_policy, cancellation,
        cancellation_signal, http_origins, ssh_targets, ssh_control_dir, allow_stdout, allow_time,
        allow_random, args, fixed_time, random_seed, libraries,
        command_progress: _, listen_addresses: _, server_policy: _, server_progress: _,
        allow_stdin: _, exit_code: _,
    } = parent;
    EffectHost {
        read_roots: read_roots.clone(), write_roots: write_roots.clone(), env_names: env_names.clone(),
        commands: commands.clone(), secret_files: secret_files.clone(), command_policy: command_policy.clone(),
        cancellation: cancellation.clone(), cancellation_signal: *cancellation_signal,
        http_origins: http_origins.clone(), ssh_targets: ssh_targets.clone(),
        ssh_control_dir: ssh_control_dir.clone(), allow_stdout: *allow_stdout, allow_time: *allow_time,
        allow_random: *allow_random, args: args.clone(), fixed_time: *fixed_time, random_seed: *random_seed, libraries: libraries.clone(),
        ..EffectHost::default()
    }
}
pub(super) fn invoke(function: Arc<Function>, args: Vec<Value>, promises: &[Value]) -> Result<Vm, String> {
    validate_function(&function,args.len())?;
    let mut vm = Vm::invoke(function, args);
    for promise in promises { vm = vm.with_promise_value(promise.clone())?; }
    Ok(vm)
}
pub(super) async fn execute(mut vm: Vm, mut host: EffectHost, deadline: Instant, actors: Option<Arc<Actors>>, owner: Option<String>) -> Result<Value, String> {
    loop {
        if host.cancelled() || Instant::now() >= deadline { return Err("worker cancelled or deadline exceeded".into()); }
        // Bounded quanta let transport and other workers progress even on one core.
        for _ in 0..128 {
            if !matches!(vm.status(), Status::Ready | Status::Running) { break; }
            vm = vm.step();
        }
        match vm.status() {
            Status::Finished => return vm.result.clone().ok_or("missing worker result".into()),
            Status::Error => return Err(vm.state_string()),
            Status::Signaled => {
                let Some(request) = vm.pending_effect() else { return Err("worker interrupted".into()) };
                if request.operation == "actor_call" {
                    let result = if !vm.can_dispatch_effect("actor_call") {
                        Err(fault("promise", "actor calls violate worker promise"))
                    } else if let Some(actors) = &actors {
                        match request.payload["name"].as_str() {
                            Some(name) => actors.call(owner.as_deref(),name,Value::from_yaml(&request.payload["message"]),deadline).await
                                .and_then(|value| value.plain_yaml().ok_or_else(|| fault("type", "actor reply must be ordinary data"))),
                            None => Err(fault("type", "actor call requires a name")),
                        }
                    } else { Err(fault("actor", "actors unavailable outside server workers")) };
                    vm = vm.resolve_effect(result);
                } else if matches!(request.operation.as_str(), "stdin" | "exit" | "http_serve") {
                    vm = vm.resolve_effect(Err(fault("effect", "operation forbidden in supervised worker")));
                } else {
                    // Keep the worker's capacity until any started blocking action settles.
                    (vm, host) = tokio::task::spawn_blocking(move || {
                        host.resolve_pending(&mut vm);
                        (vm, host)
                    }).await.map_err(|why| why.to_string())?;
                }
            }
            _ => tokio::task::yield_now().await,
        }
    }
}

type Answer = Result<Value, (String, String)>;
struct Message { value: Value, answer: oneshot::Sender<Answer> }
pub(super) struct Actors {
    mailboxes: BTreeMap<String, mpsc::Sender<Message>>,
    pub(super) stopping: std::sync::atomic::AtomicBool,
    waits: std::sync::Mutex<BTreeMap<String, String>>,
}
impl Actors {
    pub(super) async fn call(&self, owner: Option<&str>, target: &str, value: Value, deadline: Instant) -> Answer {
        let Some(mailbox) = self.mailboxes.get(target) else { return Err(fault("actor", "unknown actor")) };
        if let Some(owner) = owner {
            let mut waits = self.waits.lock().map_err(|_| fault("actor", "actor wait graph unavailable"))?;
            let mut next = target;
            let mut seen = BTreeSet::new();
            while seen.insert(next.to_owned()) {
                if next == owner { return Err(fault("actor", "cyclic actor wait")); }
                let Some(target) = waits.get(next) else { break };
                next = target;
            }
            waits.insert(owner.into(), target.into());
        }
        let (answer, receive) = oneshot::channel();
        let sent = mailbox.try_send(Message { value, answer }).map_err(|error| match error {
            mpsc::error::TrySendError::Full(_) => fault("actor", "actor mailbox overflow"),
            mpsc::error::TrySendError::Closed(_) => fault("actor", "actor unavailable until restart"),
        });
        let result = match sent {
            Err(error) => Err(error),
            Ok(()) => match tokio::time::timeout_at(deadline, receive).await {
                Ok(Ok(result)) => result,
                Ok(Err(_)) => Err(fault("actor", "actor unavailable until restart")),
                Err(_) => Err(fault("actor", "actor reply deadline exceeded; transition outcome may be uncertain")),
            },
        };
        if let Some(owner) = owner { self.waits.lock().unwrap().remove(owner); }
        result
    }
}

pub(super) async fn start(options: &Value, parent_promises: &[Value], host: &EffectHost, policy: &ServerPolicy,
    tasks: &mut JoinSet<()>) -> Result<Arc<Actors>, Failure> {
    let Value::Hash(options) = options else { unreachable!() };
    let definitions = match options.get(&s("actors")) {
        Some(Value::Hash(definitions)) => definitions.iter().map(|(k,v)| (k.as_str().unwrap().to_owned(),v.clone())).collect::<Vec<_>>(),
        _ => Vec::new(),
    };
    if definitions.len() > policy.actors { return Err(fault("resource", "actor capacity exceeded")); }
    let mut mailboxes = BTreeMap::new();
    let mut pending = Vec::new();
    for (name, value) in definitions {
        let definition: Definition = definition(&value).map_err(|why| fault("type",&why))?;
        let mut state = definition.initial;
        let mut promises = parent_promises.to_vec();
        if let Some(promise) = definition.promise { promises.push(promise); }
        if let Some(initialize) = definition.initialize {
            let machine = invoke(initialize,vec![state],&promises).map_err(|why| fault("promise", &why))?;
            state = execute(machine,worker_host(host),Instant::now()+Duration::from_millis(policy.deadline_ms),None,None).await
                .map_err(|why| fault("actor", &why))?;
            if state.plain_yaml().is_none() { return Err(fault("type", "loaded actor state must be ordinary data")); }
        }
        let (send, receive_messages) = mpsc::channel(policy.mailbox);
        mailboxes.insert(name.clone(),send);
        pending.push((name,state,definition.receive,promises,receive_messages,worker_host(host)));
    }
    let actors = Arc::new(Actors { mailboxes, waits: Default::default(), stopping: Default::default() });
    for (name,mut state,receive,promises,mut messages,host) in pending {
        let actors = actors.clone(); let policy = policy.clone();
        tasks.spawn(async move {
            loop {
                if actors.stopping.load(Ordering::Relaxed) && messages.is_empty() { break; }
                let message = tokio::select! {
                    message = messages.recv() => match message { Some(message) => message, None => break },
                    _ = tokio::time::sleep(Duration::from_millis(10)) => {
                        if host.cancelled() { break; }
                        continue;
                    }
                };
                let result = match invoke(receive.clone(),vec![state.clone(),message.value],&promises) {
                    Err(why) => Err(why),
                    Ok(vm) => execute(vm,worker_host(&host),Instant::now()+Duration::from_millis(policy.deadline_ms),Some(actors.clone()),Some(name.clone())).await,
                }.and_then(|value| {
                    let Value::Hash(fields) = value else { return Err("actor turn must return state and reply".into()) };
                    if fields.len() != 2 { return Err("actor turn must return exactly state and reply".into()); }
                    let next = fields.get(&s("state")).filter(|v| v.plain_yaml().is_some()).cloned().ok_or("actor state must be ordinary data")?;
                    let reply = fields.get(&s("reply")).filter(|v| v.plain_yaml().is_some()).cloned().ok_or("actor reply must be ordinary data")?;
                    Ok((next,reply))
                });
                match result {
                    Ok((next,reply)) => { state = next; let _ = message.answer.send(Ok(reply)); },
                    Err(why) => {
                        messages.close();
                        let _ = message.answer.send(Err(fault("actor", &why)));
                        while let Some(message) = messages.recv().await {
                            let _ = message.answer.send(Err(fault("actor", "actor unavailable until restart")));
                        }
                        break;
                    }
                }
            }
        });
    }
    Ok(actors)
}
