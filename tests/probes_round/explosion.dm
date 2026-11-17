/// Include last in a test-only game DME with RUSTYOND_SMOKE_X/Y/Z defined.
/obj/structure/rustyond_smoke_target
	name = "headless smoke test target"
	max_integrity = 100

var/global/rustyond_audit_enabled = FALSE

/proc/rustyond_audit(event, subsystem_path)
	text2file("[world.time]\t[event]\t[subsystem_path]\n", "rustyond-round-audit.tsv")

/world/New()
	rustyond_audit_enabled = fexists("rustyond-round-audit.enable")
	. = ..()
	if(rustyond_audit_enabled)
		Master.sleep_offline_after_initializations = FALSE
	if(!fexists("rustyond-explosion.enable"))
		return .
	Master.sleep_offline_after_initializations = FALSE
	GLOB.Debug2 = TRUE
	SSticker.start_immediately = TRUE
	SSticker.OnRoundstart(CALLBACK(GLOBAL_PROC, GLOBAL_PROC_REF(rustyond_explosion_smoke)))

/proc/rustyond_explosion_smoke()
	var/turf/site = locate(RUSTYOND_SMOKE_X, RUSTYOND_SMOKE_Y, RUSTYOND_SMOKE_Z)
	if(!site || !istype(site.loc, /area/shuttle/voidcrew))
		CRASH("RUSTYOND_SMOKE coordinate did not resolve to a Voidcrew ship turf")
	var/mob/living/carbon/human/test_mob = new(site)
	var/obj/structure/rustyond_smoke_target/target = new(site)
	if(get_turf(test_mob) != site || get_turf(target) != site)
		CRASH("RUSTYOND_SMOKE could not place the fixtures")
	var/before = target.get_integrity()
	explosion(site, 1, 1, 1, adminlog = FALSE, silent = TRUE)
	sleep(10)
	var/deleted = QDELETED(target)
	var/after = deleted ? 0 : target.get_integrity()
	if(!deleted && after >= before)
		CRASH("RUSTYOND_SMOKE target took no damage after the explosion queue ran")
	world.log << "RUSTYOND_SMOKE PASS coordinates=[RUSTYOND_SMOKE_X],[RUSTYOND_SMOKE_Y],[RUSTYOND_SMOKE_Z] tick=[world.time] before=[before] after=[after] deleted=[!!deleted]"
