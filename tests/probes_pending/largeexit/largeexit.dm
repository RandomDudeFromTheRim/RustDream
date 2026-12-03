var/global/list/large_exit_padding
var/global/large_exit_deleted = 0

/datum/large_exit_subject
	Del()
		large_exit_deleted++
		return ..()

/proc/prepare_large_exit()
	large_exit_padding = list()
	large_exit_padding.len = 210000
	for(var/index = 1 to 210000)
		large_exit_padding[index] = list()

/proc/release_large_exit_subject()
	var/datum/large_exit_subject/subject = new
	return "\ref[subject]"

/proc/t1()
	prepare_large_exit()
	large_exit_deleted = 0
	release_large_exit_subject()
	return large_exit_deleted

/proc/returned_large_exit_subject()
	return new /datum/large_exit_subject

/proc/t2()
	large_exit_deleted = 0
	returned_large_exit_subject()
	return large_exit_deleted

/proc/returned_list_subject()
	return list(list(new /datum/large_exit_subject))

/proc/t3()
	large_exit_deleted = 0
	returned_list_subject()
	return large_exit_deleted

var/global/large_exit_order = ""
var/global/large_exit_sibling_ref = ""

/datum/ordered_exit
    var/label
    New(value)
        label = value
    Del()
        large_exit_order += label
        if(label == "b")
            large_exit_order += !isnull(locate(large_exit_sibling_ref)) ? "Y" : "N"
        return ..()

/proc/returned_ordered_list()
    var/datum/ordered_exit/a = new("a")
    large_exit_sibling_ref = "\ref[a]"
    return list(a, list(new /datum/ordered_exit("b")))

/proc/t4()
    large_exit_order = ""
    returned_ordered_list()
    return large_exit_order

/proc/returned_ordered_assoc()
    var/list/result = list(new /datum/ordered_exit("a"))
    result["first"] = new /datum/ordered_exit("c")
    result["second"] = new /datum/ordered_exit("d")
    return result

/proc/t5()
    large_exit_order = ""
    returned_ordered_assoc()
    return large_exit_order

/world/New()
	text2file("T1=[t1()]\nT2=[t2()]\nT3=[t3()]\nT4=[t4()]\nT5=[t5()]", "oracle_largeexit.txt")
