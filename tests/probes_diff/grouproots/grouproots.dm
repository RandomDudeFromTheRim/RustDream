var/global/group_weak = ""
var/global/group_deleted = 0

/mob/group_owner
    Del()
        group_deleted++
        return ..()

/proc/group_alias()
    var/mob/group_owner/owner = new
    group_weak = "\ref[owner]"
    return owner.group

/proc/t1()
    group_deleted = 0
    var/list/alias = group_alias()
    return "[istype(locate(group_weak), /mob/group_owner)]:[group_deleted]:[islist(alias)]"

/proc/drop_group_alias()
    var/list/alias = group_alias()
    return length(alias)

/proc/t2()
    group_deleted = 0
    drop_group_alias()
    return group_deleted

/proc/t3()
    var/mob/group_owner/owner = new
    var/list/alias = owner.group
    del owner
    return "[isnull(alias)]:[islist(alias)]:[length(alias)]"

/proc/t4()
    var/mob/group_owner/owner = new
    var/before = refcount(owner)
    var/list/alias = owner.group
    return "[refcount(owner)-before]:[refcount(alias)==refcount(owner)]"

/world/New()
    text2file("T1=[t1()]\nT2=[t2()]\nT3=[t3()]\nT4=[t4()]", "oracle_grouproots.txt")
