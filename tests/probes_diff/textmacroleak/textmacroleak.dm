// BYOND text macros (\improper, \proper) compile to raw 0xFF 0x16 / 0xFF 0x15
// in a DM string. dd.exe keeps the pair in string values (article helpers and
// client wire fields need it) but consumes it when writing headless/debug text,
// so stdout must not leak U+FFFD (the `?` seen in TG area names). Areas are only
// one case: literals, vars, datums and movables do it too.

/world
	name = "text macro leak probe"
	tick_lag = 1

/area/marker_probe
	name = "\improper AI Upload Area"

/atom/movable/marker_probe
	name = "\improper Maintenance Tool"

/datum/marker_probe
	var/name = "\improper Widget"

/proc/mp_area()
	return new /area/marker_probe

// The literal itself.
/proc/t1()
	return "\improper Foo"

// A variable holding the same string.
/proc/t2()
	var/s = "\improper Foo"
	return s

// Interpolating that variable (the shared oracle writer does exactly this).
/proc/t3()
	var/s = "\improper Foo"
	return "[s]"

// TG's case: an area name read straight from the var.
/proc/t4()
	var/area/marker_probe/A = mp_area()
	return A.name

// The same on a movable and on a plain datum.
/proc/t5()
	var/atom/movable/marker_probe/M = new
	return M.name

/proc/t6()
	var/datum/marker_probe/D = new
	return D.name

// initial() reads the compiled class default, marker included.
/proc/t7()
	var/area/marker_probe/A = mp_area()
	return initial(A.name)

// \proper is the same mechanism with the other code byte.
/proc/t8()
	var/area/marker_probe/A = mp_area()
	A.name = "\proper AI Upload Area"
	return A.name

// Controls: the article paths already consume the marker.
/proc/t9()
	var/area/marker_probe/A = mp_area()
	return "\the [A]"

/proc/t10()
	var/area/marker_probe/A = mp_area()
	return "[A]"

// TG's light switch composes its name from the area name at runtime; the
// marker must survive interpolation but be consumed at the text-output boundary.
/proc/t11()
	var/area/marker_probe/A = mp_area()
	var/atom/movable/marker_probe/M = new
	M.name = "light switch ([A.name])"
	return M.name

// tgui builds its payload as url_encode(json_encode(payload)); DD consumes
// the marker inside json_encode, so the title arrives without U+FFFD.
/proc/t12()
	var/area/marker_probe/A = mp_area()
	return json_encode(list("title" = A.name))

/proc/t13()
	var/area/marker_probe/A = mp_area()
	return url_encode(A.name)

// A non-string assoc key is converted to text by DD's JSON writer before it
// is JSON-escaped, so its marker is consumed too.
/proc/t14()
	var/area/marker_probe/A = mp_area()
	var/list/L = list()
	L[A] = 1
	return json_encode(L)

// Values take the articled text path, then the same JSON marker strip.
/proc/t15()
	var/area/marker_probe/A = mp_area()
	return json_encode(list(A))

/proc/t16()
	var/area/marker_probe/A = mp_area()
	return json_encode(A)

// Compare string values before a file/output boundary consumes control markers.
/datum/macro_names
    var/name = "\proper thing"
    var/gender = PLURAL
/obj/macro_names
    name = "\proper thing"
/datum/macro_names/operator/proc/operator""()
    return "\improper apple"

/proc/t17()
    var/datum/macro_names/D = new
    var/obj/macro_names/O = new
    return "["[D]" == D.name]|["\a [D]" == D.name]|["\the [D]" == D.name]|["[O]" == O.name]|["\a [O]" == O.name]|["\The [O]" == O.name]"

/proc/t18()
    var/datum/macro_names/D = new
    var/obj/macro_names/O = new
    D.name = "\improper apple"
    O.name = D.name
    return "["\a [D]" == "an [D.name]"]|["\A [O]" == "An [O.name]"]|["\the [O]" == "the [O.name]"]"

/proc/t19()
    var/datum/macro_names/D = new
    D.name = "things"
    var/obj/macro_names/O = new
    O.name = "things"
    O.gender = PLURAL
    return "\a [D]|\A [D]|\a [O]|\A [O]"

/proc/t20()
    var/datum/macro_names/operator/D = new
    var/result = "\a [D]"
    var/name = "\improper apple"
    return "[result == "an " + name]|[result == "an apple"]"
