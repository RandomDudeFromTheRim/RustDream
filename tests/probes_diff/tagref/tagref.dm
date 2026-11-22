/world
	name = "Tag Ref Probe"
	tick_lag = 1

/datum
	var/datum_flags = 0

/mob/New()
	..()
	datum_flags = 1
	tag = "mob_123"

/proc/REF(input)
	if(istype(input, /datum))
		var/datum/thing = input
		if(thing.datum_flags & 1)
			if(!thing.tag)
				return "no tag"
			return "\[[thing.tag]\]"
	return ref(input)

/proc/t1()
	var/mob/m = new
	var/r = REF(m)
	var/list/l = list(m)
	var/found = locate(r) in l
	var/inline = locate(r) in l
	var/solo = locate(r)
	var/direct = locate("mob_123")
	var/empty = list()
	var/not_in = locate(r) in empty
	var/bare = locate("mob_123") in l
	var/wrongref = "\[abc]"
	var/wrong = locate(wrongref) in l
	return "ref=[r]|found=[ismob(found)]|inline=[ismob(inline)]|same=[found == m]|solo=[ismob(solo)]|solo_same=[solo == m]|direct=[ismob(direct)]|obj_in=[m in l]|direct_in=[direct in l]|paren_in=[(locate(r)) in l]|not_in=[ismob(not_in)]|bare=[ismob(bare)]|wrong=[ismob(wrong)]|tag=[m.tag]"

/world/New()
	text2file("T1=[t1()]\n", "oracle_tagref.txt")
	world.log << "TAGREF_DONE"
