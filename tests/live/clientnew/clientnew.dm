// What the engine does with client/New's return value (DM reference: "the newly
// connected mob, client.mob, or null to disallow the connection").
// Each case_X.dme defines CASE and includes this file; tests/live/client_new.py
// serves each on dd.exe and rustyond, connects one hidden DreamSeeker and
// compares the CN: lines the world logs.
//
//   a  ..() then return null
//   b  return null without ..()
//   c  set mob to a new mob itself, no ..(), return null
//   d  ..() then return a different mob than client.mob
//   e  ..() then return 1
//   f  sleep(10), then return ..()
//   v  (case_v.dme) the same default admission, plus client.vars membership and
//      the ordered var-name list on each engine.
//   seq  (case_seq.dme) one connection after another in one session, taking
//        b, c, d, e, f in turn; 3 s after each New the world logs whether the
//        client is still there and its mob ("conn N settled").

/world
	name = "Live Test ClientNew"
	mob = /mob/player
	maxx = 5
	maxy = 5
	maxz = 1

/turf
/mob/player
/mob/custom
/mob/other

/proc/cn(t)
	world.log << "CN: [t]"

/proc/mobinfo(mob/M)
	if (!M)
		return "null"
	return "[M.type] key=[M.key ? "set" : "none"] client=[M.client ? "yes" : "no"] loc=[M.loc ? "turf" : "null"]"

/world/New()
	..()
	cn("world case=[CASE]")
	spawn(1)
		report()

// Once a second for 8 s, then "done": the clients, their mobs, and every mob that
// holds a key.
/proc/report()
	for (var/i in 1 to 8)
		sleep(10)
		var/list/rows = list()
		for (var/client/C)
			rows += "client mob=[mobinfo(C.mob)]"
		for (var/mob/M in world)
			if (M.key)
				rows += "keyed [mobinfo(M)]"
		var/mobs = 0
		for (var/mob/M in world)
			mobs++
		cn("t=[i] clients=[length(clients_list())] mobs=[mobs] [jointext(rows, "; ")]")
	cn("done")

/proc/clients_list()
	var/list/L = list()
	for (var/client/C)
		L += C
	return L

var/global/conn_n = 0
var/global/list/seq_order = list("b", "c", "d", "e", "f")

/client/New()
	var/which = CASE
	cn("client vars len=[src.vars.len] screen=[("screen" in src.vars)] mob=[("mob" in src.vars)] verbs=[("verbs" in src.vars)] images=[("images" in src.vars)] key=[("key" in src.vars)] ckey=[("ckey" in src.vars)] view=[("view" in src.vars)] eye=[("eye" in src.vars)] statobj=[("statobj" in src.vars)] type=[("type" in src.vars)] parent_type=[("parent_type" in src.vars)] vars=[("vars" in src.vars)]")
	cn("client vars list=[jointext(src.vars, ",")]")
	if (which == "seq")
		conn_n++
		which = conn_n <= seq_order.len ? seq_order[conn_n] : "e"
		cn("conn [conn_n] case=[which]")
		var/n = conn_n
		var/client/me = src
		spawn(30)
			cn("conn [n] settled client=[me ? "yes" : "gone"] mob=[mobinfo(me ? me.mob : null)]")
	cn("client/New mob=[mobinfo(mob)]")
	switch (which)
		if ("a")
			var/r = ..()
			cn("a ..() returned [mobinfo(r)] mob=[mobinfo(mob)]")
			return null
		if ("b")
			return null
		if ("c")
			mob = new /mob/custom
			cn("c set mob=[mobinfo(mob)]")
			return null
		if ("d")
			var/r = ..()
			var/mob/other/O = new
			cn("d ..() returned [mobinfo(r)], returning /mob/other")
			return O
		if ("e")
			var/r = ..()
			cn("e ..() returned [mobinfo(r)], returning 1")
			return 1
		if ("f")
			sleep(10)
			cn("f slept, mob=[mobinfo(mob)]")
			var/r = ..()
			cn("f ..() returned [mobinfo(r)]")
			return r
	var/r = ..()
	return r

/client/Del()
	cn("client/Del mob=[mobinfo(mob)]")
	..()

/mob/Login()
	cn("Login [type]")
	..()
	cn("after Login [mobinfo(src)]")

/mob/Logout()
	cn("Logout [type]")
	..()
