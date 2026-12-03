var/global/list/padding
var/global/datum/large_payload/kept
var/global/list/held_view
var/global/large_destroyed = 0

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

/proc/discard_large_batch()
	var/list/batch = list()
	batch.len = 64
	for(var/index = 1 to 64)
		batch[index] = new /datum/large_payload
	batch = null

/proc/run_large_roots()
	padding = list()
	padding.len = 210000
	for(var/first = 1; first <= 210000; first += 1000)
		fill_large_padding(first)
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
