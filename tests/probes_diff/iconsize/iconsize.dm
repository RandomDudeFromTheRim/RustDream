// world.icon_size and map_format are compile-time world settings read from the
// DMB header; a non-default size must read back as set.
/world
	name = "Icon Size Probe"
	tick_lag = 1
	icon_size = "48x24"
	map_format = SIDE_MAP

/proc/t1()
	return "size=[world.icon_size]|format=[world.map_format]|side=[SIDE_MAP]"

/world/New()
	text2file("T1=[t1()]\n", "oracle_iconsize.txt")
