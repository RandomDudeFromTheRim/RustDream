/world
	name = "RustDream certification oracle"
	mob = /mob/oracle
	maxx = 1
	maxy = 1
	maxz = 1

/mob/oracle

/client/New(TopicData)
	var/member_days = IsByondMember()
	src << "RustDream auth [computer_id] [member_days] [key]"
	..()

/client
	// This private config lets RustDream continue the negotiated cipher.
	// Keep the category in sync with dd_auth.rs.
	default_verb_category = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
