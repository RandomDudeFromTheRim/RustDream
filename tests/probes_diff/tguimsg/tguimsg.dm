/world
	name = "TGUI Message Probe"
	tick_lag = 1

#define TGUI_CREATE_MESSAGE(type, payload) ( \
	"%7b%22type%22%3a%22[type]%22%2c%22payload%22%3a[url_encode(json_encode(payload))]%7d" \
)

/proc/t1()
	var/text = ""
	// Empty assoc list, as /datum/asset/proc/get_url_mappings() returns.
	var/empty = list()
	text += "empty_json=[json_encode(empty)]|"
	// Populated assoc list, as /datum/asset/simple/get_url_mappings() returns.
	var/mapped = list()
	mapped["common.css"] = "asset.abc.css"
	mapped["tgui.js"] = "asset.def.js"
	text += "assoc_json=[json_encode(mapped)]|"
	text += "assoc_url=[url_encode(json_encode(mapped))]|"
	text += "empty_url=[url_encode(json_encode(empty))]|"
	// The macro exactly as tgui.dm defines it.
	text += "msg_empty=[TGUI_CREATE_MESSAGE("asset/mappings", empty)]|"
	text += "msg_assoc=[TGUI_CREATE_MESSAGE("asset/mappings", mapped)]|"
	// url_encode on its own, for a value with characters it must escape.
	text += "url_plain=[url_encode("a b&c=d")]|"
	return text

/world/New()
	var/f = "oracle_tguimsg.txt"
	text2file("T1=[t1()]\n", f)
	world.log << "TGUIMSG_DONE"
