package org.vde.phone.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class BrowseFilesPolicyTest {
    @Test
    fun browseFilesIsOffByDefault() {
        assertFalse(BrowseFilesPolicy.DEFAULT_MAY_POWERS.contains(ComputerPower.BROWSE_FILES))
    }

    @Test
    fun turningOnWithoutAllFilesAccessAsksForPermissionAndDoesNotEnable() {
        val decision =
            BrowseFilesPolicy.onToggle(
                currentMay = BrowseFilesPolicy.DEFAULT_MAY_POWERS,
                wantEnabled = true,
                allFilesAccessGranted = false,
            )

        assertEquals(BrowseToggleDecision.NeedsAllFilesAccess, decision)
    }

    @Test
    fun turningOnWithAllFilesAccessEnablesAndTurningOffDisables() {
        val enabled =
            BrowseFilesPolicy.onToggle(
                currentMay = BrowseFilesPolicy.DEFAULT_MAY_POWERS,
                wantEnabled = true,
                allFilesAccessGranted = true,
            ) as BrowseToggleDecision.UpdatePowers

        assertTrue(enabled.powers.contains(ComputerPower.BROWSE_FILES))

        val disabled =
            BrowseFilesPolicy.onToggle(
                currentMay = enabled.powers,
                wantEnabled = false,
                allFilesAccessGranted = false,
            ) as BrowseToggleDecision.UpdatePowers

        assertFalse(disabled.powers.contains(ComputerPower.BROWSE_FILES))
    }

    @Test
    fun reconcileEnablesOnlyPendingComputerWhenGrantedAndRevokesAllWhenPermissionLost() {
        val desk =
            ComputerUi(
                id = "desk",
                name = "Desk",
                isNear = true,
                may = BrowseFilesPolicy.DEFAULT_MAY_POWERS,
            )
        val laptop =
            ComputerUi(
                id = "laptop",
                name = "Laptop",
                isNear = true,
                may = BrowseFilesPolicy.DEFAULT_MAY_POWERS,
            )

        val enabledUpdates =
            BrowseFilesPolicy.reconcile(
                computers = listOf(desk, laptop),
                allFilesAccessGranted = true,
                pendingEnableComputerId = "desk",
            )

        assertEquals(1, enabledUpdates.size)
        assertEquals("desk", enabledUpdates[0].first)
        assertTrue(enabledUpdates[0].second.contains(ComputerPower.BROWSE_FILES))

        val withBothOn =
            listOf(
                desk.copy(may = desk.may + ComputerPower.BROWSE_FILES),
                laptop.copy(may = laptop.may + ComputerPower.BROWSE_FILES),
            )
        val revokedUpdates =
            BrowseFilesPolicy.reconcile(
                computers = withBothOn,
                allFilesAccessGranted = false,
                pendingEnableComputerId = null,
            )

        assertEquals(2, revokedUpdates.size)
        assertTrue(revokedUpdates.all { (_, powers) -> !powers.contains(ComputerPower.BROWSE_FILES) })
    }

    @Test
    fun buildRootsOffersNothingWithoutAccessAndHidesAndroidDataAndObbWithAccess() {
        val candidates =
            listOf(
                "Internal storage" to "/storage/emulated/0",
                "SD card" to "/storage/ABCD-1234",
            )

        assertTrue(BrowseFilesPolicy.buildRoots(false, candidates).isEmpty())

        val roots = BrowseFilesPolicy.buildRoots(true, candidates)

        assertEquals(2, roots.size)
        assertEquals("Internal storage", roots[0].name)
        assertEquals("/storage/emulated/0", roots[0].path)
        assertEquals(listOf("Android/data", "Android/obb"), roots[0].hide)
        assertEquals("SD card", roots[1].name)
        assertEquals("/storage/ABCD-1234", roots[1].path)
        assertEquals(listOf("Android/data", "Android/obb"), roots[1].hide)
    }
}
