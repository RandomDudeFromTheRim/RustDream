// Which built-in vars a turf, an area and a movable expose through vars, and
// what initial() gives for the movable-only ones. step_size, glide_size,
// bound_* and animate_movement are declared on /atom/movable only.
/world
	name = "Movable Vars Probe"
	tick_lag = 1
	maxx = 2
	maxy = 2
	maxz = 1

/proc/has(datum/D, name)
	return (name in D.vars) ? 1 : 0

/proc/t1()
	var/turf/T = locate(1, 1, 1)
	return "step=[has(T, "step_size")]|glide=[has(T, "glide_size")]|bw=[has(T, "bound_width")]|anim=[has(T, "animate_movement")]|bounds=[has(T, "bounds")]|px=[has(T, "pixel_x")]|inv=[has(T, "invisibility")]"

/proc/t2()
	var/area/A = locate(/area)
	return "step=[has(A, "step_size")]|bw=[has(A, "bound_width")]|bounds=[has(A, "bounds")]|px=[has(A, "pixel_x")]|lum=[A.luminosity]"

/proc/t3()
	var/obj/O = new(locate(1, 1, 1))
	return "step=[O.step_size]|glide=[O.glide_size]|bw=[O.bound_width]|bh=[O.bound_height]|anim=[O.animate_movement]|bounds=[O.bounds]|hasstep=[has(O, "step_size")]"

/proc/t4()
	var/mob/M = new(locate(2, 2, 1))
	return "step=[initial(M.step_size)]|bx=[M.bound_x]|sx=[M.step_x]|bounds=[M.bounds]"

/world/New()
	text2file("T1=[t1()]\nT2=[t2()]\nT3=[t3()]\nT4=[t4()]\n", "oracle_movablevars.txt")
