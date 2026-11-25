// \a and \A on datum names and text, including \proper and PLURAL.
// Converted from an OpenDream RunTest() case; each tN returns the rendered text.

/world
	name = "datumarticle probe"
	tick_lag = 1

/datum/thing
	var/name = "thing"

/datum/Thing
	var/name = "Thing"

/datum/proper_thing
	var/name = "\proper thing"

/datum/plural_things
	var/name = "things"
	var/gender = PLURAL

// Lowercase \a on datums
/proc/t1()
	return "\a [new /datum/thing]"

/proc/t2()
	return "\a [new /datum/Thing]"

/proc/t3()
	return "\a [new /datum/proper_thing]"

/proc/t4()
	return "\a [new /datum/plural_things]"

// Uppercase \A on datums
/proc/t5()
	return "\A [new /datum/thing]"

/proc/t6()
	return "\A [new /datum/Thing]"

/proc/t7()
	return "\A [new /datum/proper_thing]"

/proc/t8()
	return "\A [new /datum/plural_things]"

// Lowercase \a on strings
/proc/t9()
	return "\a ["thing"]"

/proc/t10()
	return "\a ["Thing"]"

/proc/t11()
	return "\a ["\proper thing"]"

// Uppercase \A on strings
/proc/t12()
	return "\A ["thing"]"

/proc/t13()
	return "\A ["Thing"]"

/proc/t14()
	return "\A ["\proper thing"]"

// Invalid \a and \A
/proc/t15()
	return "\a [123]"

/proc/t16()
	return "\A [123]"
