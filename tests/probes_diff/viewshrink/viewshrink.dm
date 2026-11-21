// A world that never sets view gets header flag 0x200. With a map smaller than
// 22x22 on both axes, DD shrinks the view to the map size.
/world
	name = "View Shrink Probe"
	tick_lag = 1
	maxx = 10
	maxy = 4
	maxz = 1

/proc/t1()
	return "view=[world.view]|text=[istext(world.view)]|num=[isnum(world.view)]"

/world/New()
	text2file("T1=[t1()]\n", "oracle_viewshrink.txt")
