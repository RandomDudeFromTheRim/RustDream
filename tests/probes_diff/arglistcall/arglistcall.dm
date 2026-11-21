// The exact call shape used by /datum/tgui_say/proc/initialize: six named
// arguments bundled by NewAssocList, passed with the 65535 arglist marker to a
// datum method resolved through a static proc reference, with file() values.

/datum/window
	var/id

/datum/window/proc/initialize(strict_mode = FALSE, fancy = FALSE, assets = list(), inline_html = "", inline_js = "", inline_css = "")
	var/js = isfile(inline_js) ? file2text(inline_js) : "NOTFILE"
	var/css = isfile(inline_css) ? file2text(inline_css) : "NOTFILE"
	return "sm=[strict_mode];fancy=[fancy];assets=[length(assets)];html=[inline_html];js=[js];css=[css]"

/datum/say
	var/datum/window/window

/datum/say/New()
	window = new /datum/window

/datum/say/proc/go()
	return window.initialize(
		strict_mode = TRUE,
		fancy = TRUE,
		inline_js = file("payload.txt"),
		inline_css = file("payload.txt"),
	)

/proc/t1()
	var/datum/say/S = new
	return S.go()

/world/New()
	text2file("T1=[t1()]\n", "oracle_arglistcall.txt")
