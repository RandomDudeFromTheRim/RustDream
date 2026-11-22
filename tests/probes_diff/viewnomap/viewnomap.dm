// A world with no map and no view: header flag 0x200 shrinks the view to the
// 0x0 map.
/world
	name = "View No Map Probe"
	tick_lag = 1

/proc/t1()
	return "view=[world.view]|text=[istext(world.view)]|num=[isnum(world.view)]"

/world/New()
	text2file("T1=[t1()]\n", "oracle_viewnomap.txt")
