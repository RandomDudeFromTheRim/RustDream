/datum/reagent
/datum/reagent/consumable
/datum/reagent/consumable/soymilk

/datum/chemical_reaction
	var/list/required_reagents
/datum/chemical_reaction/tofu
	required_reagents = list(/datum/reagent/consumable/soymilk = 10)

var/global/list/chemical_reagents_list
/datum/registry/proc/InitGlobalchemical_reagents_list()
	chemical_reagents_list = init_chemical_reagent_list()

/datum/registry/proc/second()
	return "second"

/datum/registry/child/second()
	return "override"

/datum/registry/child/proc/child_only()
	return "child"

/datum/registry/verb/test_verb()
	return

/proc/run_init(datum/registry/registry)
	for(var/i in typesof(/datum/registry/proc))
		call(registry, i)()

/proc/init_chemical_reagent_list()
	var/list/reagent_list = list()
	for(var/datum/reagent/path as anything in (typesof(/datum/reagent) - /datum/reagent))
		var/datum/reagent/target_object = new path()
		reagent_list[path] = target_object
	return reagent_list

/proc/find_reagent_object_from_type(input)
	if(chemical_reagents_list[input])
		return chemical_reagents_list[input]
	return null

/proc/t1()
	var/datum/registry/registry = new
	run_init(registry)
	var/datum/chemical_reaction/reaction = new /datum/chemical_reaction/tofu
	var/result = "size=[length(chemical_reagents_list)]"
	for(var/reagent_path in reaction.required_reagents)
		var/datum/reagent/reagent = find_reagent_object_from_type(reagent_path)
		result += "|key=[reagent_path]|path=[ispath(reagent_path)]|need=[reaction.required_reagents[reagent_path]]|type=[istype(reagent)]|class=[reagent?.type]"
	return result

/proc/t2()
	var/list/procs = typesof(/datum/registry/proc)
	var/list/verbs = typesof("/datum/registry/verb")
	var/list/child_procs = typesof("/datum/registry/child/proc")
	var/list/no_match = typesof("/datum/registry/proc/no_match")
	var/datum/registry/child/registry = new
	var/datum/registry/base = registry
	var/by_path = call(base, /datum/registry/proc/second)()
	return "procs=[procs.Join(",")]|strings=[istext(procs[1])]|verbs=[verbs.Join(",")]|child=[child_procs.Join(",")]|missing=[length(no_match)]|dispatch=[by_path]"

/proc/typecache_check(path, only_root_path = 0, ignore_root_path = 0)
	var/list/L = only_root_path ? list(path) : typesof(path)
	if(ignore_root_path)
		L -= path
	return "[path in L]/[length(L)]"

/proc/t3()
	return "[typecache_check(path = /datum/reagent, ignore_root_path = 1)]/[typecache_check(ignore_root_path = 1, path = /datum/reagent)]"

/world/New()
	text2file("T1=[t1()]\n", "oracle_reagent.txt")
	text2file("T2=[t2()]\n", "oracle_reagent.txt")
	text2file("T3=[t3()]\n", "oracle_reagent.txt")
	world.log << "REAGENT_DONE"


