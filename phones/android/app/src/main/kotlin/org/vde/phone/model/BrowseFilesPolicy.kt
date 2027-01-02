package org.vde.phone.model

data class StorageRootSpec(
    val name: String,
    val path: String,
    val hide: List<String>,
)

sealed interface BrowseToggleDecision {
    data class UpdatePowers(val powers: Set<ComputerPower>) : BrowseToggleDecision

    data object NeedsAllFilesAccess : BrowseToggleDecision
}

object BrowseFilesPolicy {
    val HIDDEN_ANDROID_SUBPATHS: List<String> = listOf("Android/data", "Android/obb")

    val DEFAULT_MAY_POWERS: Set<ComputerPower> =
        setOf(
            ComputerPower.SEND_FILES,
            ComputerPower.OPEN_LINKS,
            ComputerPower.SET_CLIPBOARD,
            ComputerPower.SHOW_PLAYING,
            ComputerPower.CONTROL_PLAYING,
            ComputerPower.SHOW_BATTERY,
            ComputerPower.RING,
        )

    fun onToggle(
        currentMay: Set<ComputerPower>,
        wantEnabled: Boolean,
        allFilesAccessGranted: Boolean,
    ): BrowseToggleDecision {
        if (!wantEnabled) {
            return BrowseToggleDecision.UpdatePowers(currentMay - ComputerPower.BROWSE_FILES)
        }

        if (!allFilesAccessGranted) {
            return BrowseToggleDecision.NeedsAllFilesAccess
        }

        return BrowseToggleDecision.UpdatePowers(currentMay + ComputerPower.BROWSE_FILES)
    }

    fun reconcile(
        computers: List<ComputerUi>,
        allFilesAccessGranted: Boolean,
        pendingEnableComputerId: String?,
    ): List<Pair<String, Set<ComputerPower>>> {
        if (!allFilesAccessGranted) {
            return computers
                .filter { it.may.contains(ComputerPower.BROWSE_FILES) }
                .map { it.id to (it.may - ComputerPower.BROWSE_FILES) }
        }

        if (pendingEnableComputerId == null) {
            return emptyList()
        }

        val target = computers.firstOrNull { it.id == pendingEnableComputerId } ?: return emptyList()

        if (target.may.contains(ComputerPower.BROWSE_FILES)) {
            return emptyList()
        }

        return listOf(target.id to (target.may + ComputerPower.BROWSE_FILES))
    }

    fun buildRoots(
        allFilesAccessGranted: Boolean,
        candidates: List<Pair<String, String>>,
    ): List<StorageRootSpec> {
        if (!allFilesAccessGranted) {
            return emptyList()
        }

        val seenNames = mutableSetOf<String>()
        val seenPaths = mutableSetOf<String>()
        val out = mutableListOf<StorageRootSpec>()

        for ((rawName, rawPath) in candidates) {
            val name = rawName.trim()
            val path = rawPath.trim()

            if (name.isEmpty() || path.isEmpty() || name.contains('/') || name == "." || name == "..") {
                continue
            }

            if (!seenPaths.add(path)) {
                continue
            }

            val uniqueName =
                if (seenNames.add(name)) {
                    name
                } else {
                    var n = 2
                    var candidate = "$name $n"

                    while (!seenNames.add(candidate)) {
                        n += 1
                        candidate = "$name $n"
                    }

                    candidate
                }

            out.add(
                StorageRootSpec(
                    name = uniqueName,
                    path = path,
                    hide = HIDDEN_ANDROID_SUBPATHS,
                ),
            )
        }

        return out
    }
}
