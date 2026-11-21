//! Opt-in debug path for the Voidcrew "Weird Route" (`--force-weird-route`).
//!
//! This is a content-specific development aid, not engine behaviour: it builds a
//! `/mob/living/carbon/human` for the connecting client and launches a
//! `/datum/weird_route` for it once mapping is initialized. Nothing here runs
//! unless the flag is passed, and a DMB without those types just logs and skips.

use super::*;

/// Create an object from a DMB class path, running field initializers but not
/// `New`. `with_loc` mirrors `client.rs::new_mob`, which starts movables with a
/// null location before the engine places them.
fn make_object_path(vm: &Vm<'_>, path: &str, with_loc: bool) -> Option<(u32, Val)> {
    let class_id = vm.class_paths.iter().position(|p| p == path)? as u32;
    vm.class_defaults.get(class_id as usize)?;
    let mut fields: HashMap<u32, Val> = HashMap::new();
    let tag = vm.class_tags_rc.get(class_id as usize).copied().unwrap_or_else(|| class_type_tag(path));
    fields.insert(vm.type_field, Val { tag, data: class_id });
    if with_loc {
        fields.insert(vm.loc_id_spatial, Val::null());
    }
    let id = {
        let mut objects = vm.objects.borrow_mut();
        let id = objects.len() as u32;
        objects.push(ObjSlot { class_id, fields: fields.into(), created: alloc_creation_seq(&vm.world) });
        id
    };
    let object = Val::object(id);
    if let Err(error) = vm.run_initializers(class_id, object, 0) {
        eprintln!("[force] initializer error for {path}: {error}");
    }
    Some((class_id, object))
}

/// Pick any mapped turf for the forced mob. `client_view_target()` needs a loc
/// that resolves through the world grid; without it the world burst stays
/// deferred forever and DreamSeeker never installs a skin or opens a window.
fn find_spawn_turf(vm: &Vm<'_>) -> Option<u32> {
    let grid = vm.world.grid.borrow();
    let objects = vm.objects.borrow();
    for (&turf, _) in grid.positions.iter() {
        let slot = objects.get(turf as usize)?;
        if vm.class_paths.get(slot.class_id as usize)
            .is_some_and(|path| path.starts_with("/turf/"))
        {
            return Some(turf);
        }
    }
    None
}

/// Force the Voidcrew Weird Route on the client being created: a human mob is
/// bound to the client before `/client/New`, then a real `/datum/weird_route`
/// datum is constructed with that mob once login has bound `mob.client`.
pub(crate) fn force_weird_route(vm: &Vm<'_>, client: Val, login: &net::server::ClientLogin) -> Option<Val> {
    let (mob_class, mob) = make_object_path(vm, "/mob/living/carbon/human", true)?;
    if let Some(new) = vm.find_new_proc(mob_class)
        && let Err(error) = vm.call(new, Vec::new(), 0, mob)
    {
        eprintln!("[force] human New error: {error}");
    }
    if let Some(turf) = find_spawn_turf(vm) {
        // Go through `set_loc` so the turf's contents index and the map
        // journal see the mob, as any other move would.
        let frame = vm.standalone_frame(mob, 0);
        set_loc(&frame, mob.data, Val::object(turf));
        eprintln!("[force] placed human on turf object={turf}");
    } else {
        eprintln!("[force] no mapped turf for the forced human");
    }
    // `client_mob()` reuses an already-bound mob, so the built-in `/client/New`
    // parent will bind `mob.client` and call the mob's `Login()` for us.
    vm.set_field_by_name(client, "mob", mob);
    let text = |s: &str| Val { tag: 0x06, data: vm.alloc_string(s.to_owned()) };
    vm.set_field_by_name(mob, "key", text(&login.ckey));
    vm.set_field_by_name(mob, "ckey", text(&runtime::ckey(&login.ckey)));
    eprintln!("[force] created human mob object={} class={mob_class}", mob.data);
    Some(mob)
}

