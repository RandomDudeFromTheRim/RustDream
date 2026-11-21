// A square non-default icon_size reads back as a number.
/world
	name = "Icon Size Square Probe"
	tick_lag = 1
	icon_size = 64

/proc/t1()
	return "size=[world.icon_size]|format=[world.map_format]"

/world/New()
	text2file("T1=[t1()]\n", "oracle_iconsize2.txt")
