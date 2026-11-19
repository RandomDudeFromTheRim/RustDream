/world
	name = "File Asset Probe"
	tick_lag = 1

// Mirrors /datum/asset/simple/tgui_panel: assets declared with file() and then
// fed to the transport, which needs isfile() and md5asfile() to succeed.
/proc/t1()
	var/text = ""
	var/path = "tgui/public/tgui-panel.bundle.js"

	// 1. Does the file exist and can we read it?
	text += "fexists=[fexists(path)]|"
	var/f = file(path)
	text += "file_isnull=[isnull(f)]|"
	text += "isfile=[isfile(f)]|"

	// 2. The two calls /datum/asset_cache_item/New makes.
	text += "md5_len=[length("[md5(f)]")]|"

	// 3. fcopy_rsc, which New uses when the value is not a file.
	var/rsc = fcopy_rsc(f)
	text += "fcopy_rsc_isnull=[isnull(rsc)]|"
	text += "fcopy_rsc_isfile=[isfile(rsc)]|"
	return text

/world/New()
	var/f = "oracle_fileasset.txt"
	text2file("T1=[t1()]\n", f)
	world.log << "FILEASSET_DONE"
