// A rectangular compile-time view is reported as "WxH" text. Nothing else in
// this world spells that text, so the DMB need not intern it.
/world
	name = "World View Probe"
	tick_lag = 1
	view = "19x13"

/proc/t1()
	return "view=[world.view]|text=[istext(world.view)]|num=[isnum(world.view)]"

/world/New()
	text2file("T1=[t1()]\n", "oracle_worldview.txt")