/// Finish the forced route after `/client/New` has run its built-in login.
pub(crate) fn launch_weird_route(vm: &Vm<'_>, client: Val, mob: Val) {
    // A sleeping `/client/New` may still be parked before its built-in `..()`;
    // make the binding explicit so `weird_route/New` never sees a null client.
    if vm.field_by_name(mob, "client").is_none_or(|v| v.tag != 0x29) {
        vm.set_field_by_name(mob, "client", client);
    }
    vm.set_field_by_name(client, "statobj", mob);
    vm.set_field_by_name(client, "eye", mob);

    let global_slot = |name: &str| {
        vm.var_names.iter().enumerate().find_map(|(slot, &id)| {
            vm.strings.get(id as usize).is_some_and(|s| s == name).then_some(slot)
        })
    };
    if env::var_os("RUSTYOND_FORCE_DEBUG").is_some() {
        let client_class = vm.objects.borrow().get(client.data as usize).map(|o| o.class_id);
        eprintln!("[force] client class={client_class:?} path={:?}",
            client_class.and_then(|c| vm.class_paths.get(c as usize)));
        for name in ["intended_direction", "next_move_dir_add", "next_move_dir_sub", "keys_held", "movement_keys"] {
            let id = vm.strings.iter().position(|s| s == name).map(|i| i as u32);
            let own = id.and_then(|id| vm.objects.borrow().get(client.data as usize)
                .and_then(|o| o.fields.get(&id).copied()));
            let default = id.and_then(|id| class_default_value(
                &vm.class_defaults,
                vm.class_tags_rc.as_slice(),
                client_class.unwrap_or(0),
                id,
            ));
            eprintln!("[force] client.{name} id={id:?} get={:?} own={own:?} default={default:?}",
                vm.field_by_name(client, name));
        }
        if let Some(slot) = global_slot("player_list") {
            eprintln!("[force] global player_list slot={slot} value={:?}",
                vm.globals.borrow().get(slot).copied());
        }
        if let Some(slot) = global_slot("SSmapping") {
            let mapping = vm.globals.borrow().get(slot).copied();
            eprintln!("[force] global SSmapping slot={slot} value={mapping:?}");
            if let Some(mapping) = mapping.filter(|v| v.tag == 0x29) {
                let objects = vm.objects.borrow();
                let obj = objects.get(mapping.data as usize);
                let class = obj.map(|o| o.class_id);
                eprintln!("[force] SSmapping class={:?} path={:?}", class,
                    class.and_then(|c| vm.class_paths.get(c as usize)));
                eprintln!("[force] SSmapping.initialized={:?} current_map={:?}",
                    vm.field_by_name(mapping, "initialized"),
                    vm.field_by_name(mapping, "current_map"));
                let z_id = vm.strings.iter().position(|s| s == "z_list").map(|i| i as u32);
                let z = z_id.and_then(|id| obj.and_then(|o| o.fields.get(&id).copied()));
                eprintln!("[force] SSmapping.z_list id={z_id:?} value={z:?}");
                if let Some(Val { tag: 0x28, data }) = z {
                    eprintln!("[force] SSmapping.z_list len={}",
                        vm.dmlists.borrow().get(data as usize).map_or(0, Vec::len));
                }
            }
        }
        let errors = vm.err_log.borrow();
        for error in errors.iter().take(20) {
            eprintln!("[force] boot error: {}", if error.len() > 260 { &error[..260] } else { error });
        }
        drop(errors);
        vm.print_error_sites();
        vm.print_boot_audit();
        let _ = std::io::Write::flush(&mut std::io::stdout());
    }
    // GLOBAL_LIST_EMPTY(player_list) is a real DM global, not a field on the
    // GLOB datum. The compiled global slot is the authoritative storage.
    match global_slot("player_list").map(|slot| vm.globals.borrow().get(slot).copied()) {
        Some(Some(Val { tag: 0x28, data })) => {
            let lists = vm.lists();
            if !lists.contains(data, mob) {
                lists.append(data, &[mob], &[]);
                eprintln!("[force] added mob object={} to GLOB.player_list", mob.data);
            }
        }
        Some(value) => eprintln!("[force] GLOB.player_list global has value={value:?}"),
        None => eprintln!("[force] GLOB.player_list global slot missing"),
    }

    let Some((route_class, route)) = make_object_path(vm, "/datum/weird_route", false) else {
        eprintln!("[force] /datum/weird_route class missing from DMB");
        return;
    };
    match vm.find_new_proc(route_class) {
        Some(new) => match vm.call_as(new, vec![mob], 0, route, mob) {
            Ok(_) => eprintln!("[force] launched weird_route object={}", route.data),
            Err(error) => eprintln!("[force] weird_route New error: {error}"),
        },
        None => eprintln!("[force] /datum/weird_route has no New proc"),
    }
}

/// Launch any forced routes that were parked until MC finished. The human mob
/// is already bound to its client by `/client/New`; only the route's `New()`
/// needs the mapped z levels that MC creates.
pub(crate) fn launch_pending_routes(vm: &Vm<'_>, pending: &mut Vec<(Val, Val)>) {
    if pending.is_empty() || vm.master_completed.get().is_none() {
        return;
    }
    for (client, mob) in pending.drain(..) {
        launch_weird_route(vm, client, mob);
    }
}
