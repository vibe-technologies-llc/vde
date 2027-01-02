package org.vde.phone.service

fun <T> startPatiently(
    pausesMs: List<Long>,
    worthAnotherTry: (Exception) -> Boolean,
    sleep: (Long) -> Unit = Thread::sleep,
    start: () -> T,
): T {
    for (pause in pausesMs) {
        try {
            return start()
        } catch (e: Exception) {
            if (!worthAnotherTry(e)) {
                throw e
            }
        }

        sleep(pause)
    }

    return start()
}
