// ref() type ids and locate() of every text-ref kind
// Each /proc/tN is one check; its return value is compared with dd.exe's.
// The engine prints a ref as "[0x" + hex(type << 24 | id) + "]" and locate()
// accepts any type id whose target is live; a well-formed hex ref to a dead
// target is null with no tag lookup (DDEngine::LocateTextRef).

/world
	name = "locateref probe"
	tick_lag = 1

/proc/tid(x)
	return copytext(ref(x), 1, 6)

/proc/lb()
	return ascii2text(91)

/proc/rb()
	return ascii2text(93)

/proc/t1()
	return "[tid(icon())]|[tid(new /sound)]|[tid(matrix())]|[tid(regex("a"))]|[tid(new /exception)]"

/proc/t2()
	return "[tid(world)]|[tid(/obj)]|[tid(/datum)]|[tid(/mob)]|[tid("str")]"

/proc/t3()
	var/S = "hello_locate"
	return "[locate(ref(S))]"

/proc/t4()
	return "[locate(ref(world)) == world]"

/proc/t5()
	return "[locate(ref(/obj))]|[locate(ref(/datum))]|[locate(ref(/mob))]"

/proc/t6()
	var/icon/I = icon()
	var/sound/snd = new
	var/matrix/M = matrix()
	return "[locate(ref(I)) == I]|[locate(ref(snd)) == snd]|[locate(ref(M)) == M]"

// A dead target is null, even when some datum's tag spells the same ref.
/proc/t7()
	var/datum/T = new
	var/datum/D = new
	var/r = ref(D)
	T.tag = copytext(r, 2, -1)
	del D
	return "[isnull(locate(r))]|[locate("[lb()][T.tag][rb()]") == T]"

// The engine reads only up to the first ]: anything after it is ignored.
/proc/t8()
	var/datum/D = new
	return "[locate(ref(D) + "junk") == D]"

// A known type id whose id is not live is null; a tag spelled like a hex ref
// that does not parse falls back to the tag lookup.
/proc/t9()
	var/datum/T = new
	T.tag = "0xzz"
	return "[isnull(locate("[lb()]0x21ffff00[rb()]"))]|[locate("[lb()]0xzz[rb()]") == T]"

// A ref of one kind does not locate a value of another kind with the same id.
/proc/t10()
	var/obj/O = new
	var/r = ref(O)
	var/as_mob = "[lb()]0x3[copytext(r, 5)]"
	return "[locate(r) == O]|[isnull(locate(as_mob))]"

/proc/t11()
	var/list/L = list(1, 2)
	var/list/A = alist("a" = 1)
	var/lr = ref(L)
	var/ar = ref(A)
	var/swapped = "[lb()]0x55[copytext(lr, 6)]"
	return "[locate(lr) == L]|[locate(ar) == A]|[isnull(locate(swapped))]"

/proc/t12()
	var/datum/D = new
	var/r = ref(D)
	return "[locate(r) == D]|[locate("\ref[D]") == D]|[locate(uppertext(r)) == D]"

/proc/t13()
	var/mob/M = new
	var/a = M.appearance
	return "[tid(a)]|[locate(ref(a)) == a]"

/proc/t14()
	var/proc_ref = /proc/t1
	return "[tid(proc_ref)]|[locate(ref(proc_ref)) == proc_ref]"

// Compiled resource values: TG's icon_ref_map locates "[0xcXXXXXX]" refs and
// expects the resource back, then checks isicon()/isfile() and its dmi path.
/proc/t15()
	var/f = 'test.dmi'
	var/r = ref(f)
	var/v = locate(r)
	return "[r]|[isicon(v)]|[isfile(v)]|[v]"
