/datum/numeric_record
	var/value = 2

/datum/numeric_record/child
	value = 4

/datum/numeric_record/proc/matches_threshold(n)
	var/threshold = n + 1
	return threshold == value

/proc/t1()
	var/datum/numeric_record/first = new
	var/datum/numeric_record/child/second = new
	for(var/i = 1, i <= 32, i++)
		first.matches_threshold(1)
	return "[first.matches_threshold(1)]:[second.matches_threshold(3)]"

/proc/t2()
	var/datum/numeric_record/record = new
	for(var/i = 1, i <= 32, i++)
		record.matches_threshold(1)
	record.value = "text"
	return record.matches_threshold(1)
