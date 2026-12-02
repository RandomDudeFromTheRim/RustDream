var/global/deleted = 0
/datum/subject
    var/value = 17
    Del()
        deleted++
        return ..()

/proc/check_view()
    var/datum/subject/subject = new
    var/list/view = subject.vars
    subject = null
    var/datum/force = new
    refcount(force)
    var/held = deleted == 0
    var/readable = 0
    try
        readable = view["value"] == 17
    catch
        readable = -1
    view = null
    refcount(force)
    return "vars held=[held] readable=[readable]"

/world/New()
    var/result = check_view()
    var/datum/force = new
    refcount(force)
    text2file("[result] released=[deleted == 1]", "log.txt")
    check_query()
    text2file("ok", "done.txt")

/proc/check_query()
    fdel("query-root.db")
    var/database/connection = new("query-root.db")
    var/database/query/query = new("SELECT 17")
    query.Execute(connection)
    connection = null
    var/datum/force = new
    refcount(force)
    var/row = query.NextRow()
    var/value = query.GetColumn(1)
    text2file("query row=[row] value=[value]", "log.txt")
    del(query)
    fdel("query-root.db")
