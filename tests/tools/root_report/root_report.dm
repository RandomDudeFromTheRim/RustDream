var/global/destroyed = 0
var/global/datum/subject/kept

/datum/subject
	var/marker = 17
	Del()
		destroyed++
		return ..()

/proc/discard_batch()
	for(var/i in 1 to 16)
		var/datum/subject/subject = new
		var/list/holder = list(subject)
		subject = null
		holder = null

/proc/run_report_case()
	destroyed = 0
	kept = new
	for(var/i in 1 to 8)
		discard_batch()
	var/datum/force = new
	refcount(force)
	return "[destroyed]:[!isnull(kept) && kept.marker == 17]"
