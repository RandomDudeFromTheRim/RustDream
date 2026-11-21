/world
	name = "Asset Map Probe"
	tick_lag = 1

// Mirrors /datum/asset/simple: a class-default assoc list filled by New(), then
// a proc that iterates it and builds a second assoc list, exactly like
// get_url_mappings(). No icon files, so this isolates list behaviour.
/datum/asset
	var/list/assets = list()

/datum/asset/simple
	assets = list(
		"tgui.bundle.js" = "tgui.bundle.js",
		"tgui.bundle.css" = "tgui.bundle.css",
	)

/datum/asset/simple/proc/get_url_mappings()
	. = list()
	for (var/asset_name in assets)
		.[asset_name] = "asset.[asset_name]"

/proc/t1()
	var/text = ""
	var/datum/asset/simple/a = new()

	// 1. Does the class-default assoc list survive instantiation?
	text += "len=[length(a.assets)]|"

	// 2. Does iterating it produce the keys?
	var/seen = ""
	for (var/k in a.assets)
		seen += "[k],"
	text += "iter=[seen]|"

	// 3. Does building a second assoc list by iteration work?
	var/mappings = a.get_url_mappings()
	text += "map_len=[length(mappings)]|"
	text += "map_json=[json_encode(mappings)]|"

	// 4. And the full tgui path over that result.
	text += "map_url=[url_encode(json_encode(mappings))]|"

	// 5. Writing into an assoc list created empty, then reading it back.
	var/manual = list()
	manual["k1"] = "v1"
	manual["k2"] = "v2"
	text += "manual_len=[length(manual)]|"
	text += "manual_json=[json_encode(manual)]|"
	return text

/world/New()
	var/f = "oracle_assetmap.txt"
	text2file("T1=[t1()]\n", f)
	world.log << "ASSETMAP_DONE"
