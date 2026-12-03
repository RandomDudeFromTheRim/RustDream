/world
	tick_lag = 1

var/global/large_boot_returned = 0

/world/New()
	prepare_large_root_padding()
	spawn(1)
		var/result = run_large_visual_roots()
		text2file("[large_boot_returned]:[world.time]:[result]", "post_boot.txt")
	large_boot_returned = 1
