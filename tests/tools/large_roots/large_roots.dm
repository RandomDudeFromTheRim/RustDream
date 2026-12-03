var/global/list/padding
var/global/datum/large_payload/kept
var/global/list/held_view
var/global/large_destroyed = 0
var/global/large_visual_destroyed = 0
var/global/list/large_visual_holds
var/global/list/large_visual_weak

/obj/large_visual
	New()
		var/list/over = overlays
		var/list/under = underlays
		var/list/actions = verbs
		var/list/front = vis_contents
		var/list/back = vis_locs
	Del()
		large_visual_destroyed++
		return ..()

/proc/make_large_visual_view(kind)
	var/obj/large_visual/owner = new
	large_visual_weak += "\ref[owner]"
	switch(kind)
		if(1)
			return owner.overlays
		if(2)
			return owner.underlays
		if(3)
			return owner.verbs
		if(4)
			return owner.vis_contents
		if(5)
			return owner.vis_locs

/proc/discard_visual_batch()
	var/list/batch = list()
	for(var/index = 1 to 64)
		batch += new /obj/large_visual
	batch = null

/proc/check_large_visual_views()
	var/alive = 0
	for(var/weak in large_visual_weak)
		if(istype(locate(weak), /obj/large_visual))
			alive++
	return alive

// Let this frame's member cache end before testing the globals' last release.
/proc/create_large_visual_holds()
	large_visual_holds = list()
	large_visual_holds.len = 5
	large_visual_weak = list()
	for(var/kind = 1 to 5)
		large_visual_holds[kind] = make_large_visual_view(kind)

/proc/run_large_visual_roots()
	prepare_large_root_padding()
	create_large_visual_holds()
	large_visual_destroyed = 0
	for(var/batch = 1 to 4)
		discard_visual_batch()
		for(var/pass = 1 to 4)
			var/count = refcount(padding)
	var/before = large_visual_destroyed
	var/alive = check_large_visual_views()
	large_visual_holds = null
	for(var/pass = 1 to 4)
		var/count = refcount(padding)
	return "[before]:[alive]:[large_visual_destroyed]"

/datum/large_payload
	var/list/payload
	var/a
	var/b
	var/c
	var/d
	var/e
	New()
		payload = list()
		payload.len = 1024
		payload["sentinel"] = 42
		a = 1
		b = 2
		c = 3
		d = 4
		e = 5
	Del()
		large_destroyed++
		return ..()

/proc/fill_large_padding(first)
	for(var/index = first to first + 999)
		padding[index] = list()

/proc/prepare_large_root_padding()
	if(padding)
		return
	padding = list()
	padding.len = 210000
	for(var/first = 1; first <= 210000; first += 1000)
		fill_large_padding(first)

/proc/discard_large_batch()
	var/list/batch = list()
	batch.len = 64
	for(var/index = 1 to 64)
		batch[index] = new /datum/large_payload
	batch = null

/proc/run_large_roots()
	prepare_large_root_padding()
	kept = new
	held_view = kept.vars
	kept = null
	large_destroyed = 0
	for(var/batch = 1 to 4)
		discard_large_batch()
		for(var/pass = 1 to 4)
			var/count = refcount(padding)
			if(count < 1)
				return "lost-padding"
	var/list/held_payload = held_view["payload"]
	return "[large_destroyed]:[held_payload.len]:[padding.len]:[held_payload["sentinel"]]"
